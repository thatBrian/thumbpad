//! Colours, type and the light native look.
use std::sync::Arc;

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke};

pub const INK: Color32 = Color32::from_rgb(0x1D, 0x1D, 0x1F);
pub const MUTE: Color32 = Color32::from_rgb(0x7A, 0x7A, 0x80);
pub const FAINT: Color32 = Color32::from_rgb(0xA9, 0xA9, 0xA7);
pub const LINE: Color32 = Color32::from_rgb(0xD8, 0xD8, 0xD6);
pub const SOFT: Color32 = Color32::from_rgb(0xEF, 0xEF, 0xEE);
pub const SIDE: Color32 = Color32::from_rgb(0xEB, 0xEB, 0xEA);
pub const BAR: Color32 = Color32::from_rgb(0xF6, 0xF6, 0xF5);
pub const WELL: Color32 = Color32::from_rgb(0xE4, 0xE4, 0xE2);
pub const BLUE: Color32 = Color32::from_rgb(0x0A, 0x7A, 0xFF);
pub const PALE_BLUE: Color32 = Color32::from_rgb(0xDC, 0xE9, 0xFF);
pub const AMBER: Color32 = Color32::from_rgb(0xFF, 0x9F, 0x0A);
pub const GREEN: Color32 = Color32::from_rgb(0x28, 0xB8, 0x40);
pub const RED: Color32 = Color32::from_rgb(0xE5, 0x35, 0x2B);

/// Folder colours, in `thumbpad_macrofile::COLORS` order.
pub const FOLDERS: [Color32; 6] = [
    AMBER,
    BLUE,
    Color32::from_rgb(0x30, 0xC0, 0x58),
    Color32::from_rgb(0xBF, 0x5A, 0xF2),
    Color32::from_rgb(0xFF, 0x5A, 0x52),
    Color32::from_rgb(0x30, 0xB0, 0xC7),
];

/// What we call the machine Studio runs on.
pub const COMPUTER: &str = if cfg!(target_os = "macos") { "Mac" } else { "computer" };

fn family(name: &'static str) -> FontFamily {
    FontFamily::Name(name.into())
}

pub fn text(s: impl Into<String>) -> RichText {
    RichText::new(s).size(13.0).color(INK)
}
pub fn medium(s: impl Into<String>) -> RichText {
    text(s).family(family("medium"))
}
pub fn bold(s: impl Into<String>) -> RichText {
    text(s).family(family("semibold"))
}
pub fn medium_font(size: f32) -> FontId {
    FontId::new(size, family("medium"))
}
pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, family("semibold"))
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (name, bytes, fam) in [
        ("inter", &include_bytes!("../assets/Inter-Regular.ttf")[..], FontFamily::Proportional),
        ("inter-medium", &include_bytes!("../assets/Inter-Medium.ttf")[..], family("medium")),
        ("inter-semibold", &include_bytes!("../assets/Inter-SemiBold.ttf")[..], family("semibold")),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let mut list = vec![name.to_string()];
        list.extend(fallback.clone());
        fonts.families.insert(fam, list);
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.all_styles_mut(|s| {
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.interact_size.y = 26.0;
        for (_, f) in s.text_styles.iter_mut() {
            f.size = 13.0;
        }
        let v = &mut s.visuals;
        *v = egui::Visuals::light();
        v.panel_fill = Color32::WHITE;
        v.window_fill = Color32::WHITE;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(8);
        v.selection.bg_fill = PALE_BLUE;
        v.selection.stroke = Stroke::new(1.0, BLUE);
        v.text_edit_bg_color = Some(Color32::WHITE);
        let w = &mut v.widgets;
        for (st, fill) in [
            (&mut w.inactive, Color32::WHITE),
            (&mut w.hovered, Color32::from_rgb(0xF4, 0xF4, 0xF3)),
            (&mut w.active, SOFT),
            (&mut w.open, SOFT),
        ] {
            st.weak_bg_fill = fill;
            st.bg_fill = fill;
            st.bg_stroke = Stroke::new(1.0, LINE);
            st.fg_stroke = Stroke::new(1.0, INK);
            st.corner_radius = CornerRadius::same(6);
            st.expansion = 0.0;
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        w.noninteractive.fg_stroke = Stroke::new(1.0, INK);
    });
}
