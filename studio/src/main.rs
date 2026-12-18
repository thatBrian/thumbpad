//! Thumbpad Studio: see the Thumbpad's screen live, drive it remotely, and
//! edit, record and push its macros.
mod device;
mod keymap;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

use device::{Cmd, Ev};
use egui::{Color32, Key, RichText, TextureHandle, TextureOptions, Vec2};
use thumbpad_format::shortcut::parse_step;
use thumbpad_format::{MAX_MACROS, MAX_NAME, MAX_STEPS};
use thumbpad_link::{buttons as btn, to_rgb8, Info, SOURCE_FLASH};
use thumbpad_macrofile::{builtins, from_set, from_toml, to_set, to_toml, OwnedMacro};

const MIRROR_SCALE: f32 = 3.0;
/// Longest text a single `type` step carries (the format allows 255).
const TYPE_CHUNK: usize = 200;
/// Gaps shorter than this between recorded keys are not saved as waits.
const MIN_WAIT_MS: u128 = 150;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Thumbpad Studio")
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([900.0, 560.0]),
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
}

impl Studio {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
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

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Thumbpad Studio");
            ui.separator();
            let (dot, text) = match &self.conn {
                Some((port, info)) => (Color32::from_rgb(61, 214, 181), format!("{} · {}", info.version, port)),
                None => (Color32::GRAY, "not connected".into()),
            };
            ui.label(RichText::new("●").color(dot));
            ui.label(text);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let connected = self.conn.is_some();
                if ui.add_enabled(connected, egui::Button::new("Update firmware…")).clicked() {
                    self.confirm_bootloader = true;
                }
                ui.separator();
                let valid = self.compiled().is_ok() && !self.macros.is_empty();
                if ui.add_enabled(connected && valid, egui::Button::new("⬆ Push to device")).clicked() {
                    self.push();
                }
                if ui.add_enabled(connected, egui::Button::new("⬇ Pull from device")).clicked() {
                    let _ = self.tx.send(Cmd::Pull);
                }
                ui.separator();
                if ui.button("Save as…").clicked() {
                    self.save(true);
                }
                if ui.button("Save").clicked() {
                    self.save(false);
                }
                if ui.button("Open…").clicked() {
                    self.open();
                }
            });
        });
    }

    fn device_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        let size = Vec2::splat(128.0 * MIRROR_SCALE);
        let mirror = match &self.screen {
            Some(t) => ui.add(egui::Image::new(t).fit_to_exact_size(size).sense(egui::Sense::click())),
            None => {
                let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
                ui.painter().rect_filled(rect, 6.0, Color32::from_gray(24));
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if self.conn.is_some() { "waiting for the screen…" } else { "no device" },
                    egui::FontId::proportional(16.0),
                    Color32::GRAY,
                );
                resp
            }
        };
        if mirror.clicked() {
            self.keyboard_control = true;
        }

        ui.add_space(8.0);
        let mut held = 0u16;
        let mut pad_button = |ui: &mut egui::Ui, label: &str, bit: u16, w: f32| {
            let b = egui::Button::new(RichText::new(label).size(16.0)).min_size(Vec2::new(w, 34.0));
            let r = ui.add(b);
            if r.is_pointer_button_down_on() {
                held |= bit;
            }
        };
        ui.horizontal(|ui| {
            pad_button(ui, "L", btn::LB, 70.0);
            ui.add_space(128.0 * MIRROR_SCALE - 2.0 * 70.0 - 20.0);
            pad_button(ui, "R", btn::RB, 70.0);
        });
        ui.horizontal(|ui| {
            egui::Grid::new("dpad").spacing([2.0, 2.0]).show(ui, |ui| {
                ui.label("");
                pad_button(ui, "⏶", btn::UP, 40.0);
                ui.label("");
                ui.end_row();
                pad_button(ui, "⏴", btn::LEFT, 40.0);
                ui.label("");
                pad_button(ui, "⏵", btn::RIGHT, 40.0);
                ui.end_row();
                ui.label("");
                pad_button(ui, "⏷", btn::DOWN, 40.0);
                ui.label("");
                ui.end_row();
            });
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.add_space(30.0);
                pad_button(ui, "Menu", btn::MENU, 64.0);
            });
            ui.add_space(24.0);
            ui.vertical(|ui| {
                pad_button(ui, "A", btn::A, 48.0);
                pad_button(ui, "B", btn::B, 48.0);
            });
        });

        ui.add_space(6.0);
        ui.checkbox(&mut self.keyboard_control, "Control with the keyboard")
            .on_hover_text("Arrows = D-pad, Z = A, X = B, Q / W = L / R, Enter = Menu (while no text field is focused)");
        ui.label(
            RichText::new("Remote presses navigate menus; firing a macro needs a real press of A on the Thumby.")
                .small()
                .weak(),
        );

        // Keyboard control, unless typing into a field or recording.
        let ctx = ui.ctx().clone();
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
                        held |= bit;
                    }
                }
            });
        }
        if held != self.sent_mask {
            self.sent_mask = held;
            let _ = self.tx.send(Cmd::Buttons(held));
        }
        if held != 0 {
            ctx.request_repaint(); // keep sampling while held
        }
    }

    fn macro_list(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong(format!("Macros ({}/{MAX_MACROS})", self.macros.len()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(self.macros.len() < MAX_MACROS, egui::Button::new("＋ New")).clicked() {
                    self.macros.push(EditMacro { name: format!("Macro {}", self.macros.len() + 1), steps: vec![] });
                    self.selected = self.macros.len() - 1;
                    self.dirty = true;
                }
            });
        });
        ui.separator();
        egui::ScrollArea::vertical().id_salt("macro-list").show(ui, |ui| {
            let mut action: Option<(usize, i32)> = None; // (index, -1 up / +1 down / 0 delete)
            for i in 0..self.macros.len() {
                let ok = self.macros[i].steps.iter().all(|s| parse_step(s).is_ok()) && !self.macros[i].name.trim().is_empty();
                ui.horizontal(|ui| {
                    let label = if ok { RichText::new(&self.macros[i].name) } else { RichText::new(format!("⚠ {}", self.macros[i].name)).color(Color32::from_rgb(255, 159, 67)) };
                    if ui.selectable_label(self.selected == i, label).clicked() {
                        self.selected = i;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("🗑").on_hover_text("Delete").clicked() {
                            action = Some((i, 0));
                        }
                        if ui.small_button("⏷").on_hover_text("Move down").clicked() {
                            action = Some((i, 1));
                        }
                        if ui.small_button("⏶").on_hover_text("Move up").clicked() {
                            action = Some((i, -1));
                        }
                    });
                });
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
    }

    fn macro_editor(&mut self, ui: &mut egui::Ui) {
        let Some(m) = self.macros.get_mut(self.selected) else {
            ui.centered_and_justified(|ui| ui.label("No macro selected. Pull from the device, open a file, or add one."));
            return;
        };
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label("Name");
            changed |= ui.add(egui::TextEdit::singleline(&mut m.name).char_limit(MAX_NAME).desired_width(260.0)).changed();
            ui.label(RichText::new(format!("{}/{MAX_NAME}", m.name.len())).weak());
        });
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            let rec = if self.recording { RichText::new("⏹ Stop recording").color(Color32::from_rgb(255, 90, 90)) } else { RichText::new("⏺ Record keys") };
            if ui.button(rec).clicked() {
                self.recording = !self.recording;
                self.last_key = None;
                ui.ctx().memory_mut(|mem| mem.stop_text_input());
            }
            ui.checkbox(&mut self.record_waits, "record pauses as waits");
            if ui.button("📋 Paste text…").clicked() {
                self.paste_open = true;
            }
            if ui.button("＋ Step").clicked() && m.steps.len() < MAX_STEPS {
                m.steps.push(String::new());
                changed = true;
            }
        });
        if self.recording {
            ui.label(
                RichText::new("Recording: press keys and chords. Shortcuts the OS keeps for itself (⌘Space, ⌘Tab, ⌘Q) never reach the app; type those as steps instead.")
                    .color(Color32::from_rgb(255, 159, 67)),
            );
        }
        ui.separator();

        egui::ScrollArea::vertical().id_salt("steps").show(ui, |ui| {
            let mut remove = None;
            let mut swap = None;
            let n = m.steps.len();
            for (i, step) in m.steps.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{:>2}", i + 1)).monospace().weak());
                    let err = parse_step(step).err();
                    let edit = egui::TextEdit::singleline(step)
                        .font(egui::TextStyle::Monospace)
                        // Leave room for the status mark and the three row buttons.
                        .desired_width((ui.available_width() - 120.0).max(160.0))
                        .hint_text("cmd+shift+4 · wait 400 · type Hello");
                    let resp = ui.add(edit);
                    changed |= resp.changed();
                    match err {
                        Some(e) if !step.is_empty() => {
                            ui.label(RichText::new("⚠").color(Color32::from_rgb(255, 159, 67))).on_hover_text(e);
                        }
                        _ => {
                            ui.label(RichText::new("✓").color(Color32::from_rgb(61, 214, 181)));
                        }
                    }
                    if ui.small_button("⏶").clicked() && i > 0 {
                        swap = Some((i, i - 1));
                    }
                    if ui.small_button("⏷").clicked() && i + 1 < n {
                        swap = Some((i, i + 1));
                    }
                    if ui.small_button("🗑").clicked() {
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
                ui.label(RichText::new("No steps yet: record keys, paste text, or add a step.").weak());
            }
        });
        if changed {
            self.dirty = true;
        }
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

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(4.0);
            self.toolbar(ui);
            ui.add_space(4.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match self.compiled() {
                    Ok(c) => {
                        let bytes = to_set(&c).map(|b| b.len()).unwrap_or(0);
                        ui.label(RichText::new(format!("✓ valid · {bytes} / {} bytes", thumbpad_format::MAX_SET)).weak());
                    }
                    Err(e) => {
                        ui.label(RichText::new(format!("⚠ {e}")).color(Color32::from_rgb(255, 159, 67)));
                    }
                });
            });
        });
        egui::Panel::left("device")
            .resizable(false)
            .exact_size(128.0 * MIRROR_SCALE + 24.0)
            .show(ui, |ui| self.device_panel(ui));
        egui::Panel::left("macros")
            .resizable(true)
            .default_size(250.0)
            .show(ui, |ui| self.macro_list(ui));
        egui::CentralPanel::default().show(ui, |ui| self.macro_editor(ui));

        self.paste_window(&ctx);
        self.bootloader_window(&ctx);
    }
}
