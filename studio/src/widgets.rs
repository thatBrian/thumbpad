//! Widgets drawn in the device's style.
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};
use thumbpad_link::buttons as btn;

use crate::theme::*;

/// A section title: pixel font, dim, like "Choose a mode".
pub fn section(ui: &mut Ui, title: &str, right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(px(title, 16.0).color(TEXT_DIM));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
    });
    ui.add_space(2.0);
}

/// A rounded badge like the device's `USB` / `KBD` chips.
pub fn badge(ui: &mut Ui, text: &str, fill: Color32) {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(3))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| ui.label(px_bold(text, 12.0).color(ON_ACCENT)));
}

/// Filled teal action, the device's "selected" look.
pub fn primary(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    let b = egui::Button::new(px_bold(text, 14.0).color(if enabled { ON_ACCENT } else { TEXT_DIM }))
        .fill(if enabled { ACCENT } else { SURFACE });
    ui.add_enabled(enabled, b)
}

/// Slate action.
pub fn secondary(ui: &mut Ui, enabled: bool, text: &str) -> Response {
    ui.add_enabled(enabled, egui::Button::new(px(text, 14.0)))
}

/// A footer hint: key in a chip, label dim (`[A] send`).
pub fn hint(ui: &mut Ui, key: &str, label: &str) {
    egui::Frame::new()
        .fill(SURFACE)
        .corner_radius(CornerRadius::same(2))
        .inner_margin(egui::Margin::symmetric(4, 1))
        .show(ui, |ui| ui.label(px(key, 12.0).color(TEXT)));
    ui.label(px(label, 12.0).color(TEXT_DIM));
    ui.add_space(6.0);
}

/// The Thumby's controls, drawn like the device's Gamepad screen. Returns
/// the mask of controls the pointer holds; `lit` lights controls (held by
/// pointer or keyboard).
pub fn controller(ui: &mut Ui, lit: u16) -> u16 {
    let size = vec2(ui.available_width().min(390.0), 180.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter_at(rect);
    let o = rect.min;
    let w = rect.width();
    let mut held = 0u16;

    // (hovered, pressed) for one control.
    let hit = |ui: &mut Ui, r: Rect, id: &str| {
        let resp = ui.interact(r, ui.scope_id().with(id), Sense::click_and_drag());
        (resp.hovered(), resp.is_pointer_button_down_on())
    };
    let fill = |on: bool, hover: bool| if on { ACCENT } else if hover { SURFACE_HI } else { SURFACE };
    let fg = |on: bool| if on { ON_ACCENT } else { TEXT_DIM };

    // Bumpers
    for (x, bit, label) in [(0.0, btn::LB, "L"), (w - 96.0, btn::RB, "R")] {
        let r = Rect::from_min_size(o + vec2(x, 0.0), vec2(96.0, 28.0));
        let (hov, down) = hit(ui, r, label);
        if down {
            held |= bit;
        }
        let on = lit & bit != 0 || held & bit != 0;
        p.rect_filled(r, CornerRadius::same(10), fill(on, hov));
        p.text(r.center(), Align2::CENTER_CENTER, label, FontId::new(14.0, pixel()), fg(on));
    }

    // D-pad: four keys around a hub
    let hub = o + vec2(70.0, 104.0);
    let k = 34.0;
    p.rect_filled(Rect::from_center_size(hub, Vec2::splat(k)), CornerRadius::ZERO, SURFACE);
    for (dx, dy, bit, id) in [(0.0, -1.0, btn::UP, "up"), (0.0, 1.0, btn::DOWN, "down"), (-1.0, 0.0, btn::LEFT, "left"), (1.0, 0.0, btn::RIGHT, "right")] {
        let c = hub + vec2(dx * k, dy * k);
        let r = Rect::from_center_size(c, Vec2::splat(k));
        let (hov, down) = hit(ui, r, id);
        if down {
            held |= bit;
        }
        let on = lit & bit != 0 || held & bit != 0;
        p.rect_filled(r, CornerRadius::same(6), fill(on, hov));
        // arrow
        let tip = c + vec2(dx, dy) * 8.0;
        let base = c - vec2(dx, dy) * 5.0;
        let perp = vec2(dy, dx) * 7.0;
        p.add(egui::Shape::convex_polygon(vec![tip, base + perp, base - perp], fg(on), Stroke::NONE));
    }

    // Face buttons, diagonal like the hardware
    for (c, bit, label) in [(o + vec2(w - 44.0, 88.0), btn::A, "A"), (o + vec2(w - 104.0, 126.0), btn::B, "B")] {
        let r = Rect::from_center_size(c, Vec2::splat(52.0));
        let (hov, down) = hit(ui, r, label);
        if down {
            held |= bit;
        }
        let on = lit & bit != 0 || held & bit != 0;
        p.circle_filled(c, 26.0, fill(on, hov));
        p.text(c, Align2::CENTER_CENTER, label, FontId::new(20.0, pixel_bold()), if on { ON_ACCENT } else { TEXT });
    }

    // Menu
    let mr = Rect::from_center_size(pos2(o.x + w / 2.0, o.y + 166.0), vec2(64.0, 20.0));
    let (hov, down) = hit(ui, mr, "menu");
    if down {
        held |= btn::MENU;
    }
    let on = lit & btn::MENU != 0 || held & btn::MENU != 0;
    p.rect_filled(mr, CornerRadius::same(10), fill(on, hov));
    p.text(mr.center(), Align2::CENTER_CENTER, "MENU", FontId::new(11.0, pixel()), fg(on));

    held
}

/// The live screen in a device-like bezel.
pub fn mirror(ui: &mut Ui, texture: Option<&egui::TextureHandle>, scale: f32, waiting: &str) -> Response {
    let inner = Vec2::splat(128.0 * scale);
    let pad = 10.0;
    let (rect, resp) = ui.allocate_exact_size(inner + Vec2::splat(pad * 2.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(14), HEADER);
    p.rect_stroke(rect, CornerRadius::same(14), Stroke::new(1.0, SURFACE_HI), StrokeKind::Inside);
    let screen = Rect::from_min_size(rect.min + Vec2::splat(pad), inner);
    match texture {
        Some(t) => {
            p.image(t.id(), screen, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.rect_filled(screen, CornerRadius::same(2), BG);
            p.text(screen.center(), Align2::CENTER_CENTER, waiting.to_uppercase(), FontId::new(14.0, pixel()), TEXT_DIM);
        }
    }
    resp
}

/// The orange "Sent" toast from the device, for confirmations.
pub fn toast(ctx: &egui::Context, title: &str, text: &str) {
    egui::Area::new(egui::Id::unique("thumbpad-toast"))
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -48.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(ACCENT_2)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                        let p = ui.painter();
                        p.circle_filled(r.center(), 13.0, ON_ACCENT);
                        let c = r.center();
                        p.line_segment([c + vec2(-6.0, 0.0), c + vec2(-2.0, 4.0)], Stroke::new(2.5, ACCENT_2));
                        p.line_segment([c + vec2(-2.0, 4.0), c + vec2(6.0, -4.0)], Stroke::new(2.5, ACCENT_2));
                        ui.vertical(|ui| {
                            ui.label(px(title, 11.0).color(ON_ACCENT));
                            ui.label(egui::RichText::new(text).color(ON_ACCENT).size(15.0).strong());
                        });
                    });
                });
        });
}
