//! Thumbpad UI: every screen of the firmware, drawn onto any
//! `embedded-graphics` target. The same code runs in the desktop simulator
//! and on the Thumby Color's 128x128 RGB565 panel.
#![no_std]

pub mod app;

use embedded_graphics::{
    mono_font::{
        ascii::{FONT_5X8, FONT_6X10, FONT_6X13_BOLD, FONT_7X13_BOLD},
        MonoTextStyle,
    },
    pixelcolor::Rgb565,
    prelude::*,
    primitives::{Circle, Line, PrimitiveStyle, Rectangle, RoundedRectangle, Triangle},
    text::{Alignment, Baseline, Text, TextStyleBuilder},
};

/// Build version shown on the mode picker: the git commit, set by
/// `scripts/build.sh` through `THUMBPAD_VERSION`; "dev" in the simulator.
pub const VERSION: &str = match option_env!("THUMBPAD_VERSION") {
    Some(v) => v,
    None => "dev",
};

pub const WIDTH: u32 = 128;
pub const HEIGHT: u32 = 128;

const HEADER_H: u32 = 16;
const FOOTER_Y: i32 = 117;
const ROW_H: u32 = 16;
const LIST_TOP: i32 = 20;
const VISIBLE_ROWS: usize = 6;
const MAX_NAME_CHARS: usize = 17;

/// Colour palette. Dark background, one bright accent, high contrast text:
/// the panel is under an inch across, so subtle greys disappear.
pub mod palette {
    use embedded_graphics::pixelcolor::Rgb565;
    use embedded_graphics::prelude::RgbColor;

    const fn rgb(r: u8, g: u8, b: u8) -> Rgb565 {
        Rgb565::new(r >> 3, g >> 2, b >> 3)
    }

    pub const BG: Rgb565 = rgb(0x12, 0x14, 0x1c);
    pub const SURFACE: Rgb565 = rgb(0x24, 0x28, 0x36);
    pub const HEADER: Rgb565 = rgb(0x1b, 0x1e, 0x2a);
    pub const ACCENT: Rgb565 = rgb(0x3d, 0xd6, 0xb5);
    pub const ACCENT_2: Rgb565 = rgb(0xff, 0x9f, 0x43);
    pub const TEXT: Rgb565 = Rgb565::WHITE;
    pub const TEXT_DIM: Rgb565 = rgb(0x8a, 0x90, 0xa6);
    pub const ON_ACCENT: Rgb565 = rgb(0x0b, 0x1a, 0x17);
}
use palette::*;

/// Physical buttons on the Thumby Color.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Buttons {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub a: bool,
    pub b: bool,
    pub lb: bool,
    pub rb: bool,
    pub menu: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Gamepad,
    Macros,
}

/// The macros and how they are filed into folders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Library<'a> {
    pub names: &'a [&'a str],
    /// For each macro, its folder; `NO_FOLDER` (or a missing entry) = none.
    pub folder_of: &'a [u8],
    pub folders: &'a [&'a str],
}

pub const NO_FOLDER: u8 = 0xFF;

/// One line of the macro list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Folder(usize),
    Macro(usize),
}

impl<'a> Library<'a> {
    fn filed(&self, i: usize) -> Option<usize> {
        let f = self.folder_of.get(i).copied().unwrap_or(NO_FOLDER) as usize;
        (f < self.folders.len()).then_some(f)
    }

    /// The list inside `folder`, or the top level: folders first, then the
    /// macros that are in none.
    pub fn rows(self, folder: Option<usize>) -> impl Iterator<Item = Row> + 'a {
        let folders = if folder.is_none() { self.folders.len() } else { 0 };
        (0..folders)
            .map(Row::Folder)
            .chain((0..self.names.len()).filter(move |i| self.filed(*i) == folder).map(Row::Macro))
    }

    pub fn name(&self, row: Row) -> &'a str {
        match row {
            Row::Folder(f) => self.folders.get(f),
            Row::Macro(i) => self.names.get(i),
        }
        .copied()
        .unwrap_or("")
    }
}

