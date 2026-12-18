//! The device's look, for the desktop: same palette as `thumbpad_ui`
//! (dark navy, slate surfaces, teal accent, orange for warnings and the
//! "sent" toast) and a pixel font for headings, like the device header.
use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, Shadow, Stroke};

pub const BG: Color32 = Color32::from_rgb(0x12, 0x14, 0x1c);
pub const SURFACE: Color32 = Color32::from_rgb(0x24, 0x28, 0x36);
pub const SURFACE_HI: Color32 = Color32::from_rgb(0x30, 0x35, 0x47);
pub const HEADER: Color32 = Color32::from_rgb(0x1b, 0x1e, 0x2a);
pub const FIELD: Color32 = Color32::from_rgb(0x0c, 0x0e, 0x14);
pub const ACCENT: Color32 = Color32::from_rgb(0x3d, 0xd6, 0xb5);
pub const ACCENT_2: Color32 = Color32::from_rgb(0xff, 0x9f, 0x43);
pub const TEXT: Color32 = Color32::WHITE;
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x8a, 0x90, 0xa6);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x0b, 0x1a, 0x17);

pub const RADIUS: u8 = 5;

pub fn pixel() -> FontFamily {
    FontFamily::Name("pixel".into())
}
pub fn pixel_bold() -> FontFamily {
    FontFamily::Name("pixel-bold".into())
}

/// Pixel-font text, upper-cased like the device's headings.
pub fn px(text: impl AsRef<str>, size: f32) -> RichText {
    RichText::new(text.as_ref().to_uppercase()).family(pixel()).size(size)
}
pub fn px_bold(text: impl AsRef<str>, size: f32) -> RichText {
    RichText::new(text.as_ref().to_uppercase()).family(pixel_bold()).size(size)
}
pub fn mono(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::monospace(size))
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "silkscreen".into(),
        Arc::new(FontData::from_static(include_bytes!("../assets/Silkscreen-Regular.ttf"))),
    );
    fonts.font_data.insert(
        "silkscreen-bold".into(),
        Arc::new(FontData::from_static(include_bytes!("../assets/Silkscreen-Bold.ttf"))),
    );
    fonts.families.insert(pixel(), vec!["silkscreen".into()]);
    fonts.families.insert(pixel_bold(), vec!["silkscreen-bold".into()]);
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = BG;
    v.window_fill = HEADER;
    v.window_stroke = Stroke::new(1.0, SURFACE_HI);
    v.window_corner_radius = CornerRadius::same(8);
    v.window_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(140) };
    v.popup_shadow = Shadow::NONE;
    v.extreme_bg_color = FIELD;
    v.faint_bg_color = HEADER;
    v.warn_fg_color = ACCENT_2;
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0, ON_ACCENT);
    let r = CornerRadius::same(RADIUS);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = BG;
    w.noninteractive.weak_bg_fill = BG;
    w.noninteractive.bg_stroke = Stroke::new(1.0, SURFACE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM);
    w.noninteractive.corner_radius = r;
    for (wv, fill) in [(&mut w.inactive, SURFACE), (&mut w.hovered, SURFACE_HI), (&mut w.open, SURFACE_HI)] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.bg_stroke = Stroke::NONE;
        wv.fg_stroke = Stroke::new(1.0, TEXT);
        wv.corner_radius = r;
        wv.expansion = 0.0;
    }
    w.active.bg_fill = ACCENT;
    w.active.weak_bg_fill = ACCENT;
    w.active.bg_stroke = Stroke::NONE;
    w.active.fg_stroke = Stroke::new(1.0, ON_ACCENT);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;
    ctx.set_visuals(v);

    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
    });
}
