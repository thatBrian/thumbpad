//! The Gamepad view: labels around the device saying what each button sends
//! in Gamepad mode. Click one, or the button itself, to change it.
use egui::{pos2, vec2, Color32, Popup, PopupCloseBehavior, Rect, Role, Sense, Stroke, Ui, UiBuilder, WidgetInfo};
use thumbpad_link::buttons as btn;
use thumbpad_macrofile::Dpad;

use crate::model::{caps, Sends, PAD_NAMES};
use crate::theme::*;
use crate::thumby::{self, Thumby};
use crate::widgets::*;
use crate::{Studio, Target};

/// Size of a label, and of the gap between it and the window edge.
const CARD: egui::Vec2 = vec2(214.0, 64.0);
const MARGIN: f32 = 28.0;

/// One label: which setting (None = D-pad, else an index into `pads`), the
/// side it sits on, its height, and where its line ends, in drawing units.
struct Callout {
    pad: Option<usize>,
    left: bool,
    y: f32,
    tip: egui::Pos2,
    bits: u16,
}

const CALLOUTS: [Callout; 6] = [
    Callout { pad: Some(2), left: true, y: 108.0, tip: pos2(52.0, 124.0), bits: btn::LB },
    Callout { pad: None, left: true, y: 206.0, tip: pos2(46.0, 230.0), bits: btn::UP | btn::DOWN | btn::LEFT | btn::RIGHT },
    Callout { pad: Some(4), left: true, y: 304.0, tip: pos2(46.0, 309.0), bits: btn::MENU },
    Callout { pad: Some(3), left: false, y: 108.0, tip: pos2(460.0, 124.0), bits: btn::RB },
    Callout { pad: Some(0), left: false, y: 190.0, tip: pos2(468.0, 208.0), bits: btn::A },
    Callout { pad: Some(1), left: false, y: 272.0, tip: pos2(418.0, 236.0), bits: btn::B },
];

/// What each button sent on the original gamepad, to go back to.
const DEFAULTS: [u8; 5] = [0, 1, 4, 5, 9];

pub fn button_name(n: u8) -> String {
    let known = match n {
        0 => " (A)",
        1 => " (B)",
        4 => " (L)",
        5 => " (R)",
        8 => " (Select)",
        9 => " (Start)",
        _ => "",
    };
    format!("Button {}{known}", n + 1)
}

pub fn dpad_name(d: Dpad) -> &'static str {
    match d {
        Dpad::Hat => "D-pad",
        Dpad::Arrows => "Arrow keys",
        Dpad::Wasd => "W A S D keys",
        Dpad::Off => "Nothing",
    }
}

/// Progress of a later part of an animation: 0 until `from`, 1 at the end.
fn part(t: f32, from: f32) -> f32 {
    ((t - from) / (1.0 - from)).clamp(0.0, 1.0)
}

fn popup_id(pad: Option<usize>) -> egui::Id {
    egui::Id::unique(("pad-popup", pad))
}