/// Everything the UI needs to draw one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen<'a> {
    /// Boot screen: choose what the device acts as.
    ModePicker { selected: Mode },
    /// Gamepad mode: live view of pressed buttons.
    Gamepad { buttons: Buttons, usb_connected: bool },
    /// Macro mode: scrollable list; `toast` shows a "sent" banner.
    MacroList {
        lib: Library<'a>,
        folder: Option<usize>,
        /// Index into `lib.rows(folder)`.
        selected: usize,
        toast: Option<&'a str>,
    },
}

pub fn draw<D: DrawTarget<Color = Rgb565>>(screen: &Screen, d: &mut D) -> Result<(), D::Error> {
    d.clear(BG)?;
    match *screen {
        Screen::ModePicker { selected } => mode_picker(d, selected),
        Screen::Gamepad { buttons, usb_connected } => gamepad(d, buttons, usb_connected),
        Screen::MacroList { lib, folder, selected, toast } => macro_list(d, lib, folder, selected, toast),
    }
}

/// Shown while L + R + Menu are held: `progress` 0..=100; at 100 the device
/// is about to reboot into the USB bootloader.
pub fn draw_bootloader<D: DrawTarget<Color = Rgb565>>(d: &mut D, progress: u8) -> Result<(), D::Error> {
    d.clear(BG)?;
    header(d, "UPDATE", Some(("USB", ACCENT_2)))?;
    let done = progress >= 100;
    let big = MonoTextStyle::new(&FONT_7X13_BOLD, TEXT);
    let small = MonoTextStyle::new(&FONT_5X8, TEXT_DIM);
    if done {
        text(d, "Bootloader", Point::new(64, 52), big, Alignment::Center)?;
        text(d, "Ready to flash", Point::new(64, 72), small, Alignment::Center)?;
    } else {
        text(d, "Keep holding", Point::new(64, 46), big, Alignment::Center)?;
        text(d, "L + R + MENU", Point::new(64, 62), MonoTextStyle::new(&FONT_6X10, TEXT), Alignment::Center)?;
        let track = Rectangle::new(Point::new(14, 80), Size::new(100, 8));
        RoundedRectangle::with_equal_corners(track, Size::new(3, 3))
            .into_styled(fill(SURFACE))
            .draw(d)?;
        let w = progress.min(100) as u32;
        if w > 0 {
            RoundedRectangle::with_equal_corners(
                Rectangle::new(track.top_left, Size::new(w, 8)),
                Size::new(3, 3),
            )
            .into_styled(fill(ACCENT_2))
            .draw(d)?;
        }
        text(d, "Release to cancel", Point::new(64, 100), small, Alignment::Center)?;
    }
    Ok(())
}

/// Alignment check: a 1 px white border on the outermost pixels and a red
/// one 2 px in. All four white edges visible means the panel offset is exact;
/// a missing white edge with its red line visible means off by one there.
pub fn draw_edge_test<D: DrawTarget<Color = Rgb565>>(d: &mut D) -> Result<(), D::Error> {
    d.clear(Rgb565::BLACK)?;
    Rectangle::new(Point::zero(), Size::new(WIDTH, HEIGHT))
        .into_styled(stroke(Rgb565::WHITE, 1))
        .draw(d)?;
    Rectangle::new(Point::new(2, 2), Size::new(WIDTH - 4, HEIGHT - 4))
        .into_styled(stroke(Rgb565::RED, 1))
        .draw(d)?;
    let small = MonoTextStyle::new(&FONT_5X8, TEXT);
    let dim = MonoTextStyle::new(&FONT_5X8, TEXT_DIM);
    text(d, "EDGE TEST", Point::new(64, 40), MonoTextStyle::new(&FONT_7X13_BOLD, TEXT), Alignment::Center)?;
    text(d, "White line on all", Point::new(64, 60), small, Alignment::Center)?;
    text(d, "4 outer edges?", Point::new(64, 70), small, Alignment::Center)?;
    text(d, "Red line 2px inside", Point::new(64, 86), dim, Alignment::Center)?;
    text(d, "A to exit", Point::new(64, 104), small, Alignment::Center)?;
    Ok(())
}

