//! Thumbpad Studio: see the Thumbpad's screen live, drive it remotely, and
//! edit, record and push its macros.
mod device;
mod keymap;
mod theme;
mod widgets;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

use device::{Cmd, Ev};
use egui::{Color32, CornerRadius, Key, RichText, TextureHandle, TextureOptions};
use theme::*;
use thumbpad_format::shortcut::parse_step;
use thumbpad_format::{MAX_MACROS, MAX_NAME, MAX_STEPS};
use thumbpad_link::{buttons as btn, to_rgb8, Info, SOURCE_FLASH};
use std::time::Duration;
use thumbpad_macrofile::{builtins, from_set, from_toml, to_set, to_toml, OwnedMacro};

const MIRROR_SCALE: f32 = 3.0;
const TOAST_FOR: Duration = Duration::from_millis(2500);
/// Longest text a single `type` step carries (the format allows 255).
const TYPE_CHUNK: usize = 200;
/// Gaps shorter than this between recorded keys are not saved as waits.
const MIN_WAIT_MS: u128 = 150;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Thumbpad Studio")
            .with_inner_size([1180.0, 860.0])
            .with_min_inner_size([980.0, 800.0]),
        ..Default::default()
    };
    eframe::run_native("Thumbpad Studio", options, Box::new(|cc| Ok(Box::new(Studio::new(cc)))))
}

/// A macro as the editor holds it: steps stay text until pushed, so a
/// half-typed step is never lost; each is validated as you type.
#[derive(Clone)]
struct EditMacro {
    name: String,
    steps: Vec<String>,
}

impl EditMacro {
    fn from_owned(m: &OwnedMacro) -> Self {
        EditMacro {
            name: m.name.clone(),
            steps: m.steps.iter().map(thumbpad_format::shortcut::format_step).collect(),
        }
    }
}

struct Studio {
    tx: Sender<Cmd>,
    rx: Receiver<Ev>,
    conn: Option<(String, Info)>,
    screen: Option<TextureHandle>,
    status: String,

    keyboard_control: bool,
    sent_mask: u16,

    macros: Vec<EditMacro>,
    selected: usize,
    path: Option<PathBuf>,
    dirty: bool,
    pulled_once: bool,

    recording: bool,
    record_waits: bool,
    last_key: Option<Instant>,

    paste_open: bool,
    paste_text: String,
    confirm_bootloader: bool,
    toast: Option<(String, String, Instant)>,
}

