//! Thumbpad Studio: edit the macros and buttons of a Thumbpad, push them to
//! it, and try them in a live preview.
// No console window beside the app on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod device;
mod dialogs;
mod gamepad;
mod keymap;
mod macros;
mod model;
mod preview;
#[cfg(test)]
mod tests;
mod theme;
mod thumby;
mod widgets;

use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use device::{Cmd, Ev};
use dialogs::{Shortcut, Stage, Update};
use egui::{pos2, vec2, Align, Color32, Layout, Margin, TextureHandle, TextureOptions, Ui};
use macros::View;
use model::{Doc, Draft};
use theme::*;
use thumbpad_link::{preview as mode, Activity, to_rgb8, Info, PROTO_VERSION, SOURCE_FLASH};
use thumbpad_macrofile::{builtins, from_set, to_set, Config};
use widgets::*;

pub const BAR_HEIGHT: f32 = 52.0;
/// Room for the window buttons, which sit inside our bar on macOS.
const LEFT: f32 = if cfg!(target_os = "macos") { 88.0 } else { 18.0 };
/// Opening the port takes milliseconds; `info` gives up after 2 s.
const STUCK_AFTER: Duration = Duration::from_secs(4);
const UNDO_FOR: Duration = Duration::from_secs(8);

fn main() -> eframe::Result {
    let viewport = egui::ViewportBuilder::default()
        .with_title("Thumbpad Studio")
        .with_inner_size([1180.0, 800.0])
        .with_min_inner_size([1040.0, 640.0])
        // macOS: our bar replaces the title bar. Ignored elsewhere.
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false);
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "Thumbpad Studio",
        options,
        Box::new(|cc| {
            let (tx, rx) = device::spawn(cc.egui_ctx.clone());
            Ok(Box::new(Studio::new(tx, rx)))
        }),
    )
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Macros,
    Gamepad,
    Preview,
}

/// What the shortcut dialog sets.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Target {
    Step(u64, usize),
    Pad(usize),
}

enum Link {
    Searching,
    /// Plugged in, but the port will not open.
    Busy,
    /// Connected; waiting for its settings.
    Loading(Info),
    Ready(Info),
    /// Speaks an older protocol.
    Old(Info),
}

/// One step of undo, offered after something is deleted.
struct Undo {
    label: String,
    before: Draft,
    after: Option<Draft>,
    at: Instant,
}

pub struct Studio {
    tx: Sender<Cmd>,
    rx: Receiver<Ev>,
    themed: bool,
    link: Link,
    /// When the device thread last started opening the port.
    opening: Option<Instant>,
    tab: Tab,
    doc: Doc,

    view: View,
    search: String,
    selected: Option<u64>,
    renaming: Option<(u64, String, bool)>,
    focus_name: bool,
    focus_step: Option<usize>,
    recording: bool,
    undo: Option<Undo>,

    thumby: thumby::Thumby,
    screen: Option<TextureHandle>,
    output: Vec<preview::Line>,
    live: bool,
    sent_mask: u16,
    /// Buttons held on the Thumbpad itself, while Preview is watching it.
    device_mask: u16,
    latched: Option<(u16, Instant)>,
    sent_mode: u8,

    shortcut: Option<Shortcut>,
    paste: Option<String>,
    update: Option<Update>,
    conflict: Option<Config>,
    confirm_discard: bool,
    confirm_close: bool,
    may_close: bool,
    error: Option<String>,
}

impl Studio {
    fn new(tx: Sender<Cmd>, rx: Receiver<Ev>) -> Self {
        Studio {
            tx,
            rx,
            themed: false,
            link: Link::Searching,
            opening: None,
            tab: Tab::Preview,
            doc: Doc::new(&Config::default()),
            view: View::All,
            search: String::new(),
            selected: None,
            renaming: None,
            focus_name: false,
            focus_step: None,
            recording: false,
            undo: None,
            thumby: Default::default(),
            screen: None,
            output: Vec::new(),
            live: false,
            sent_mask: 0,
            device_mask: 0,
            latched: None,
            sent_mode: mode::OFF,
            shortcut: None,
            paste: None,
            update: None,
            conflict: None,
            confirm_discard: false,
            confirm_close: false,
            may_close: false,
            error: None,
        }
    }

