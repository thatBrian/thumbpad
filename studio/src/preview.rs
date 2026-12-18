//! The Preview screen: the Thumbpad live, driven with the mouse or the
//! keyboard, and a list of what it did.
use std::time::{Duration, Instant};

use egui::{pos2, vec2, Color32, Key, Margin, Rect, Stroke, Ui, UiBuilder};
use thumbpad_link::{buttons as btn, Activity};
use thumbpad_macrofile::Dpad;

use crate::device::Cmd;
use crate::gamepad::button_name;
use crate::model::{caps, describe, Draft, Sends};
use crate::theme::*;
use crate::thumby::Thumby;
use crate::widgets::*;
use crate::{Studio, Tab};

/// A quick click still holds the button this long, so the Thumbpad sees it.
const MIN_HOLD: Duration = Duration::from_millis(60);
const MAX_LINES: usize = 200;
const OUTPUT_WIDTH: f32 = 360.0;
const SLIDE_SECONDS: f32 = 0.4;

const KEYS: [(Key, u16); 9] = [
    (Key::ArrowUp, btn::UP),
    (Key::ArrowDown, btn::DOWN),
    (Key::ArrowLeft, btn::LEFT),
    (Key::ArrowRight, btn::RIGHT),
    (Key::Z, btn::A),
    (Key::X, btn::B),
    (Key::Q, btn::LB),
    (Key::W, btn::RB),
    (Key::Enter, btn::MENU),
];

#[derive(Debug)]
pub struct Line {
    at: String,
    verb: String,
    caps: Vec<String>,
    what: String,
    detail: String,
}

fn button_label(bit: u16) -> &'static str {
    match bit {
        btn::UP => "↑",
        btn::DOWN => "↓",
        btn::LEFT => "←",
        btn::RIGHT => "→",
        btn::A => "A",
        btn::B => "B",
        btn::LB => "L",
        btn::RB => "R",
        _ => "Menu",
    }
}

/// An activity in words. `on` is what the Thumbpad holds, not the edits.
fn line_for(a: Activity, on: &Draft) -> Line {
    let mut l = Line {
        at: chrono::Local::now().format("%H:%M:%S").to_string(),
        verb: String::new(),
        caps: vec![],
        what: String::new(),
        detail: String::new(),
    };
    let name = |i: u8| on.macros.get(i as usize).map(|m| m.name.clone()).unwrap_or_default();
    match a {
        Activity::Press(bit) => {
            l.verb = "Pressed".into();
            l.caps = vec![button_label(bit).into()];
        }
        Activity::Page(p) => {
            l.verb = "Opened".into();
            l.what = ["Mode picker", "Gamepad", "Macros"].get(p as usize).copied().unwrap_or("").into();
        }
        Activity::Folder(f) => {
            l.verb = "Opened".into();
            l.what = format!("{} folder", on.folders.get(f as usize).map(|f| f.name.as_str()).unwrap_or(""));
        }
        Activity::Select(i) => {
            l.verb = "Selected".into();
            l.what = name(i);
        }
        Activity::Run { index, sent } => {
            l.verb = if sent { "Sent" } else { "Ran" }.into();
            l.what = name(index);
            l.detail = on.macros.get(index as usize).map(|m| describe(&m.steps, true)).unwrap_or_default();
        }
        Activity::Held(_) => {} // lights the drawing, not the list
        Activity::Pad { bit, sent } => {
            l.verb = "Gamepad".into();
            let slot = [btn::A, btn::B, btn::LB, btn::RB, btn::MENU].iter().position(|b| *b == bit);
            let b = button_label(bit);
            let mut types = false;
            match slot.map(|s| on.pads[s]) {
                None => match on.dpad {
                    Dpad::Hat => l.what = format!("D-pad {b}"),
                    Dpad::Off => l.what = format!("D-pad {b} sends nothing"),
                    d => {
                        types = true;
                        l.what = format!("D-pad {b}");
                        let wasd = match bit {
                            btn::UP => "W",
                            btn::DOWN => "S",
                            btn::LEFT => "A",
                            _ => "D",
                        };
                        l.caps = vec![if d == Dpad::Wasd { wasd } else { b }.into()];
                    }
                },
                Some(Sends::Off) => l.what = format!("{b} sends nothing"),
                Some(Sends::Button(n)) => l.what = format!("{b} · {}", button_name(n)),
                Some(Sends::Key { mods, key, .. }) => {
                    types = true;
                    l.what = b.into();
                    l.caps = caps(mods, key);
                }
                Some(Sends::Macro(id)) => {
                    types = true;
                    l.what = format!("{b} · {}", on.path(id));
                    l.detail = on.get(id).map(|m| describe(&m.steps, true)).unwrap_or_default();
                }
            }
            if types && !sent && l.detail.is_empty() {
                l.detail = "Not typed".into();
            }
        }
    }
    l
}