impl Studio {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        let (tx, rx) = device::spawn(cc.egui_ctx.clone());
        Studio {
            tx,
            rx,
            conn: None,
            screen: None,
            status: "Looking for a Thumbpad…".into(),
            keyboard_control: true,
            sent_mask: 0,
            macros: Vec::new(),
            selected: 0,
            path: None,
            dirty: false,
            pulled_once: false,
            recording: false,
            record_waits: false,
            last_key: None,
            paste_open: false,
            paste_text: String::new(),
            confirm_bootloader: false,
            toast: None,
        }
    }

    fn set_macros(&mut self, macros: &[OwnedMacro]) {
        self.macros = macros.iter().map(EditMacro::from_owned).collect();
        self.selected = 0;
        self.dirty = false;
    }

    /// Parse every step; the first problem, if any, as a message.
    fn compiled(&self) -> Result<Vec<OwnedMacro>, String> {
        if self.macros.len() > MAX_MACROS {
            return Err(format!("too many macros ({} > {MAX_MACROS})", self.macros.len()));
        }
        let mut out = Vec::new();
        for m in &self.macros {
            if m.name.trim().is_empty() {
                return Err("a macro has no name".into());
            }
            let steps = m
                .steps
                .iter()
                .map(|s| parse_step(s).map_err(|e| format!("\"{}\": {e}", m.name)))
                .collect::<Result<Vec<_>, _>>()?;
            out.push(OwnedMacro { name: m.name.clone(), steps });
        }
        to_set(&out)?;
        Ok(out)
    }

    fn handle_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Ev::Connected { port, info } => {
                    let src = if info.source == SOURCE_FLASH { "flash" } else { "built-in" };
                    self.status = format!("Connected: Thumbpad {} · {} macros ({src})", info.version, info.macros);
                    self.conn = Some((port, info));
                    if !self.pulled_once && self.path.is_none() && !self.dirty {
                        let _ = self.tx.send(Cmd::Pull);
                    }
                }
                Ev::Disconnected => {
                    self.conn = None;
                    self.status = "Disconnected: looking for a Thumbpad…".into();
                }
                Ev::Frame(px) => {
                    let image = egui::ColorImage::from_rgb([128, 128], &to_rgb8(&px));
                    match &mut self.screen {
                        Some(t) => t.set(image, TextureOptions::NEAREST),
                        None => self.screen = Some(ctx.load_texture("screen", image, TextureOptions::NEAREST)),
                    }
                }
                Ev::Pulled(source, bytes) => {
                    self.pulled_once = true;
                    let macros = if source == SOURCE_FLASH { from_set(&bytes) } else { Ok(builtins()) };
                    match macros {
                        Ok(m) => {
                            self.set_macros(&m);
                            self.path = None;
                            self.status = format!("Pulled {} macros from the device", m.len());
                        }
                        Err(e) => self.status = format!("Pull failed: {e}"),
                    }
                }
                Ev::Pushed(Ok(n)) => {
                    self.dirty = false;
                    self.status = format!("Pushed {n} macros; the Thumbpad is restarting");
                    self.toast = Some(("Sent".into(), format!("{n} macros pushed"), Instant::now()));
                }
                Ev::Pushed(Err(e)) => self.status = format!("Push failed: {e}"),
                Ev::Note(n) => self.status = n,
            }
        }
    }

    fn open(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("Thumbpad macros", &["toml"]).pick_file() else {
            return;
        };
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| from_toml(&t)) {
            Ok(m) => {
                self.set_macros(&m);
                self.status = format!("Opened {}", path.display());
                self.path = Some(path);
            }
            Err(e) => self.status = format!("Could not open {}: {e}", path.display()),
        }
    }

    fn save(&mut self, ask: bool) {
        let compiled = match self.compiled() {
            Ok(c) => c,
            Err(e) => {
                self.status = format!("Fix before saving: {e}");
                return;
            }
        };
        let path = match (&self.path, ask) {
            (Some(p), false) => p.clone(),
            _ => match rfd::FileDialog::new()
                .add_filter("Thumbpad macros", &["toml"])
                .set_file_name("macros.toml")
                .save_file()
            {
                Some(p) => p,
                None => return,
            },
        };
        match std::fs::write(&path, to_toml(&compiled)) {
            Ok(()) => {
                self.dirty = false;
                self.status = format!("Saved {}", path.display());
                self.path = Some(path);
            }
            Err(e) => self.status = format!("Could not save: {e}"),
        }
    }

    fn push(&mut self) {
        match self.compiled().and_then(|c| to_set(&c)) {
            Ok(bytes) => {
                self.status = "Pushing…".into();
                let _ = self.tx.send(Cmd::Push(bytes));
            }
            Err(e) => self.status = format!("Fix before pushing: {e}"),
        }
    }

    // ------------------------------------------------------------ panels

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.label(px_bold("Thumbpad", 22.0).color(TEXT));
            ui.label(px("Studio", 22.0).color(ACCENT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                match &self.conn {
                    Some((port, info)) => {
                        widgets::badge(ui, "USB", ACCENT);
                        ui.label(mono(info.version.clone(), 13.0).color(TEXT_DIM))
                            .on_hover_text(port.as_str());
                    }
                    None => widgets::badge(ui, "No USB", ACCENT_2),
                }
            });
        });
    }

    fn device_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        widgets::section(ui, "Device", |ui| {
            if widgets::secondary(ui, self.conn.is_some(), "Update firmware").clicked() {
                self.confirm_bootloader = true;
            }
        });
        let waiting = if self.conn.is_some() { "waiting for screen" } else { "no device" };
        let mirror = widgets::mirror(ui, self.screen.as_ref(), MIRROR_SCALE, waiting);
        if mirror.clicked() {
            self.keyboard_control = true;
        }

        // Keyboard control, unless typing into a field or recording.
        let ctx = ui.ctx().clone();
        let mut keys = 0u16;
        if self.keyboard_control && !self.recording && !ctx.egui_wants_keyboard_input() {
            ctx.input(|i| {
                for (key, bit) in [
                    (Key::ArrowUp, btn::UP),
                    (Key::ArrowDown, btn::DOWN),
                    (Key::ArrowLeft, btn::LEFT),
                    (Key::ArrowRight, btn::RIGHT),
                    (Key::Z, btn::A),
                    (Key::X, btn::B),
                    (Key::Q, btn::LB),
                    (Key::W, btn::RB),
                    (Key::Enter, btn::MENU),
                ] {
                    if i.key_down(key) {
                        keys |= bit;
                    }
                }
            });
        }
        ui.add_space(14.0);
        let pointer = widgets::controller(ui, self.sent_mask);
        ui.label(
            RichText::new("Remote presses move through menus. Firing a macro takes a real press of A on the Thumby.")
                .small()
                .color(TEXT_DIM),
        );
        let held = pointer | keys;
        if held != self.sent_mask {
            self.sent_mask = held;
            let _ = self.tx.send(Cmd::Buttons(held));
        }
        if held != 0 {
            ctx.request_repaint(); // keep sampling while held
        }
    }

    fn macro_list(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        let count = format!("Macros {}/{MAX_MACROS}", self.macros.len());
        widgets::section(ui, &count, |_| {});
        ui.horizontal(|ui| {
            let connected = self.conn.is_some();
            let valid = self.compiled().is_ok() && !self.macros.is_empty();
            if widgets::primary(ui, connected && valid, "Push").on_hover_text("Send these macros to the Thumbpad").clicked() {
                self.push();
            }
            if widgets::secondary(ui, connected, "Pull").on_hover_text("Load the Thumbpad's macros").clicked() {
                let _ = self.tx.send(Cmd::Pull);
            }
            ui.menu_button(px("File", 14.0), |ui| {
                if ui.button("Open…").clicked() {
                    ui.close();
                    self.open();
                }
                if ui.button("Save").clicked() {
                    ui.close();
                    self.save(false);
                }
                if ui.button("Save as…").clicked() {
                    ui.close();
                    self.save(true);
                }
            });
        });
        ui.add_space(8.0);

        egui::ScrollArea::vertical().id_salt("macro-list").auto_shrink([false, false]).max_height(ui.available_height() - 44.0).show(ui, |ui| {
            let mut action: Option<(usize, i32)> = None; // (index, -1 up / +1 down / 0 delete)
            for i in 0..self.macros.len() {
                let m = &self.macros[i];
                let ok = m.steps.iter().all(|s| parse_step(s).is_ok()) && !m.name.trim().is_empty();
                let selected = self.selected == i;
                let row = egui::Frame::new()
                    .fill(if selected { ACCENT } else { Color32::TRANSPARENT })
                    .corner_radius(CornerRadius::same(RADIUS))
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let color = if selected { ON_ACCENT } else if ok { TEXT } else { ACCENT_2 };
                            let name = if ok { m.name.clone() } else { format!("⚠ {}", m.name) };
                            ui.label(mono(name, 15.0).color(color));
                            if selected {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let icon = |t: &str| RichText::new(t).color(ON_ACCENT);
                                    if ui.add(egui::Button::new(icon("🗑")).frame(false)).on_hover_text("Delete").clicked() {
                                        action = Some((i, 0));
                                    }
                                    if ui.add(egui::Button::new(icon("⏷")).frame(false)).on_hover_text("Move down").clicked() {
                                        action = Some((i, 1));
                                    }
                                    if ui.add(egui::Button::new(icon("⏶")).frame(false)).on_hover_text("Move up").clicked() {
                                        action = Some((i, -1));
                                    }
                                });
                            }
                        });
                    })
                    .response;
                let click = ui.interact(row.rect, ui.scope_id().with(("row", i)), egui::Sense::click());
                if click.hovered() && !selected {
                    ui.painter().rect_filled(row.rect, CornerRadius::same(RADIUS), SURFACE.gamma_multiply(0.6));
                }
                if click.clicked() {
                    self.selected = i;
                }
            }
            if let Some((i, a)) = action {
                match a {
                    0 => {
                        self.macros.remove(i);
                        self.selected = self.selected.min(self.macros.len().saturating_sub(1));
                    }
                    -1 if i > 0 => {
                        self.macros.swap(i, i - 1);
                        self.selected = i - 1;
                    }
                    1 if i + 1 < self.macros.len() => {
                        self.macros.swap(i, i + 1);
                        self.selected = i + 1;
                    }
                    _ => {}
                }
                self.dirty = true;
            }
        });
        ui.add_space(6.0);
        if widgets::secondary(ui, self.macros.len() < MAX_MACROS, "+ New macro").clicked() {
            self.macros.push(EditMacro { name: format!("Macro {}", self.macros.len() + 1), steps: vec![] });
            self.selected = self.macros.len() - 1;
            self.dirty = true;
        }
    }

    fn macro_editor(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        widgets::section(ui, "Editor", |_| {});
        let Some(m) = self.macros.get_mut(self.selected) else {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(px("No macro selected", 16.0).color(TEXT_DIM));
                ui.label(RichText::new("Pull from the device, open a file, or add a new macro.").color(TEXT_DIM));
            });
            return;
        };
        let mut changed = false;
        ui.horizontal(|ui| {
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut m.name)
                        .char_limit(MAX_NAME)
                        .font(egui::FontId::monospace(18.0))
                        .desired_width((ui.available_width() - 60.0).max(160.0))
                        .margin(egui::Margin::symmetric(8, 6)),
                )
                .changed();
            ui.label(mono(format!("{}/{MAX_NAME}", m.name.len()), 13.0).color(TEXT_DIM));
        });
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            let rec = if self.recording {
                egui::Button::new(px_bold("● Stop", 14.0).color(ON_ACCENT)).fill(ACCENT_2)
            } else {
                egui::Button::new(px("● Record", 14.0).color(ACCENT_2))
            };
            if ui.add(rec).clicked() {
                self.recording = !self.recording;
                self.last_key = None;
                ui.ctx().memory_mut(|mem| mem.stop_text_input());
            }
            if widgets::secondary(ui, true, "Paste text").clicked() {
                self.paste_open = true;
            }
            if widgets::secondary(ui, m.steps.len() < MAX_STEPS, "+ Step").clicked() {
                m.steps.push(String::new());
                changed = true;
            }
            ui.checkbox(&mut self.record_waits, RichText::new("record pauses").color(TEXT_DIM));
        });
        if self.recording {
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(ACCENT_2.gamma_multiply(0.15))
                .corner_radius(CornerRadius::same(RADIUS))
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Recording: press keys and chords. Shortcuts macOS keeps for itself (⌘Space, ⌘Tab, ⌘Q) never reach the app; type those as steps.")
                            .color(ACCENT_2),
                    );
                });
        }
        ui.add_space(8.0);

        egui::ScrollArea::vertical().id_salt("steps").auto_shrink([false, false]).show(ui, |ui| {
            let mut remove = None;
            let mut swap = None;
            let n = m.steps.len();
            for (i, step) in m.steps.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(mono(format!("{:>2}", i + 1), 14.0).color(TEXT_DIM));
                    let err = parse_step(step).err();
                    let resp = ui.add(
                        egui::TextEdit::singleline(step)
                            .font(egui::FontId::monospace(15.0))
                            .margin(egui::Margin::symmetric(8, 5))
                            .desired_width((ui.available_width() - 110.0).max(160.0))
                            .hint_text("cmd+shift+4 · wait 400 · type Hello"),
                    );
                    changed |= resp.changed();
                    match err {
                        Some(e) if !step.is_empty() => {
                            ui.label(RichText::new("⚠").color(ACCENT_2).size(16.0)).on_hover_text(e);
                        }
                        _ => {
                            ui.label(RichText::new("✓").color(ACCENT).size(16.0));
                        }
                    }
                    let icon = |t: &str| RichText::new(t).color(TEXT_DIM);
                    if ui.add(egui::Button::new(icon("⏶")).frame(false)).clicked() && i > 0 {
                        swap = Some((i, i - 1));
                    }
                    if ui.add(egui::Button::new(icon("⏷")).frame(false)).clicked() && i + 1 < n {
                        swap = Some((i, i + 1));
                    }
                    if ui.add(egui::Button::new(icon("🗑")).frame(false)).clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some((a, b)) = swap {
                m.steps.swap(a, b);
                changed = true;
            }
            if let Some(i) = remove {
                m.steps.remove(i);
                changed = true;
            }
            if m.steps.is_empty() {
                ui.add_space(12.0);
                ui.label(RichText::new("No steps yet: record keys, paste text, or add a step.").color(TEXT_DIM));
            }
        });
        if changed {
            self.dirty = true;
        }
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            let label = if self.keyboard_control { "Keys on" } else { "Keys off" };
            let chip = egui::Button::new(px_bold(label, 12.0).color(if self.keyboard_control { ON_ACCENT } else { TEXT_DIM }))
                .fill(if self.keyboard_control { ACCENT } else { SURFACE });
            if ui.add(chip).on_hover_text("Drive the Thumbpad with the keyboard (when no text field is focused)").clicked() {
                self.keyboard_control = !self.keyboard_control;
            }
            ui.add_space(6.0);
            if self.keyboard_control {
                widgets::hint(ui, "←↑↓→", "pad");
                widgets::hint(ui, "Z", "A");
                widgets::hint(ui, "X", "B");
                widgets::hint(ui, "Q W", "L R");
                widgets::hint(ui, "⏎", "menu");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                match self.compiled() {
                    Ok(c) => {
                        let bytes = to_set(&c).map(|b| b.len()).unwrap_or(0);
                        ui.label(mono(format!("{bytes}/{} B", thumbpad_format::MAX_SET), 12.0).color(TEXT_DIM));
                        widgets::badge(ui, "Valid", ACCENT);
                    }
                    Err(e) => {
                        ui.label(RichText::new(e).color(ACCENT_2).small());
                        widgets::badge(ui, "Fix", ACCENT_2);
                    }
                }
                ui.separator();
                ui.label(RichText::new(&self.status).color(TEXT_DIM));
            });
        });
    }

    fn record(&mut self, ctx: &egui::Context) {
        if !self.recording {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        for e in events {
            if let egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } = e {
                let Some(chord) = keymap::chord(key, modifiers) else { continue };
                let Some(m) = self.macros.get_mut(self.selected) else { return };
                let now = Instant::now();
                if self.record_waits {
                    if let Some(last) = self.last_key {
                        let ms = now.duration_since(last).as_millis();
                        if ms >= MIN_WAIT_MS && m.steps.len() < MAX_STEPS {
                            m.steps.push(format!("wait {}", ms.min(u16::MAX as u128)));
                        }
                    }
                }
                self.last_key = Some(now);
                if m.steps.len() < MAX_STEPS {
                    m.steps.push(chord);
                    self.dirty = true;
                }
            }
        }
    }

    fn paste_window(&mut self, ctx: &egui::Context) {
        if !self.paste_open {
            return;
        }
        let bad: Vec<char> = {
            let mut v: Vec<char> = self
                .paste_text
                .chars()
                .filter(|c| !(*c == '\n' || *c == '\t' || (' '..='~').contains(c)))
                .collect();
            v.sort();
            v.dedup();
            v
        };
        let mut open = true;
        let mut add = false;
        egui::Window::new("Paste text").open(&mut open).collapsible(false).default_width(520.0).show(ctx, |ui| {
            ui.label("Each line becomes a \"type\" step followed by Enter (no Enter after the last line).");
            ui.add(
                egui::TextEdit::multiline(&mut self.paste_text)
                    .desired_rows(10)
                    .desired_width(f32::INFINITY)
                    .font(egui::TextStyle::Monospace),
            );
            if !bad.is_empty() {
                let list: String = bad.iter().map(|c| format!("{c:?} ")).collect();
                ui.label(
                    RichText::new(format!("The Thumbpad types US-keyboard ASCII only. Not typable: {list}"))
                        .color(Color32::from_rgb(255, 159, 67)),
                );
                if ui.button("Remove unsupported characters").clicked() {
                    self.paste_text.retain(|c| c == '\n' || c == '\t' || (' '..='~').contains(&c));
                }
            }
            ui.horizontal(|ui| {
                let ok = bad.is_empty() && !self.paste_text.is_empty();
                if ui.add_enabled(ok, egui::Button::new("Add to macro")).clicked() {
                    add = true;
                }
            });
        });
        if add {
            if let Some(m) = self.macros.get_mut(self.selected) {
                let lines: Vec<&str> = self.paste_text.split('\n').collect();
                for (li, line) in lines.iter().enumerate() {
                    let chars: Vec<char> = line.chars().collect();
                    for chunk in chars.chunks(TYPE_CHUNK) {
                        m.steps.push(format!("type {}", chunk.iter().collect::<String>()));
                    }
                    if li + 1 < lines.len() {
                        m.steps.push("enter".into());
                    }
                }
                m.steps.retain(|s| s != "type ");
                self.dirty = true;
            }
            self.paste_text.clear();
            self.paste_open = false;
        } else {
            self.paste_open = open;
        }
    }

    fn bootloader_window(&mut self, ctx: &egui::Context) {
        if !self.confirm_bootloader {
            return;
        }
        egui::Window::new("Update firmware").collapsible(false).resizable(false).show(ctx, |ui| {
            ui.label("Restart the Thumbpad into its USB bootloader?");
            ui.label(RichText::new("Then flash a build with scripts/flash.sh or picotool. Unplug and replug to cancel.").weak());
            ui.horizontal(|ui| {
                if ui.button("Restart into bootloader").clicked() {
                    let _ = self.tx.send(Cmd::Bootloader);
                    self.confirm_bootloader = false;
                }
                if ui.button("Cancel").clicked() {
                    self.confirm_bootloader = false;
                }
            });
        });
    }
}

