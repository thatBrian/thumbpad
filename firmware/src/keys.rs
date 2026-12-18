//! USB keyboard: the boot-keyboard report descriptor, US-layout ASCII to HID
//! usage mapping, and the built-in macro list.

#[rustfmt::skip]
pub const KEYBOARD_DESCRIPTOR: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xA1, 0x01,       // Generic Desktop, Keyboard, Collection
    0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7,       //   Modifier keys E0..E7
    0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02,
    0x95, 0x01, 0x75, 0x08, 0x81, 0x01,       //   Reserved byte
    0x95, 0x05, 0x75, 0x01, 0x05, 0x08, 0x19, 0x01, 0x29, 0x05, 0x91, 0x02, // LEDs
    0x95, 0x01, 0x75, 0x03, 0x91, 0x01,       //   LED padding
    0x95, 0x06, 0x75, 0x08, 0x15, 0x00, 0x25, 0x65,
    0x05, 0x07, 0x19, 0x00, 0x29, 0x65, 0x81, 0x00, // 6 key slots
    0xC0,
];

pub const CTRL: u8 = 0x01;
pub const SHIFT: u8 = 0x02;
pub const ALT: u8 = 0x04;
pub const GUI: u8 = 0x08; // Cmd on macOS

pub mod key {
    pub const ENTER: u8 = 0x28;
    pub const ESC: u8 = 0x29;
    pub const TAB: u8 = 0x2B;
    pub const SPACE: u8 = 0x2C;
    pub const UP: u8 = 0x52;
    pub const fn letter(c: u8) -> u8 {
        c - b'a' + 0x04
    }
    pub const fn digit(c: u8) -> u8 {
        if c == b'0' { 0x27 } else { c - b'1' + 0x1E }
    }
}

/// (modifiers, usage) for one printable ASCII character on a US layout.
pub fn ascii(c: u8) -> Option<(u8, u8)> {
    Some(match c {
        b'a'..=b'z' => (0, key::letter(c)),
        b'A'..=b'Z' => (SHIFT, key::letter(c.to_ascii_lowercase())),
        b'1'..=b'9' | b'0' => (0, key::digit(c)),
        b' ' => (0, key::SPACE),
        b'\n' => (0, key::ENTER),
        b'\t' => (0, key::TAB),
        b'!' => (SHIFT, key::digit(b'1')),
        b'@' => (SHIFT, key::digit(b'2')),
        b'#' => (SHIFT, key::digit(b'3')),
        b'$' => (SHIFT, key::digit(b'4')),
        b'%' => (SHIFT, key::digit(b'5')),
        b'^' => (SHIFT, key::digit(b'6')),
        b'&' => (SHIFT, key::digit(b'7')),
        b'*' => (SHIFT, key::digit(b'8')),
        b'(' => (SHIFT, key::digit(b'9')),
        b')' => (SHIFT, key::digit(b'0')),
        b'-' => (0, 0x2D),
        b'_' => (SHIFT, 0x2D),
        b'=' => (0, 0x2E),
        b'+' => (SHIFT, 0x2E),
        b'[' => (0, 0x2F),
        b'{' => (SHIFT, 0x2F),
        b']' => (0, 0x30),
        b'}' => (SHIFT, 0x30),
        b'\\' => (0, 0x31),
        b'|' => (SHIFT, 0x31),
        b';' => (0, 0x33),
        b':' => (SHIFT, 0x33),
        b'\'' => (0, 0x34),
        b'"' => (SHIFT, 0x34),
        b'`' => (0, 0x35),
        b'~' => (SHIFT, 0x35),
        b',' => (0, 0x36),
        b'<' => (SHIFT, 0x36),
        b'.' => (0, 0x37),
        b'>' => (SHIFT, 0x37),
        b'/' => (0, 0x38),
        b'?' => (SHIFT, 0x38),
        _ => return None,
    })
}

#[derive(Clone, Copy)]
pub enum Step {
    /// Press a chord (modifiers + one key), then release it.
    Keys(u8, u8),
    /// Type text on a US layout.
    Text(&'static str),
    /// Pause, e.g. for an app to open.
    Wait(u32),
}

pub struct Macro {
    pub name: &'static str,
    pub steps: &'static [Step],
}

use key::*;
use Step::*;

/// Built-in starter macros (macOS shortcuts). Milestone 3 replaces this
/// with a list you edit over USB.
pub const MACROS: &[Macro] = &[
    Macro { name: "Screenshot area", steps: &[Keys(GUI | SHIFT, digit(b'4'))] },
    Macro { name: "Spotlight", steps: &[Keys(GUI, SPACE)] },
    Macro {
        name: "Open Terminal",
        steps: &[Keys(GUI, SPACE), Wait(400), Text("Terminal"), Wait(300), Keys(0, ENTER)],
    },
    Macro { name: "Mission Control", steps: &[Keys(CTRL, UP)] },
    Macro { name: "Copy", steps: &[Keys(GUI, letter(b'c'))] },
    Macro { name: "Paste", steps: &[Keys(GUI, letter(b'v'))] },
    Macro { name: "Paste plain text", steps: &[Keys(GUI | ALT | SHIFT, letter(b'v'))] },
    Macro { name: "Lock screen", steps: &[Keys(CTRL | GUI, letter(b'q'))] },
    Macro { name: "Type hello", steps: &[Text("Hello from Thumbpad!")] },
    Macro { name: "Escape", steps: &[Keys(0, ESC)] },
];

pub const fn names() -> [&'static str; MACROS.len()] {
    let mut out = [""; MACROS.len()];
    let mut i = 0;
    while i < MACROS.len() {
        out[i] = MACROS[i].name;
        i += 1;
    }
    out
}