    fn handle_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.rx.try_recv() {
            self.opening = matches!(ev, Ev::Opening).then(Instant::now);
            match ev {
                Ev::Opening => {}
                Ev::Connected(info) if info.proto != PROTO_VERSION => self.link = Link::Old(info),
                Ev::Connected(info) => {
                    self.link = Link::Loading(info);
                    self.error = None;
                    let _ = self.tx.send(Cmd::Pull);
                }
                Ev::Busy => self.link = Link::Busy,
                Ev::Disconnected => {
                    self.link = Link::Searching;
                    self.screen = None;
                    self.recording = false;
                    self.sent_mask = 0;
                    self.device_mask = 0;
                    if let Some(u) = &mut self.update {
                        if u.stage == Stage::Restarting {
                            u.stage = Stage::Reconnecting;
                        }
                    }
                }
                Ev::Frame(px) => {
                    let image = egui::ColorImage::from_rgb([128, 128], &to_rgb8(&px));
                    match &mut self.screen {
                        Some(t) => t.set(image, TextureOptions::NEAREST),
                        None => self.screen = Some(ctx.load_texture("screen", image, TextureOptions::NEAREST)),
                    }
                }
                Ev::Pulled(source, bytes) => {
                    let got = if source == SOURCE_FLASH { from_set(&bytes) } else { Ok(builtins()) };
                    match got {
                        Ok(c) => self.device_has(c),
                        Err(e) => self.error = Some(format!("Could not read the Thumbpad: {e}")),
                    }
                }
                Ev::Pushed(r) => {
                    if let Some(u) = &mut self.update {
                        u.since = Instant::now();
                        u.stage = match r {
                            Ok(_) => Stage::Restarting,
                            Err(e) => Stage::Failed(e),
                        };
                    }
                }
                Ev::Activity(Activity::Held(m)) => self.device_mask = m,
                // On the Gamepad tab presses only light things up.
                Ev::Activity(_) if self.tab == Tab::Gamepad => {}
                Ev::Activity(a) => self.log_activity(a),
                Ev::Note(n) => self.error = Some(n),
            }
        }
    }

    /// The Thumbpad told us what it holds.
    fn device_has(&mut self, c: Config) {
        if let Link::Loading(i) = &self.link {
            self.link = Link::Ready(i.clone());
        }
        if let Some(u) = &mut self.update {
            if !matches!(u.stage, Stage::Failed(_)) {
                u.since = Instant::now();
                u.stage = if u.sent == c {
                    Stage::Done
                } else {
                    Stage::Failed("The Thumbpad came back with different settings than were sent.".into())
                };
            }
        }
        if self.doc.device_has(&c) {
            self.fix_selection();
        } else {
            self.conflict = Some(c);
        }
    }

    fn load(&mut self, c: &Config) {
        self.doc.load(c);
        self.fix_selection();
    }

    /// Edit the draft to be `c`, as if by hand.
    #[cfg(test)]
    fn load_for_test(&mut self, c: &Config) {
        let mut id = 1_000_000;
        self.doc.draft = Draft::from_config(c, &mut id);
        self.fix_selection();
    }

    /// Point the view and selection at things that still exist.
    fn fix_selection(&mut self) {
        if let View::Folder(f) = self.view {
            if self.doc.draft.folder(f).is_none() {
                self.view = View::All;
            }
        }
        if self.selected.is_none_or(|id| self.doc.draft.get(id).is_none()) {
            let first = self.doc.draft.macros.first().map(|m| m.id);
            self.select(first);
        }
    }

    /// Call before deleting something: offers to bring it back.
    fn remember(&mut self, label: String) {
        self.undo = Some(Undo { label, before: self.doc.draft.clone(), after: None, at: Instant::now() });
    }

    pub fn open_shortcut(&mut self, target: Target, mods: u8, key: u8) {
        self.recording = false;
        self.shortcut = Some(Shortcut { target, mods, key });
    }

    fn push(&mut self) {
        let c = self.doc.draft.to_config();
        match to_set(&c) {
            Ok(bytes) => {
                self.recording = false;
                self.update = Some(Update { stage: Stage::Sending, since: Instant::now(), sent: c });
                let _ = self.tx.send(Cmd::Push(bytes));
            }
            Err(e) => self.error = Some(e),
        }
    }

    // ------------------------------------------------------------ frame

    fn bar(&mut self, ui: &mut Ui) {
        let bar = ui.max_rect();
        let drag = ui.interact(bar, ui.scope_id().with("drag"), egui::Sense::click_and_drag());
        if cfg!(target_os = "macos") {
            if drag.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if drag.double_clicked() {
                let max = ui.input(|i| i.viewport().maximized.unwrap_or(false));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
            }
        }
        let ready = matches!(self.link, Link::Ready(_)) || self.update.is_some();
        ui.horizontal_centered(|ui| {
            ui.add_space(LEFT);
            ui.label(bold("Thumbpad Studio"));
            let (color, label) = match &self.link {
                Link::Ready(i) | Link::Loading(i) | Link::Old(i) => (GREEN, format!("Thumbpad · {}", i.version)),
                _ => (Color32::from_gray(0xC7), "No device".into()),
            };
            dot(ui, color, 8.0);
            ui.label(text(label).color(MUTE));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(16.0);
                if !ready {
                    return;
                }
                let summary = self.doc.summary();
                let problem = summary.as_ref().and_then(|_| self.doc.draft.problem());
                let can = summary.is_some() && problem.is_none() && self.update.is_none() && matches!(self.link, Link::Ready(_));
                let b = primary(ui, can, "Push changes");
                if b.clicked() {
                    self.push();
                }
                if self.update.is_some() {
                    ui.label(text("Updating…").color(MUTE));
                    return;
                }
                let Some(summary) = summary else {
                    ui.label(text("Up to date").color(MUTE));
                    return;
                };
                if link(ui, "Discard").clicked() {
                    self.confirm_discard = true;
                }
                match problem {
                    Some(p) => {
                        ui.add(egui::Label::new(text("Needs fixing").color(RED))).on_hover_text(p);
                        dot(ui, RED, 8.0);
                    }
                    None => {
                        ui.label(text(summary).color(MUTE));
                        dot(ui, AMBER, 8.0);
                    }
                }
            });
        });
        let all = [(Tab::Preview, "Preview"), (Tab::Gamepad, "Gamepad"), (Tab::Macros, "Macros")];
        tabs(ui, bar.center(), ready && !self.blocked(), &mut self.tab, &all);
    }

    fn waiting_screen(&mut self, ui: &mut Ui) {
        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::from_rgb(0xF7, 0xF7, 0xF6))).show(ui, |ui| {
            let h = ui.available_height();
            ui.add_space(((h - 490.0) / 2.0).max(10.0));
            ui.vertical_centered(|ui| {
                let r = self.thumby.show(ui, 260.0, 0, None);
                let x = r.center().x;
                let (cable, _) = ui.allocate_exact_size(vec2(260.0, 46.0), egui::Sense::hover());
                let top = cable.top() - 12.0;
                ui.painter().rect_filled(egui::Rect::from_min_max(pos2(x - 4.0, top), pos2(x + 4.0, cable.bottom())), 3.0, Color32::from_gray(0xC6));
                ui.painter().rect_filled(egui::Rect::from_min_size(pos2(x - 9.0, top), vec2(18.0, 9.0)), 2.0, Color32::from_gray(0xA8));
                ui.add_space(20.0);
                let stuck = self.opening.is_some_and(|t| t.elapsed() > STUCK_AFTER);
                let (title, lead) = match &self.link {
                    _ if stuck => (
                        "Your Thumbpad is not answering",
                        "It is plugged in but has stopped responding. Switch it off and on again.".to_string(),
                    ),
                    Link::Busy => (
                        "Another app is using your Thumbpad",
                        "Close other Studio windows or anything else talking to it. Studio connects as soon as it is free.".to_string(),
                    ),
                    Link::Loading(_) => ("Reading your Thumbpad", "Loading your macros and button settings.".into()),
                    Link::Old(i) => (
                        "This Thumbpad needs newer firmware",
                        format!("It runs {} and this Studio needs a newer build. Run scripts/flash.sh in the thumbpad folder, then plug it in again.", i.version),
                    ),
                    Link::Searching | Link::Ready(_) => (
                        "Connect your Thumbpad",
                        format!("Plug it into this {COMPUTER} with a USB-C cable. Studio opens your macros and button settings as soon as it connects."),
                    ),
                };
                ui.label(bold(title).size(22.0));
                ui.allocate_ui(vec2(520.0, 44.0), |ui| ui.label(text(lead).size(14.0).color(MUTE)));
                if let Some(e) = &self.error {
                    ui.label(text(e).color(RED));
                }
                if self.doc.dirty() {
                    ui.label(medium("Your changes are kept until you can push them."));
                }
                ui.add_space(10.0);
                if matches!(self.link, Link::Searching) && !stuck {
                    for s in [
                        "Use a cable that carries data, not a charge-only cable.".to_string(),
                        "Switch the Thumby on.".into(),
                        format!("Plug it straight into the {COMPUTER} if a hub does not work."),
                    ] {
                        ui.label(text(s));
                    }
                    ui.add_space(14.0);
                    ui.allocate_ui(vec2(170.0, 20.0), |ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(14.0).color(BLUE));
                            ui.label(text("Looking for a Thumbpad…").color(MUTE));
                        });
                    });
                    ui.add_space(6.0);
                    ui.label(text("Dark screen and nothing found? It may be in update mode. Switch it off and on again.").size(12.0).color(MUTE));
                }
            });
        });
    }

    fn undo_bar(&mut self, ctx: &egui::Context) {
        let Some(u) = &mut self.undo else { return };
        // It covers the deletion only: gone after any other edit.
        let after = u.after.get_or_insert_with(|| self.doc.draft.clone());
        if u.at.elapsed() > UNDO_FOR || *after != self.doc.draft {
            self.undo = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        let mut back = false;
        egui::Area::new(egui::Id::unique("undo")).anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -18.0)).show(ctx, |ui| {
            egui::Frame::new().fill(INK).corner_radius(8).inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(text(&u.label).color(Color32::WHITE));
                    back = ui.add(egui::Button::new(medium("Undo").color(Color32::from_rgb(0x7A, 0xB8, 0xFF))).frame(false)).clicked();
                });
            });
        });
        if back {
            if let Some(u) = self.undo.take() {
                self.doc.draft = u.before;
                self.fix_selection();
            }
        }
    }

    fn record(&mut self, ctx: &egui::Context) {
        if !self.recording || self.tab != Tab::Macros {
            self.recording = false;
            return;
        }
        ctx.memory_mut(|m| m.stop_text_input());
        let (events, mods) = ctx.input(|i| (i.events.clone(), i.modifiers));
        if let Some(m) = self.selected.and_then(|id| self.doc.draft.get_mut(id)) {
            for e in &events {
                model::record(&mut m.steps, e, mods);
            }
        }
    }

    /// The Thumbpad follows the tab: test or live in Preview, showing its
    /// Gamepad screen in Gamepad, and normal anywhere else. It is also let go
    /// from Gamepad when Studio is not in front, so it works in a game.
    fn sync_preview(&mut self, focused: bool) {
        let ready = matches!(self.link, Link::Ready(_)) && self.update.is_none();
        let want = match self.tab {
            Tab::Preview if ready && self.live => mode::LIVE,
            Tab::Preview if ready => mode::TEST,
            Tab::Gamepad if ready && focused => mode::GAMEPAD,
            _ => mode::OFF,
        };
        if self.tab != Tab::Preview || want == mode::OFF {
            self.release_buttons();
        }
        if want == mode::OFF {
            self.device_mask = 0;
        }
        if want != self.sent_mode {
            self.sent_mode = want;
            let _ = self.tx.send(Cmd::Preview(want));
        }
    }

    fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if !self.themed {
            // Fonts load between frames: draw from the next one.
            theme::apply(&ctx);
            self.themed = true;
            ctx.request_repaint();
            return;
        }
        self.handle_events(&ctx);
        self.record(&ctx);
        egui::Panel::top("bar")
            .exact_size(BAR_HEIGHT)
            .frame(egui::Frame::new().fill(BAR))
            .show(ui, |ui| self.bar(ui));
        // Set before drawing Preview, so a press there is never sent first.
        self.sync_preview(ctx.input(|i| i.viewport().focused.unwrap_or(true)));
        // During an update the screen behind the sheet stays put.
        if matches!(self.link, Link::Ready(_)) || self.update.is_some() {
            match self.tab {
                Tab::Macros => self.macros_screen(ui),
                Tab::Gamepad | Tab::Preview => self.device_screen(ui),
            }
        } else {
            self.waiting_screen(ui);
        }
        self.undo_bar(&ctx);
        self.dialogs(&ctx);
    }
}

impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}