impl Studio {
    /// The labels in `area`, around the device at `rect`. `t`: 0 hidden, 1 all there.
    pub fn callouts(&mut self, ui: &mut Ui, area: Rect, rect: Rect, t: f32) {
        let show = part(t, 0.6);
        if show <= 0.0 {
            return;
        }
        // Clicking a button on the drawing is the same as clicking its label.
        let over = if t >= 1.0 { Thumby::hits(ui, rect) } else { Default::default() };
        for c in &CALLOUTS {
            if over.clicked & c.bits != 0 {
                Popup::open_id(ui.ctx(), popup_id(c.pad));
            }
            let mid = thumby::place_point(pos2(0.0, c.y), rect).y;
            let x = if c.left { area.left() + MARGIN } else { area.right() - MARGIN - CARD.x };
            let slide = (1.0 - show) * if c.left { -24.0 } else { 24.0 };
            let card = Rect::from_min_size(pos2(x + slide, mid - CARD.y / 2.0), CARD);
            let name = c.pad.map_or("D-pad", |i| PAD_NAMES[i]);
            let sense = if t >= 1.0 { Sense::click() } else { Sense::hover() };
            let resp = ui.interact(card, ui.scope_id().with(("callout", c.pad)), sense);
            let (what, keys) = self.sends(c.pad);
            let said = if keys.is_empty() { what.clone() } else { format!("{what} {}", keys.join(" ")) };
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name} sends {said}")));
            let open = Popup::is_id_open(ui.ctx(), popup_id(c.pad));
            let hot = open || resp.hovered() || self.device_mask & c.bits != 0 || over.hovered & c.bits != 0;

            let p = ui.painter().with_clip_rect(area);
            let line = if hot { BLUE } else { Color32::from_gray(0x8E) }.gamma_multiply(show);
            // Out of the label, level, then at an angle to the button.
            let from = pos2(if c.left { card.right() } else { card.left() }, mid);
            let tip = thumby::place_point(c.tip, rect);
            let edge = if c.left { rect.left() } else { rect.right() };
            let elbow = pos2(if c.pad == Some(1) { tip.x + (mid - tip.y).abs() } else { (from.x + edge) / 2.0 }, mid);
            let (first, second) = (from.distance(elbow), elbow.distance(tip));
            let drawn = show * (first + second);
            let st = Stroke::new(if hot { 2.0 } else { 1.4 }, line);
            p.line_segment([from, from.lerp(elbow, (drawn / first).min(1.0))], st);
            if drawn > first {
                p.line_segment([elbow, elbow.lerp(tip, ((drawn - first) / second).min(1.0))], st);
            }
            if show >= 1.0 {
                p.circle(tip, 4.5, if hot { BLUE } else { Color32::WHITE }, Stroke::new(1.6, if hot { BLUE } else { INK }));
            }
            p.rect(card, 9.0, Color32::WHITE.gamma_multiply(show), Stroke::new(if hot { 1.6 } else { 1.0 }, if hot { BLUE } else { LINE }.gamma_multiply(show)), egui::StrokeKind::Inside);

            let mut inner = ui.new_child(UiBuilder::new().id_salt(("card", c.pad)).max_rect(card.shrink2(vec2(13.0, 8.0))));
            inner.set_opacity(show);
            inner.spacing_mut().item_spacing.y = 1.0;
            inner.horizontal(|ui| {
                ui.set_height(18.0);
                ui.label(bold(name));
                let changed = match c.pad {
                    None => self.doc.base.dpad != self.doc.draft.dpad,
                    Some(i) => self.doc.base.pads[i] != self.doc.draft.pads[i],
                };
                if changed {
                    dot(ui, AMBER, 6.0);
                }
            });
            inner.horizontal(|ui| {
                ui.set_height(22.0);
                keycaps(ui, &keys);
                ui.add(egui::Label::new(text(what).color(MUTE)).truncate().selectable(false));
            });
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            Popup::menu(&resp)
                .id(popup_id(c.pad))
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .gap(6.0)
                .frame(egui::Frame::popup(ui.style()).inner_margin(12.0))
                .show(|ui| {
                    ui.set_width(250.0);
                    match c.pad {
                        None => self.dpad_menu(ui),
                        Some(i) => self.pad_menu(ui, i),
                    }
                });
        }
    }

    /// What a button sends: words, and keycaps to show before them.
    fn sends(&self, pad: Option<usize>) -> (String, Vec<String>) {
        let Some(i) = pad else {
            return match self.doc.draft.dpad {
                Dpad::Hat => ("Gamepad D-pad".into(), vec![]),
                d => (dpad_name(d).into(), vec![]),
            };
        };
        match self.doc.draft.pads[i] {
            Sends::Off => ("Nothing".into(), vec![]),
            Sends::Button(n) => (button_name(n), vec![]),
            Sends::Key { mods, key, hold } => (if hold { "held" } else { "once" }.into(), caps(mods, key)),
            Sends::Macro(id) => (self.doc.draft.path(id), vec![]),
        }
    }

    fn dpad_menu(&mut self, ui: &mut Ui) {
        ui.label(bold("D-pad sends"));
        for (v, label) in [
            (Dpad::Hat, "Gamepad D-pad"),
            (Dpad::Arrows, dpad_name(Dpad::Arrows)),
            (Dpad::Wasd, dpad_name(Dpad::Wasd)),
            (Dpad::Off, dpad_name(Dpad::Off)),
        ] {
            if ui.selectable_label(self.doc.draft.dpad == v, label).clicked() {
                self.doc.draft.dpad = v;
                ui.close();
            }
        }
    }

    fn pad_menu(&mut self, ui: &mut Ui, i: usize) {
        let now = self.doc.draft.pads[i];
        let mut new = now;
        let mut open = None;
        ui.label(bold(format!("{} sends", PAD_NAMES[i])));
        if ui.selectable_label(matches!(now, Sends::Button(_)), "Gamepad button").clicked() && !matches!(now, Sends::Button(_)) {
            new = Sends::Button(DEFAULTS[i]);
        }
        if ui.selectable_label(matches!(now, Sends::Key { .. }), "Keyboard key").clicked() && !matches!(now, Sends::Key { .. }) {
            open = Some((0, 0));
        }
        let any = self.doc.draft.macros.first().map(|m| m.id);
        let label = egui::Button::selectable(matches!(now, Sends::Macro(_)), "Macro");
        if ui.add_enabled(any.is_some(), label).clicked() && !matches!(now, Sends::Macro(_)) {
            new = any.map_or(now, Sends::Macro);
        }
        if ui.selectable_label(now == Sends::Off, "Nothing").clicked() {
            new = Sends::Off;
        }
        if now != Sends::Off {
            ui.separator();
        }
        match now {
            Sends::Off => {}
            Sends::Button(n) => {
                egui::Grid::new("buttons").num_columns(4).spacing(vec2(6.0, 6.0)).show(ui, |ui| {
                    for b in 0..16 {
                        let on = b == n;
                        let chip = egui::Button::new(medium(format!("{}", b + 1)).color(if on { Color32::WHITE } else { INK }));
                        let chip = if on { chip.fill(BLUE) } else { chip }.min_size(vec2(56.0, 26.0));
                        let r = ui.add(chip);
                        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, button_name(b)));
                        if r.on_hover_text(button_name(b)).clicked() {
                            new = Sends::Button(b);
                        }
                        if b % 4 == 3 {
                            ui.end_row();
                        }
                    }
                });
            }
            Sends::Key { mods, key, hold } => {
                if shortcut_button(ui, &caps(mods, key), &format!("{} shortcut", PAD_NAMES[i])).clicked() {
                    open = Some((mods, key));
                }
                for (h, label) in [(true, "Hold it down while held"), (false, "Press it once")] {
                    if ui.radio(h == hold, label).clicked() {
                        new = Sends::Key { mods, key, hold: h };
                    }
                }
            }
            Sends::Macro(id) => {
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for m in &self.doc.draft.macros {
                        if ui.selectable_label(m.id == id, self.doc.draft.path(m.id)).clicked() {
                            new = Sends::Macro(m.id);
                        }
                    }
                });
            }
        }
        if PAD_NAMES[i] == "Menu" {
            ui.separator();
            ui.label(text("Holding Menu for 1 second always leaves Gamepad mode.").size(12.0).color(MUTE));
        }
        self.doc.draft.pads[i] = new;
        if let Some((mods, key)) = open {
            ui.close();
            self.open_shortcut(Target::Pad(i), mods, key);
        }
    }
}
