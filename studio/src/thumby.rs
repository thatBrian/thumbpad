//! The drawing of the Thumby Color: `assets/thumby.svg`, rasterised at the
//! size it is shown, with pressed buttons lit.
use egui::{pos2, vec2, Color32, ColorImage, Rect, TextureHandle, TextureOptions, Vec2};
use resvg::{tiny_skia, usvg};
use thumbpad_link::buttons as btn;

const SVG: &str = include_str!("../assets/thumby.svg");
/// The part of the 512x512 drawing that is not empty.
const VIEW: Rect = Rect { min: pos2(0.0, 88.0), max: pos2(512.0, 424.0) };
/// Where the live 128x128 screen goes, in drawing units.
const SCREEN: Rect = Rect { min: pos2(177.5, 167.0), max: pos2(333.5, 323.0) };

pub const ASPECT: f32 = 512.0 / 336.0;

/// (bit, svg id, label, hit area in drawing units)
pub const BUTTONS: [(u16, &str, &str, Rect); 9] = [
    (btn::UP, "btn-up", "Up", hit(58.0, 194.0, 24.0, 26.0)),
    (btn::DOWN, "btn-down", "Down", hit(58.0, 242.0, 24.0, 26.0)),
    (btn::LEFT, "btn-left", "Left", hit(34.0, 218.0, 26.0, 24.0)),
    (btn::RIGHT, "btn-right", "Right", hit(81.0, 218.0, 26.0, 24.0)),
    (btn::A, "btn-a", "A", hit(442.0, 190.0, 39.0, 39.0)),
    (btn::B, "btn-b", "B", hit(391.0, 207.0, 39.0, 39.0)),
    (btn::LB, "btn-l", "L", hit(14.0, 98.0, 100.0, 36.0)),
    (btn::RB, "btn-r", "R", hit(398.0, 98.0, 100.0, 36.0)),
    (btn::MENU, "btn-menu", "Menu", hit(34.0, 296.0, 68.0, 38.0)),
];

const fn hit(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { min: pos2(x, y), max: pos2(x + w, y + h) }
}

fn place(r: Rect, on: Rect) -> Rect {
    let k = on.width() / VIEW.width();
    Rect::from_min_max(on.min + (r.min - VIEW.min) * k, on.min + (r.max - VIEW.min) * k)
}

/// A point on the drawing, for a drawing shown at `on`.
pub fn place_point(p: egui::Pos2, on: Rect) -> egui::Pos2 {
    on.min + (p - VIEW.min) * (on.width() / VIEW.width())
}

/// Buttons under the pointer, as masks.
#[derive(Default)]
pub struct Hits {
    pub hovered: u16,
    pub held: u16,
    pub clicked: u16,
}

fn raster(mask: u16, width: u32, dark_screen: bool) -> Option<ColorImage> {
    let mut svg = SVG.to_string();
    for (bit, id, ..) in BUTTONS {
        if mask & bit != 0 {
            for class in ["btn", "shoulder"] {
                svg = svg.replace(&format!("id=\"{id}\" class=\"{class}\""), &format!("id=\"{id}\" class=\"{class} on\""));
            }
        }
    }
    if dark_screen {
        svg = svg.replace("#333333", "#0F1016");
    }
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default(), &usvg::Resolvers::default()).ok()?;
    let k = width as f32 / VIEW.width();
    let height = (VIEW.height() * k).round() as u32;
    let mut pm = tiny_skia::Pixmap::new(width, height)?;
    let t = tiny_skia::Transform::from_scale(k, k).pre_translate(-VIEW.min.x, -VIEW.min.y);
    resvg::render(&tree, t, &mut pm.as_mut());
    Some(ColorImage::from_rgba_premultiplied([width as usize, height as usize], pm.data()))
}

#[derive(Default)]
pub struct Thumby {
    cache: Option<(u16, u32, bool, TextureHandle)>,
}

impl Thumby {
    /// Draw it `width` points wide at the cursor; returns where it landed.
    pub fn show(&mut self, ui: &mut egui::Ui, width: f32, mask: u16, screen: Option<&TextureHandle>) -> Rect {
        let (rect, _) = ui.allocate_exact_size(Self::size(width), egui::Sense::hover());
        self.paint(ui, rect, mask, screen, false);
        rect
    }

    /// Draw it at `rect`. While `moving`, the last picture is stretched
    /// rather than drawn afresh at every size along the way.
    pub fn paint(&mut self, ui: &egui::Ui, rect: Rect, mask: u16, screen: Option<&TextureHandle>, moving: bool) {
        let px = (rect.width() * ui.ctx().pixels_per_point()).round().max(1.0) as u32;
        let want = (mask, px, screen.is_some());
        if self.cache.as_ref().is_none_or(|c| (c.0, if moving { px } else { c.1 }, c.2) != want) {
            if let Some(img) = raster(mask, px, screen.is_some()) {
                let tex = ui.ctx().load_texture("thumby", img, TextureOptions::LINEAR);
                self.cache = Some((want.0, want.1, want.2, tex));
            }
        }
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        if let Some((.., tex)) = &self.cache {
            ui.painter().image(tex.id(), rect, uv, Color32::WHITE);
        }
        if let Some(s) = screen {
            ui.painter().image(s.id(), place(SCREEN, rect), uv, Color32::WHITE);
        }
    }

    /// What the pointer does to the buttons of a drawing at `rect`.
    pub fn hits(ui: &mut egui::Ui, rect: Rect) -> Hits {
        let mut hits = Hits::default();
        for (bit, id, label, area) in BUTTONS {
            let r = ui.interact(place(area, rect), ui.scope_id().with(id), egui::Sense::click_and_drag());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Thumbpad {label}")));
            if r.is_pointer_button_down_on() {
                hits.held |= bit;
            }
            if r.clicked() {
                hits.clicked |= bit;
            }
            if r.hovered() {
                hits.hovered |= bit;
            }
            r.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        hits
    }

    pub fn size(width: f32) -> Vec2 {
        vec2(width, width / ASPECT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_button_lights_up() {
        let idle = raster(0, 512, true).unwrap();
        for (bit, _, label, _) in BUTTONS {
            let lit = raster(bit, 512, true).unwrap();
            assert_ne!(idle.pixels(), lit.pixels(), "{label} did not light");
        }
    }
}