// ---------------------------------------------------------------- helpers

fn fill(c: Rgb565) -> PrimitiveStyle<Rgb565> {
    PrimitiveStyle::with_fill(c)
}

fn stroke(c: Rgb565, w: u32) -> PrimitiveStyle<Rgb565> {
    PrimitiveStyle::with_stroke(c, w)
}

fn text<D: DrawTarget<Color = Rgb565>>(
    d: &mut D,
    s: &str,
    at: Point,
    style: MonoTextStyle<'_, Rgb565>,
    align: Alignment,
) -> Result<(), D::Error> {
    let ts = TextStyleBuilder::new()
        .alignment(align)
        .baseline(Baseline::Middle)
        .build();
    Text::with_text_style(s, at, style, ts).draw(d)?;
    Ok(())
}

fn truncate(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

fn header<D: DrawTarget<Color = Rgb565>>(
    d: &mut D,
    title: &str,
    badge: Option<(&str, Rgb565)>,
) -> Result<(), D::Error> {
    Rectangle::new(Point::zero(), Size::new(WIDTH, HEADER_H))
        .into_styled(fill(HEADER))
        .draw(d)?;
    Line::new(Point::new(0, HEADER_H as i32), Point::new(WIDTH as i32 - 1, HEADER_H as i32))
        .into_styled(stroke(ACCENT, 1))
        .draw(d)?;
    text(
        d,
        title,
        Point::new(5, 8),
        MonoTextStyle::new(&FONT_7X13_BOLD, TEXT),
        Alignment::Left,
    )?;
    if let Some((label, color)) = badge {
        let w = label.len() as u32 * 5 + 6;
        let r = Rectangle::new(Point::new(WIDTH as i32 - 4 - w as i32, 3), Size::new(w, 10));
        RoundedRectangle::with_equal_corners(r, Size::new(3, 3))
            .into_styled(fill(color))
            .draw(d)?;
        text(
            d,
            label,
            r.center() + Point::new(0, 0),
            MonoTextStyle::new(&FONT_5X8, ON_ACCENT),
            Alignment::Center,
        )?;
    }
    Ok(())
}

/// Footer hints, e.g. `[("A", "send"), ("B", "back")]`.
fn footer<D: DrawTarget<Color = Rgb565>>(d: &mut D, hints: &[(&str, &str)]) -> Result<(), D::Error> {
    let mut x = 4;
    for (key, label) in hints {
        let chip = Rectangle::new(Point::new(x, FOOTER_Y), Size::new(key.len() as u32 * 5 + 4, 9));
        RoundedRectangle::with_equal_corners(chip, Size::new(2, 2))
            .into_styled(fill(SURFACE))
            .draw(d)?;
        text(
            d,
            key,
            chip.center(),
            MonoTextStyle::new(&FONT_5X8, TEXT),
            Alignment::Center,
        )?;
        x += chip.size.width as i32 + 3;
        text(
            d,
            label,
            Point::new(x, FOOTER_Y + 4),
            MonoTextStyle::new(&FONT_5X8, TEXT_DIM),
            Alignment::Left,
        )?;
        x += label.len() as i32 * 5 + 7;
    }
    Ok(())
}

// ---------------------------------------------------------------- screens

fn mode_picker<D: DrawTarget<Color = Rgb565>>(d: &mut D, selected: Mode) -> Result<(), D::Error> {
    header(d, "THUMBPAD", None)?;
    text(
        d,
        VERSION,
        Point::new(WIDTH as i32 - 4, 8),
        MonoTextStyle::new(&FONT_5X8, TEXT_DIM),
        Alignment::Right,
    )?;
    text(
        d,
        "Choose a mode",
        Point::new(64, 27),
        MonoTextStyle::new(&FONT_6X10, TEXT_DIM),
        Alignment::Center,
    )?;

    for (i, (mode, label)) in [(Mode::Gamepad, "Gamepad"), (Mode::Macros, "Macros")]
        .into_iter()
        .enumerate()
    {
        let active = mode == selected;
        let card = Rectangle::new(Point::new(6, 36 + i as i32 * 38), Size::new(116, 34));
        let rr = RoundedRectangle::with_equal_corners(card, Size::new(5, 5));
        if active {
            rr.into_styled(fill(ACCENT)).draw(d)?;
        } else {
            rr.into_styled(fill(SURFACE)).draw(d)?;
        }
        let fg = if active { ON_ACCENT } else { TEXT };
        let icon_center = Point::new(card.top_left.x + 20, card.center().y);
        match mode {
            Mode::Gamepad => gamepad_icon(d, icon_center, fg, if active { ACCENT } else { SURFACE })?,
            Mode::Macros => keyboard_icon(d, icon_center, fg, if active { ACCENT } else { SURFACE })?,
        }
        text(
            d,
            label,
            Point::new(card.top_left.x + 40, card.center().y - 4),
            MonoTextStyle::new(&FONT_7X13_BOLD, fg),
            Alignment::Left,
        )?;
        let sub = match mode {
            Mode::Gamepad => "USB controller",
            Mode::Macros => "Keystrokes",
        };
        text(
            d,
            sub,
            Point::new(card.top_left.x + 40, card.center().y + 7),
            MonoTextStyle::new(&FONT_5X8, if active { ON_ACCENT } else { TEXT_DIM }),
            Alignment::Left,
        )?;
    }
    footer(d, &[("DPAD", "pick"), ("A", "start")])
}

fn gamepad_icon<D: DrawTarget<Color = Rgb565>>(
    d: &mut D,
    c: Point,
    fg: Rgb565,
    bg: Rgb565,
) -> Result<(), D::Error> {
    let body = Rectangle::with_center(c, Size::new(26, 15));
    RoundedRectangle::with_equal_corners(body, Size::new(6, 6))
        .into_styled(fill(fg))
        .draw(d)?;
    // d-pad
    Rectangle::with_center(c + Point::new(-6, 0), Size::new(7, 2)).into_styled(fill(bg)).draw(d)?;
    Rectangle::with_center(c + Point::new(-6, 0), Size::new(2, 7)).into_styled(fill(bg)).draw(d)?;
    // face buttons
    Circle::with_center(c + Point::new(5, 2), 3).into_styled(fill(bg)).draw(d)?;
    Circle::with_center(c + Point::new(8, -2), 3).into_styled(fill(bg)).draw(d)?;
    Ok(())
}

fn keyboard_icon<D: DrawTarget<Color = Rgb565>>(
    d: &mut D,
    c: Point,
    fg: Rgb565,
    bg: Rgb565,
) -> Result<(), D::Error> {
    let body = Rectangle::with_center(c, Size::new(26, 15));
    RoundedRectangle::with_equal_corners(body, Size::new(2, 2))
        .into_styled(fill(fg))
        .draw(d)?;
    for row in 0..2 {
        for col in 0..5 {
            Rectangle::new(
                body.top_left + Point::new(3 + col * 4, 3 + row * 4),
                Size::new(3, 3),
            )
            .into_styled(fill(bg))
            .draw(d)?;
        }
    }
    Rectangle::new(body.top_left + Point::new(6, 11), Size::new(14, 2))
        .into_styled(fill(bg))
        .draw(d)?;
    Ok(())
}

fn gamepad<D: DrawTarget<Color = Rgb565>>(
    d: &mut D,
    b: Buttons,
    usb: bool,
) -> Result<(), D::Error> {
    header(
        d,
        "GAMEPAD",
        Some(if usb { ("USB", ACCENT) } else { ("NO USB", ACCENT_2) }),
    )?;

    let on = |p: bool| if p { ACCENT } else { SURFACE };

    // Bumpers
    for (x, pressed, label) in [(6, b.lb, "L"), (86, b.rb, "R")] {
        let r = Rectangle::new(Point::new(x, 24), Size::new(36, 12));
        RoundedRectangle::with_equal_corners(r, Size::new(4, 4))
            .into_styled(fill(on(pressed)))
            .draw(d)?;
        text(
            d,
            label,
            r.center(),
            MonoTextStyle::new(&FONT_6X10, if pressed { ON_ACCENT } else { TEXT_DIM }),
            Alignment::Center,
        )?;
    }

    // D-pad: four arms around a hub
    let hub = Point::new(34, 68);
    let arm = 14;
    let arms = [
        (Point::new(0, -arm), b.up),
        (Point::new(0, arm), b.down),
        (Point::new(-arm, 0), b.left),
        (Point::new(arm, 0), b.right),
    ];
    Rectangle::with_center(hub, Size::new(14, 14))
        .into_styled(fill(SURFACE))
        .draw(d)?;
    for (off, pressed) in arms {
        let r = Rectangle::with_center(hub + off, Size::new(14, 14));
        RoundedRectangle::with_equal_corners(r, Size::new(3, 3))
            .into_styled(fill(on(pressed)))
            .draw(d)?;
        // direction arrow
        let tip = hub + off + Point::new(off.x.signum() * 3, off.y.signum() * 3);
        let base = hub + off - Point::new(off.x.signum() * 2, off.y.signum() * 2);
        let perp = Point::new(off.y.signum() * 3, off.x.signum() * 3);
        Triangle::new(tip, base + perp, base - perp)
            .into_styled(fill(if pressed { ON_ACCENT } else { TEXT_DIM }))
            .draw(d)?;
    }

    // Face buttons, diagonal like the hardware
    for (c, pressed, label) in [
        (Point::new(103, 60), b.a, "A"),
        (Point::new(85, 76), b.b, "B"),
    ] {
        Circle::with_center(c, 20)
            .into_styled(fill(on(pressed)))
            .draw(d)?;
        text(
            d,
            label,
            c + Point::new(1, 0),
            MonoTextStyle::new(&FONT_6X13_BOLD, if pressed { ON_ACCENT } else { TEXT }),
            Alignment::Center,
        )?;
    }

    // Menu
    let menu = Rectangle::with_center(Point::new(64, 101), Size::new(24, 8));
    RoundedRectangle::with_equal_corners(menu, Size::new(4, 4))
        .into_styled(fill(on(b.menu)))
        .draw(d)?;

    footer(d, &[("MENU", "hold to exit")])
}

fn macro_list<D: DrawTarget<Color = Rgb565>>(
    d: &mut D,
    lib: Library,
    folder: Option<usize>,
    selected: usize,
    toast: Option<&str>,
) -> Result<(), D::Error> {
    let title = folder.map_or("MACROS", |f| truncate(lib.name(Row::Folder(f)), 13));
    header(d, title, Some(("KBD", ACCENT)))?;

    let count = lib.rows(folder).count();
    if count == 0 {
        text(
            d,
            if folder.is_some() { "Empty folder" } else { "No macros yet" },
            Point::new(64, 58),
            MonoTextStyle::new(&FONT_6X10, TEXT),
            Alignment::Center,
        )?;
        text(
            d,
            "Upload over USB",
            Point::new(64, 72),
            MonoTextStyle::new(&FONT_5X8, TEXT_DIM),
            Alignment::Center,
        )?;
        return footer(d, &[("B", "back")]);
    }

    let selected = selected.min(count - 1);
    // Keep the selection visible, scrolling as late as possible.
    let first = selected.saturating_sub(VISIBLE_ROWS - 1).min(count.saturating_sub(VISIBLE_ROWS));
    let scrolls = count > VISIBLE_ROWS;
    let row_w = if scrolls { WIDTH - 12 } else { WIDTH - 8 };

    for (slot, (i, entry)) in lib.rows(folder).enumerate().skip(first).take(VISIBLE_ROWS).enumerate() {
        let y = LIST_TOP + slot as i32 * ROW_H as i32;
        let row = Rectangle::new(Point::new(4, y), Size::new(row_w, ROW_H - 2));
        let active = i == selected;
        if active {
            RoundedRectangle::with_equal_corners(row, Size::new(4, 4))
                .into_styled(fill(ACCENT))
                .draw(d)?;
        }
        let fg = if active { ON_ACCENT } else { TEXT };
        let style = MonoTextStyle::new(&FONT_6X10, fg);
        let name = lib.name(entry);
        let mut at = Point::new(row.top_left.x + 6, row.center().y);
        let mut max = if scrolls { MAX_NAME_CHARS - 1 } else { MAX_NAME_CHARS };
        if let Row::Folder(_) = entry {
            let c = if active { ON_ACCENT } else { ACCENT_2 };
            Rectangle::new(at + Point::new(0, -4), Size::new(5, 2)).into_styled(fill(c)).draw(d)?;
            Rectangle::new(at + Point::new(0, -2), Size::new(11, 7)).into_styled(fill(c)).draw(d)?;
            let tip = Point::new(row.top_left.x + row_w as i32 - 5, at.y);
            Triangle::new(tip, tip + Point::new(-3, -3), tip + Point::new(-3, 3)).into_styled(fill(fg)).draw(d)?;
            at.x += 16;
            max -= 4;
        }
        if name.chars().count() > max {
            let cut = truncate(name, max - 2);
            text(d, cut, at, style, Alignment::Left)?;
            text(d, "..", at + Point::new(cut.chars().count() as i32 * 6, 0), style, Alignment::Left)?;
        } else {
            text(d, name, at, style, Alignment::Left)?;
        }
    }

    if scrolls {
        let track_h = VISIBLE_ROWS as u32 * ROW_H - 2;
        let track = Rectangle::new(Point::new(WIDTH as i32 - 6, LIST_TOP), Size::new(3, track_h));
        RoundedRectangle::with_equal_corners(track, Size::new(1, 1))
            .into_styled(fill(SURFACE))
            .draw(d)?;
        let thumb_h = (track_h * VISIBLE_ROWS as u32 / count as u32).max(6);
        let max_first = count - VISIBLE_ROWS;
        let thumb_y = LIST_TOP + ((track_h - thumb_h) * first as u32 / max_first as u32) as i32;
        RoundedRectangle::with_equal_corners(
            Rectangle::new(Point::new(WIDTH as i32 - 6, thumb_y), Size::new(3, thumb_h)),
            Size::new(1, 1),
        )
        .into_styled(fill(TEXT_DIM))
        .draw(d)?;
    }

    if let Some(sent) = toast {
        // Clear the rows behind the toast so no text peeks out around it.
        Rectangle::new(Point::new(0, 84), Size::new(WIDTH, 32))
            .into_styled(fill(BG))
            .draw(d)?;
        let r = Rectangle::new(Point::new(6, 87), Size::new(116, 26));
        RoundedRectangle::with_equal_corners(r, Size::new(5, 5))
            .into_styled(fill(ACCENT_2))
            .draw(d)?;
        // check mark
        let c = Point::new(r.top_left.x + 12, r.center().y);
        Circle::with_center(c, 15).into_styled(fill(ON_ACCENT)).draw(d)?;
        Line::new(c + Point::new(-4, 0), c + Point::new(-1, 3))
            .into_styled(stroke(ACCENT_2, 2))
            .draw(d)?;
        Line::new(c + Point::new(-1, 3), c + Point::new(4, -3))
            .into_styled(stroke(ACCENT_2, 2))
            .draw(d)?;
        text(
            d,
            "Sent",
            Point::new(r.top_left.x + 24, r.top_left.y + 7),
            MonoTextStyle::new(&FONT_5X8, ON_ACCENT),
            Alignment::Left,
        )?;
        text(
            d,
            truncate(sent, 14),
            Point::new(r.top_left.x + 24, r.top_left.y + 16),
            MonoTextStyle::new(&FONT_6X10, ON_ACCENT),
            Alignment::Left,
        )?;
    }

    let on_folder = matches!(lib.rows(folder).nth(selected), Some(Row::Folder(_)));
    footer(d, &[("A", if on_folder { "open" } else { "send" }), ("B", "back")])
}