impl eframe::App for Studio {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_events(&ctx);
        self.record(&ctx);

        let title = format!(
            "Thumbpad Studio{}{}",
            self.path.as_ref().map(|p| format!(" · {}", p.display())).unwrap_or_default(),
            if self.dirty { " •" } else { "" }
        );
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));

        let bar = |fill| egui::Frame::new().fill(fill).inner_margin(egui::Margin::symmetric(12, 8));
        let header = egui::Panel::top("header").frame(bar(HEADER)).show(ui, |ui| self.header(ui));
        // The device's teal rule under the header.
        let r = header.response.rect;
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("header-rule")))
            .hline(r.x_range(), r.bottom(), egui::Stroke::new(2.0, ACCENT));
        egui::Panel::bottom("footer").frame(bar(HEADER)).show(ui, |ui| self.footer(ui));
        egui::Panel::left("device")
            .resizable(false)
            .exact_size(128.0 * MIRROR_SCALE + 20.0 + 32.0)
            .frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(16, 4)))
            .show(ui, |ui| self.device_panel(ui));
        egui::Panel::left("macros")
            .resizable(true)
            .default_size(280.0)
            .frame(egui::Frame::new().fill(HEADER).inner_margin(egui::Margin::symmetric(12, 4)))
            .show(ui, |ui| self.macro_list(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(16, 4)))
            .show(ui, |ui| self.macro_editor(ui));

        if let Some((title, text, at)) = &self.toast {
            if at.elapsed() < TOAST_FOR {
                widgets::toast(&ctx, title, text);
                ctx.request_repaint_after(Duration::from_millis(200));
            } else {
                self.toast = None;
            }
        }
        self.paste_window(&ctx);
        self.bootloader_window(&ctx);
    }
}