impl Studio {
    pub fn log_activity(&mut self, a: Activity) {
        self.output.push(line_for(a, &self.doc.base));
        if self.output.len() > MAX_LINES {
            self.output.remove(0);
        }
    }

    /// Preview and Gamepad are one screen: the device, with the Output list
    /// beside it or the labels around it. Switching slides between the two.
    pub fn device_screen(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let t = ctx.animate_bool_with_time_and_easing(
            egui::Id::unique("gamepad-view"),
            self.tab == Tab::Gamepad,
            SLIDE_SECONDS,
            egui::emath::easing::cubic_in_out,
        );
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BAR)).show(ui, |ui| {
            let all = ui.max_rect();
            let panel = Rect::from_min_size(pos2(all.right() - OUTPUT_WIDTH * (1.0 - t), all.top()), vec2(OUTPUT_WIDTH, all.height()));
            let stage = Rect::from_min_max(all.min, pos2(panel.left(), all.bottom()));
            self.stage(ui, stage, t);
            if t < 1.0 {
                ui.painter().rect_filled(panel, 0.0, Color32::WHITE);
                ui.painter().vline(panel.left(), panel.y_range(), Stroke::new(1.0, LINE));
                let mut ui = ui.new_child(UiBuilder::new().id_salt("output").max_rect(panel));
                ui.set_clip_rect(panel.intersect(all));
                self.output_panel(&mut ui);
            }
            // Last, so its lines lie over the device.
            let rect = self.device_at(stage, t);
            self.callouts(ui, stage, rect, t);
        });
    }

    /// Where the device goes: filling the stage in Preview, and smaller in
    /// Gamepad to leave room for the labels.
    fn device_at(&self, stage: Rect, t: f32) -> Rect {
        let fit = |w: f32| w.min((stage.height() - 130.0) * crate::thumby::ASPECT).min(900.0);
        let width = egui::lerp(fit(stage.width() - 80.0)..=fit(stage.width() - 2.0 * 310.0), t);
        Rect::from_center_size(stage.center() - vec2(0.0, 16.0), Thumby::size(width))
    }

    fn stage(&mut self, ui: &mut Ui, stage: Rect, t: f32) {
        let rect = self.device_at(stage, t);
        self.thumby.paint(ui, rect, self.sent_mask | self.device_mask, self.screen.as_ref(), t > 0.0 && t < 1.0);
        let below = Rect::from_min_size(pos2(stage.left(), rect.bottom() + 18.0), vec2(stage.width(), 28.0));
        if t >= 1.0 {
            ui.painter().text(
                below.center(),
                egui::Align2::CENTER_CENTER,
                "Click a button to change what it sends, or press it on the Thumbpad to find it. Nothing is sent while this is open.",
                egui::FontId::proportional(13.0),
                MUTE,
            );
        }
        if t > 0.0 {
            return;
        }

        if self.doc.dirty() {
            let mut ui = ui.new_child(UiBuilder::new().id_salt("dirty").max_rect(stage.shrink2(vec2(24.0, 16.0))));
            ui.horizontal(|ui| {
                dot(ui, AMBER, 8.0);
                ui.label(text("This runs what is on the Thumbpad. Push your changes to try them here.").color(MUTE));
            });
        }
        // Nothing here takes typing: the keys belong to the Thumbpad.
        let ctx = ui.ctx().clone();
        ctx.memory_mut(|m| m.stop_text_input());
        let mut held = 0;
        if !self.blocked() {
            ctx.input(|i| {
                for (key, bit) in KEYS {
                    if i.key_down(key) || i.key_pressed(key) {
                        held |= bit;
                    }
                }
            });
        }
        held |= Thumby::hits(ui, rect).held;
        self.hold(&ctx, held);

        let hints = Rect::from_center_size(below.center(), vec2(450.0, 28.0));
        let mut ui = ui.new_child(UiBuilder::new().id_salt("hints").max_rect(hints).layout(egui::Layout::left_to_right(egui::Align::Center)));
        for (keys, name) in [(&["←", "↑", "↓", "→"][..], "D-pad"), (&["Z"], "A"), (&["X"], "B"), (&["Q", "W"], "L R"), (&["Return"], "Menu")] {
            keycaps(&mut ui, &keys.iter().map(|s| s.to_string()).collect::<Vec<_>>());
            ui.label(text(name).color(MUTE));
            ui.add_space(8.0);
        }
    }

    /// Send the held buttons, stretching quick taps to `MIN_HOLD`.
    fn hold(&mut self, ctx: &egui::Context, held: u16) {
        let now = Instant::now();
        let fresh = held & !self.sent_mask;
        if fresh != 0 {
            self.latched = Some((fresh, now));
        }
        let mut mask = held;
        if let Some((bits, at)) = self.latched {
            if now - at < MIN_HOLD {
                mask |= bits;
                ctx.request_repaint_after(MIN_HOLD - (now - at));
            } else {
                self.latched = None;
            }
        }
        if mask != self.sent_mask {
            self.sent_mask = mask;
            let _ = self.tx.send(Cmd::Buttons(mask));
            ctx.request_repaint();
        }
    }

    /// Leaving Preview: let go of everything.
    pub fn release_buttons(&mut self) {
        if self.sent_mask != 0 {
            self.sent_mask = 0;
            let _ = self.tx.send(Cmd::Buttons(0));
        }
        self.latched = None;
    }

    fn output_panel(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let pad = |x, y| egui::Frame::new().inner_margin(Margin::symmetric(x, y));
        pad(18, 12).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(bold("Output").size(15.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    switch(ui, &mut self.live, "Send to computer");
                    ui.label(text("Send to computer").size(12.0).color(MUTE));
                });
            });
        });
        ui.separator();
        let note = if self.live {
            format!("Live: buttons you press on the Thumbpad type on this {COMPUTER}. From here you can move around and use gamepad buttons, but not type.")
        } else {
            format!("Test mode: nothing is typed on this {COMPUTER}. You see what the Thumbpad would send.")
        };
        pad(18, 10).fill(BAR).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(text(note).size(12.0).color(MUTE));
        });
        ui.separator();
        let h = ui.available_height() - 42.0;
        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(h).min_scrolled_height(h).show(ui, |ui| {
            if self.output.is_empty() {
                ui.add_space(28.0);
                ui.vertical_centered(|ui| ui.label(text("Press a button to see what it does.").color(MUTE)));
            }
            for (i, l) in self.output.iter().rev().enumerate() {
                let ran = l.verb == "Ran" || l.verb == "Sent";
                let fill = if i == 0 && ran { Color32::from_rgb(0xF1, 0xF6, 0xFF) } else { Color32::WHITE };
                let r = pad(18, 8).fill(fill).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(vec2(60.0, 26.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.label(text(&l.at).color(FAINT));
                        });
                        ui.vertical(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(if ran { text(&l.verb) } else { text(&l.verb).color(MUTE) });
                                if !l.what.is_empty() {
                                    ui.label(if ran { bold(&l.what) } else { text(&l.what) });
                                }
                                keycaps(ui, &l.caps);
                            });
                            if !l.detail.is_empty() {
                                ui.label(text(&l.detail).size(12.0).color(MUTE));
                            }
                        });
                    });
                });
                let r = r.response.rect;
                ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, SOFT));
            }
        });
        ui.separator();
        pad(18, 8).show(ui, |ui| {
            if link(ui, "Clear").clicked() {
                self.output.clear();
            }
        });
    }
}
