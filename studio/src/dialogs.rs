//! Everything that sits on top of a screen: the shortcut and paste dialogs,
//! the update sheet, and the questions asked before work is lost.
use std::time::{Duration, Instant};

use egui::{vec2, Align2, Color32, ComboBox, CornerRadius, Id, Margin, Modal, TextEdit, Ui};
use thumbpad_format::shortcut::{key_name, ALT, CTRL, GUI, SHIFT};
use thumbpad_format::MAX_STEPS;
use thumbpad_macrofile::OwnedStep;

use crate::model::{caps, key_label, paste_steps, pressed, typable, Sends};
use crate::theme::*;
use crate::widgets::*;
use crate::{Studio, Target};

pub struct Shortcut {
    pub target: Target,
    pub mods: u8,
    pub key: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    Sending,
    Restarting,
    Reconnecting,
    Done,
    Failed(String),
}

pub struct Update {
    pub stage: Stage,
    pub since: Instant,
    pub sent: thumbpad_macrofile::Config,
}

fn modal(name: &str) -> Modal {
    Modal::new(Id::unique(name)).backdrop_color(Color32::from_black_alpha(50)).frame(
        egui::Frame::new().fill(Color32::WHITE).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(22)),
    )
}

/// Right-aligned buttons, primary last.
fn actions(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(12.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), egui::Layout::right_to_left(egui::Align::Center), add);
}

impl Studio {
    pub fn dialogs(&mut self, ctx: &egui::Context) {
        self.shortcut_dialog(ctx);
        self.paste_dialog(ctx);
        self.conflict_dialog(ctx);
        self.discard_dialog(ctx);
        self.close_dialog(ctx);
        self.update_sheet(ctx);
    }

    /// True while a dialog has the keyboard.
    pub fn blocked(&self) -> bool {
        self.shortcut.is_some()
            || self.paste.is_some()
            || self.conflict.is_some()
            || self.update.is_some()
            || self.confirm_discard
            || self.confirm_close
    }

