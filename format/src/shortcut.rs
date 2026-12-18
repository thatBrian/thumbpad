//! Human-written steps, as used in macros.toml:
//!   "cmd+shift+4"   a chord: modifiers joined by '+', then one key
//!   "enter"         a single key
//!   "wait 400"      pause in milliseconds
//!   "type Hello!"   type the rest of the line on a US layout
use alloc::format;
use alloc::string::{String, ToString};

use crate::OwnedStep;

pub const CTRL: u8 = 0x01;
pub const SHIFT: u8 = 0x02;
pub const ALT: u8 = 0x04;
pub const GUI: u8 = 0x08;

fn modifier(word: &str) -> Option<u8> {
    Some(match word {
        "cmd" | "command" | "gui" | "win" | "super" | "meta" => GUI,
        "ctrl" | "control" => CTRL,
        "alt" | "opt" | "option" => ALT,
        "shift" => SHIFT,
        _ => return None,
    })
}

/// HID keyboard usage for a key name or a single unshifted character.
pub fn key(word: &str) -> Option<u8> {
    let named = match word {
        "enter" | "return" => 0x28,
        "esc" | "escape" => 0x29,
        "backspace" => 0x2A,
        "tab" => 0x2B,
        "space" => 0x2C,
        "delete" | "del" => 0x4C,
        "insert" => 0x49,
        "home" => 0x4A,
        "pageup" => 0x4B,
        "end" => 0x4D,
        "pagedown" => 0x4E,
        "right" => 0x4F,
        "left" => 0x50,
        "down" => 0x51,
        "up" => 0x52,
        "capslock" => 0x39,
        _ => 0,
    };
    if named != 0 {
        return Some(named);
    }
    if let Some(n) = word.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        return match n {
            1..=12 => Some(0x3A + n - 1),
            13..=24 => Some(0x68 + n - 13),
            _ => None,
        };
    }
    let mut chars = word.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    Some(match c {
        'a'..='z' => c as u8 - b'a' + 0x04,
        '1'..='9' => c as u8 - b'1' + 0x1E,
        '0' => 0x27,
        '-' => 0x2D,
        '=' => 0x2E,
        '[' => 0x2F,
        ']' => 0x30,
        '\\' => 0x31,
        ';' => 0x33,
        '\'' => 0x34,
        '`' => 0x35,
        ',' => 0x36,
        '.' => 0x37,
        '/' => 0x38,
        _ => return None,
    })
}

pub fn parse_step(s: &str) -> Result<OwnedStep, String> {
    let s = s.trim_start();
    if let Some(rest) = s.strip_prefix("type ") {
        return Ok(OwnedStep::Text(rest.to_string()));
    }
    if let Some(rest) = s.strip_prefix("wait ") {
        let ms: u16 = rest
            .trim()
            .trim_end_matches("ms")
            .parse()
            .map_err(|_| format!("\"{s}\": wait takes milliseconds up to 65535"))?;
        return Ok(OwnedStep::Wait(ms));
    }
    let lower = s.trim().to_ascii_lowercase();
    // A bare "+" key would split oddly; spell it "shift+=".
    let mut parts: alloc::vec::Vec<&str> = lower.split('+').map(str::trim).collect();
    let last = parts.pop().filter(|k| !k.is_empty()).ok_or_else(|| format!("\"{s}\": missing key"))?;
    let mut mods = 0;
    for p in parts {
        mods |= modifier(p).ok_or_else(|| format!("\"{s}\": unknown modifier \"{p}\""))?;
    }
    let k = key(last).ok_or_else(|| format!("\"{s}\": unknown key \"{last}\""))?;
    Ok(OwnedStep::Keys(mods, k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_keys_waits_and_text() {
        assert_eq!(parse_step("cmd+shift+4"), Ok(OwnedStep::Keys(GUI | SHIFT, 0x21)));
        assert_eq!(parse_step("Cmd + Space"), Ok(OwnedStep::Keys(GUI, 0x2C)));
        assert_eq!(parse_step("enter"), Ok(OwnedStep::Keys(0, 0x28)));
        assert_eq!(parse_step("ctrl+up"), Ok(OwnedStep::Keys(CTRL, 0x52)));
        assert_eq!(parse_step("f12"), Ok(OwnedStep::Keys(0, 0x45)));
        assert_eq!(parse_step("wait 400"), Ok(OwnedStep::Wait(400)));
        assert_eq!(parse_step("wait 250ms"), Ok(OwnedStep::Wait(250)));
        assert_eq!(parse_step("type Hello, World!"), Ok(OwnedStep::Text("Hello, World!".into())));
    }

    #[test]
    fn mistakes_are_named() {
        assert!(parse_step("cmd+shfit+4").unwrap_err().contains("shfit"));
        assert!(parse_step("cmd+").unwrap_err().contains("missing key"));
        assert!(parse_step("wait soon").is_err());
        assert!(parse_step("hyper+x").is_err());
    }
}

/// The name `key` accepts for a usage, preferring words over symbols.
pub fn key_name(usage: u8) -> Option<String> {
    let named = match usage {
        0x28 => "enter",
        0x29 => "esc",
        0x2A => "backspace",
        0x2B => "tab",
        0x2C => "space",
        0x4C => "delete",
        0x49 => "insert",
        0x4A => "home",
        0x4B => "pageup",
        0x4D => "end",
        0x4E => "pagedown",
        0x4F => "right",
        0x50 => "left",
        0x51 => "down",
        0x52 => "up",
        0x39 => "capslock",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.to_string());
    }
    let c = match usage {
        0x04..=0x1D => (b'a' + usage - 0x04) as char,
        0x1E..=0x26 => (b'1' + usage - 0x1E) as char,
        0x27 => '0',
        0x2D => '-',
        0x2E => '=',
        0x2F => '[',
        0x30 => ']',
        0x31 => '\\',
        0x33 => ';',
        0x34 => '\'',
        0x35 => '`',
        0x36 => ',',
        0x37 => '.',
        0x38 => '/',
        0x3A..=0x45 => return Some(format!("f{}", usage - 0x3A + 1)),
        0x68..=0x73 => return Some(format!("f{}", usage - 0x68 + 13)),
        _ => return None,
    };
    Some(c.to_string())
}

/// The inverse of `parse_step`, for writing a pulled set back to TOML.
pub fn format_step(step: &OwnedStep) -> String {
    match step {
        OwnedStep::Text(t) => format!("type {t}"),
        OwnedStep::Wait(ms) => format!("wait {ms}"),
        OwnedStep::Keys(mods, usage) => {
            let mut s = String::new();
            for (bit, name) in [(CTRL, "ctrl"), (ALT, "alt"), (SHIFT, "shift"), (GUI, "cmd")] {
                if mods & bit != 0 {
                    s.push_str(name);
                    s.push('+');
                }
            }
            match key_name(*usage) {
                Some(k) => s.push_str(&k),
                None => s.push_str(&format!("0x{usage:02x}")),
            }
            s
        }
    }
}

#[cfg(test)]
mod round_trip {
    use super::*;

    #[test]
    fn format_then_parse_is_identity() {
        for s in ["cmd+shift+4", "ctrl+up", "enter", "f13", "alt+shift+cmd+v", "wait 400", "type Hi there!"] {
            let step = parse_step(s).unwrap();
            assert_eq!(parse_step(&format_step(&step)).unwrap(), step, "{s}");
        }
    }
}
