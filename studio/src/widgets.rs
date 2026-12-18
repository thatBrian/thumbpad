//! Small controls shared by the screens.
use egui::{vec2, Align2, Button, Color32, CornerRadius, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, WidgetInfo, Role};

use crate::theme::*;

pub fn button(ui: &mut Ui, enabled: bool, label: &str) -> Response {
    ui.add_enabled(enabled, Button::new(text(label)))
}

pub fn primary(ui: &mut Ui, enabled: bool, label: &str) -> Response {
    let (fill, ink) = if enabled { (BLUE, Color32::WHITE) } else { (WELL, FAINT) };
    ui.add_enabled(enabled, Button::new(medium(label).color(ink)).fill(fill).stroke(Stroke::NONE))
}

pub fn link(ui: &mut Ui, label: &str) -> Response {
    ui.add(Button::new(text(label).color(BLUE)).frame(false)).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A frameless glyph button (move, delete).
pub fn glyph(ui: &mut Ui, enabled: bool, glyph: &str, name: &str) -> Response {
    let r = ui.add_enabled(enabled, Button::new(RichText::new(glyph).size(13.0).color(MUTE)).frame(false));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    r.on_hover_text(name)
}

pub fn dot(ui: &mut Ui, color: Color32, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().circle_filled(r.center(), size / 2.0, color);
}

pub fn keycaps(ui: &mut Ui, caps: &[String]) {
    ui.spacing_mut().item_spacing.x = 4.0;
    for c in caps {
        let g = ui.painter().layout_no_wrap(c.clone(), medium_font(12.0), INK);
        let (r, _) = ui.allocate_exact_size(vec2((g.size().x + 14.0).max(25.0), 22.0), Sense::hover());
        let round = CornerRadius::same(5);
        let edge = Color32::from_rgb(0xC6, 0xC6, 0xC4);
        ui.painter().rect_filled(r.translate(vec2(0.0, 1.0)), round, edge);
        ui.painter().rect(r, round, Color32::from_rgb(0xFB, 0xFB, 0xFA), Stroke::new(1.0, edge), StrokeKind::Inside);
        ui.painter().galley(r.center() - g.size() / 2.0, g, INK);
    }
}

/// Keycaps that open the shortcut dialog when clicked.
pub fn shortcut_button(ui: &mut Ui, caps: &[String], name: &str) -> Response {
    let inner = ui.horizontal(|ui| {
        if caps.is_empty() {
            let r = ui.add(Button::new(text("Choose a key…").color(BLUE)).frame(false).sense(Sense::hover()));
            r.rect
        } else {
            keycaps(ui, caps);
            ui.min_rect()
        }
    });
    let r = ui.interact(inner.response.rect, ui.scope_id().with(("shortcut", name)), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Click to change")
}

/// The Macros / Gamepad / Preview switch, centred on `rect`.
pub fn tabs<T: Copy + PartialEq>(ui: &mut Ui, center: egui::Pos2, enabled: bool, tab: &mut T, all: &[(T, &str)]) {
    let w = 92.0;
    let whole = Rect::from_center_size(center, vec2(w * all.len() as f32 + 4.0, 28.0));
    ui.painter().rect_filled(whole, CornerRadius::same(7), WELL);
    for (i, (value, label)) in all.iter().enumerate() {
        let r = Rect::from_min_size(whole.min + vec2(2.0 + w * i as f32, 2.0), vec2(w, 24.0));
        let on = *tab == *value;
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let resp = ui.interact(r, ui.scope_id().with(("tab", i)), sense);
        resp.widget_info(|| WidgetInfo::selected(Role::Tab, enabled, on, *label));
        if on {
            let p = ui.painter();
            p.rect_filled(r.translate(vec2(0.0, 1.0)), CornerRadius::same(5), Color32::from_black_alpha(22));
            p.rect_filled(r, CornerRadius::same(5), Color32::WHITE);
        }
        let ink = if enabled { INK } else { FAINT };
        ui.painter().text(r.center(), Align2::CENTER_CENTER, label, medium_font(13.0), ink);
        if resp.clicked() {
            *tab = *value;
        }
    }
}

pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let (r, mut resp) = ui.allocate_exact_size(vec2(32.0, 19.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| WidgetInfo::selected(Role::Switch, true, *on, name));
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let fill = egui::lerp(egui::Rgba::from(LINE)..=egui::Rgba::from(BLUE), t);
    ui.painter().rect_filled(r, CornerRadius::same(10), fill);
    let x = egui::lerp(r.left() + 9.5..=r.right() - 9.5, t);
    ui.painter().circle_filled(egui::pos2(x, r.center().y), 7.5, Color32::WHITE);
    resp
}

/// One line of text cut to `width` with an ellipsis, painted at `pos`.
pub fn line(ui: &Ui, pos: egui::Pos2, s: &str, font: egui::FontId, color: Color32, width: f32) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let g = ui.painter().layout_job(job);
    let r = Rect::from_min_size(pos, g.size());
    ui.painter().galley(pos, g, color);
    r
}

/// Give a dropdown the name screen readers say.
pub fn named<R>(r: egui::InnerResponse<R>, name: &str) {
    r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, name));
}