    fn shortcut_dialog(&mut self, ctx: &egui::Context) {
        let Some(s) = &mut self.shortcut else { return };
        // Keys pressed now are the answer, not navigation.
        ctx.memory_mut(|m| m.stop_text_input());
        let (events, mods) = ctx.input(|i| (i.events.clone(), i.modifiers));
        for e in &events {
            if let Some((m, k)) = pressed(e, mods) {
                (s.mods, s.key) = (m, k);
            }
        }
        let mut done = None;
        modal("shortcut").show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(bold("Key or shortcut").size(15.0));
            ui.label(text("Press it now, or pick it below.").color(MUTE));
            ui.add_space(10.0);
            egui::Frame::new().fill(BAR).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(16)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let c = caps(s.mods, s.key);
                    if c.is_empty() {
                        ui.label(text("Waiting for a key…").color(MUTE));
                    } else {
                        keycaps(ui, &c);
                    }
                });
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                for (bit, label) in [(CTRL, 1u8), (ALT, 4), (SHIFT, 2), (GUI, 8)].map(|(b, m)| (b, caps(m, 0).join(""))) {
                    let on = s.mods & bit != 0;
                    let b = egui::Button::new(medium(label).color(if on { Color32::WHITE } else { INK }));
                    if ui.add(if on { b.fill(BLUE) } else { b }).clicked() {
                        s.mods ^= bit;
                    }
                }
                let now = if s.key == 0 { "Choose a key".into() } else { key_label(s.key) };
                named(ComboBox::new("key", "").width(130.0).height(260.0).selected_text(text(now)).show_ui(ui, |ui| {
                    for k in (0x04..=0x73).filter(|k| key_name(*k).is_some()) {
                        ui.selectable_value(&mut s.key, k, key_label(k));
                    }
                }), "Key");
            });
            actions(ui, |ui| {
                if primary(ui, s.mods != 0 || s.key != 0, "Use this").clicked() {
                    done = Some(true);
                }
                if button(ui, true, "Cancel").clicked() {
                    done = Some(false);
                }
            });
        });
        let Some(keep) = done else { return };
        let Some(s) = self.shortcut.take() else { return };
        match s.target {
            Target::Pad(i) if keep => {
                let hold = !matches!(self.doc.draft.pads[i], Sends::Key { hold: false, .. });
                self.doc.draft.pads[i] = Sends::Key { mods: s.mods, key: s.key, hold };
            }
            Target::Step(id, i) => {
                if let Some(m) = self.doc.draft.get_mut(id) {
                    if keep && i < m.steps.len() {
                        m.steps[i] = OwnedStep::Keys(s.mods, s.key);
                    } else if m.steps.get(i) == Some(&OwnedStep::Keys(0, 0)) {
                        m.steps.remove(i); // a new step, cancelled
                    }
                }
            }
            _ => {}
        }
    }

    fn paste_dialog(&mut self, ctx: &egui::Context) {
        let Some(t) = &mut self.paste else { return };
        let used = self.selected.and_then(|id| self.doc.draft.get(id)).map_or(0, |m| m.steps.len());
        let mut close = false;
        let mut add = false;
        let r = modal("paste").show(ctx, |ui| {
            ui.set_width(520.0);
            ui.label(bold("Paste text").size(15.0));
            ui.label(text("The Thumbpad types it out, pressing Return between lines.").color(MUTE));
            ui.add_space(8.0);
            let first = t.is_empty();
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                let r = ui.add(TextEdit::multiline(t).desired_rows(8).desired_width(f32::INFINITY).margin(Margin::same(8)));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Text to paste"));
                if first {
                    r.request_focus();
                }
            });
            let bad: std::collections::BTreeSet<char> = t.chars().filter(|c| !typable(*c)).collect();
            let steps = paste_steps(t).len();
            let fits = used + steps <= MAX_STEPS;
            if !bad.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    let list: Vec<String> = bad.iter().take(12).map(|c| c.to_string()).collect();
                    ui.label(text(format!("Not on a US keyboard: {}", list.join(" "))).color(RED));
                    if link(ui, "Remove them").clicked() {
                        t.retain(typable);
                    }
                });
            } else if !fits {
                ui.label(text(format!("Too long: this needs {steps} steps and {} are free.", MAX_STEPS - used.min(MAX_STEPS))).color(RED));
            }
            actions(ui, |ui| {
                add = primary(ui, bad.is_empty() && fits && !t.is_empty(), "Add to macro").clicked();
                close = button(ui, true, "Cancel").clicked();
            });
        });
        if add {
            let steps = paste_steps(t);
            if let Some(m) = self.selected.and_then(|id| self.doc.draft.get_mut(id)) {
                m.steps.extend(steps);
            }
        }
        if add || close || r.should_close() {
            self.paste = None;
        }
    }

    fn conflict_dialog(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.conflict else { return };
        let mut keep = None;
        modal("conflict").show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(bold("This Thumbpad has different settings").size(15.0));
            ui.label(
                text("You have changes that were never pushed. Keep them to push here later, or load what is on this Thumbpad and lose them.")
                    .color(MUTE),
            );
            actions(ui, |ui| {
                if primary(ui, true, "Keep my changes").clicked() {
                    keep = Some(true);
                }
                if button(ui, true, "Load from Thumbpad").clicked() {
                    keep = Some(false);
                }
            });
        });
        match keep {
            Some(true) => self.doc.rebase(c),
            Some(false) => {
                let c = c.clone();
                self.load(&c);
            }
            None => return,
        }
        self.conflict = None;
    }

    fn discard_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm_discard {
            return;
        }
        let mut answer = None;
        let r = modal("discard").show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(bold("Discard your changes?").size(15.0));
            ui.label(text("Everything goes back to what is on the Thumbpad.").color(MUTE));
            actions(ui, |ui| {
                if primary(ui, true, "Discard changes").clicked() {
                    answer = Some(true);
                }
                if button(ui, true, "Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
        if answer == Some(true) {
            self.doc.draft = self.doc.base.clone();
            self.fix_selection();
        }
        if answer.is_some() || r.should_close() {
            self.confirm_discard = false;
        }
    }

    fn close_dialog(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && self.doc.dirty() && !self.may_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close = true;
        }
        if !self.confirm_close {
            return;
        }
        let mut quit = false;
        let mut stay = false;
        let r = modal("close").show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(bold("Quit without pushing?").size(15.0));
            ui.label(text("Your changes are not on the Thumbpad yet and will be lost.").color(MUTE));
            actions(ui, |ui| {
                stay = primary(ui, true, "Keep editing").clicked();
                quit = button(ui, true, "Quit").clicked();
            });
        });
        if quit {
            self.may_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if stay || quit || r.should_close() {
            self.confirm_close = false;
        }
    }

    fn update_sheet(&mut self, ctx: &egui::Context) {
        let Some(u) = &mut self.update else { return };
        let age = u.since.elapsed();
        if matches!(u.stage, Stage::Restarting | Stage::Reconnecting) && age > Duration::from_secs(20) {
            u.stage = Stage::Failed("The Thumbpad has not come back. Unplug it and plug it in again.".into());
        }
        if u.stage == Stage::Done && age > Duration::from_millis(1100) {
            self.update = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        let at = match &u.stage {
            Stage::Sending => 1,
            Stage::Restarting => 2,
            Stage::Reconnecting => 3,
            Stage::Done => 4,
            Stage::Failed(_) => 0,
        };
        let mut close = false;
        let area = Modal::default_area(Id::unique("update")).anchor(Align2::CENTER_TOP, vec2(0.0, crate::BAR_HEIGHT));
        let frame = egui::Frame::new()
            .fill(Color32::WHITE)
            .corner_radius(CornerRadius { nw: 0, ne: 0, sw: 12, se: 12 })
            .inner_margin(Margin::same(24))
            .shadow(egui::Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(60) });
        Modal::new(Id::unique("update")).area(area).frame(frame).backdrop_color(Color32::from_white_alpha(130)).show(ctx, |ui| {
            ui.set_width(372.0);
            if let Stage::Failed(why) = &u.stage {
                ui.label(bold("The update did not finish").size(15.0));
                ui.label(text(why).color(MUTE));
                ui.label(text("Your changes are still here.").color(MUTE));
                actions(ui, |ui| close = primary(ui, true, "Close").clicked());
                return;
            }
            let done = u.stage == Stage::Done;
            ui.label(bold(if done { "Your Thumbpad is up to date" } else { "Updating your Thumbpad" }).size(15.0));
            ui.label(text(if done { "It is running your new settings." } else { "Keep it plugged in. This takes a few seconds." }).color(MUTE));
            ui.add_space(8.0);
            let n = u.sent.macros.len();
            let steps = [
                format!("Checked {n} macro{} and 6 button settings", if n == 1 { "" } else { "s" }),
                "Sent to the Thumbpad".into(),
                "Restarted the Thumbpad".into(),
                "Read the settings back".into(),
            ];
            for (i, s) in steps.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 20.0), egui::Sense::hover());
                    let c = r.center();
                    if i < at {
                        let st = egui::Stroke::new(1.8, GREEN);
                        ui.painter().line_segment([c + vec2(-4.5, 0.5), c + vec2(-1.5, 3.5)], st);
                        ui.painter().line_segment([c + vec2(-1.5, 3.5), c + vec2(4.5, -4.0)], st);
                    } else if i == at {
                        egui::Spinner::new().size(13.0).color(BLUE).paint_at(ui, r.shrink(1.5));
                    } else {
                        ui.painter().circle_stroke(c, 5.0, egui::Stroke::new(1.5, LINE));
                    }
                    ui.label(text(s).color(if i <= at { INK } else { FAINT }));
                });
            }
            ui.add_space(8.0);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), egui::Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(3), SOFT);
            let mut f = r;
            f.set_width(r.width() * at as f32 / 4.0);
            ui.painter().rect_filled(f, CornerRadius::same(3), BLUE);
        });
        if close {
            self.update = None;
        }
    }
}
