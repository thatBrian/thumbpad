//! egui keys → the step syntax (`cmd+shift+4`), for recording.
use egui::{Key, Modifiers};

pub fn key_name(key: Key) -> Option<&'static str> {
    use Key::*;
    Some(match key {
        A => "a", B => "b", C => "c", D => "d", E => "e", F => "f", G => "g", H => "h",
        I => "i", J => "j", K => "k", L => "l", M => "m", N => "n", O => "o", P => "p",
        Q => "q", R => "r", S => "s", T => "t", U => "u", V => "v", W => "w", X => "x",
        Y => "y", Z => "z",
        Num0 => "0", Num1 => "1", Num2 => "2", Num3 => "3", Num4 => "4",
        Num5 => "5", Num6 => "6", Num7 => "7", Num8 => "8", Num9 => "9",
        Enter => "enter", Escape => "esc", Tab => "tab", Space => "space",
        Backspace => "backspace", Delete => "delete", Insert => "insert",
        Home => "home", End => "end", PageUp => "pageup", PageDown => "pagedown",
        ArrowUp => "up", ArrowDown => "down", ArrowLeft => "left", ArrowRight => "right",
        Minus => "-", Equals => "=", OpenBracket => "[", CloseBracket => "]",
        Backslash => "\\", Semicolon => ";", Quote => "'", Backtick => "`",
        Comma => ",", Period => ".", Slash => "/",
        F1 => "f1", F2 => "f2", F3 => "f3", F4 => "f4", F5 => "f5", F6 => "f6",
        F7 => "f7", F8 => "f8", F9 => "f9", F10 => "f10", F11 => "f11", F12 => "f12",
        F13 => "f13", F14 => "f14", F15 => "f15", F16 => "f16", F17 => "f17", F18 => "f18",
        F19 => "f19", F20 => "f20",
        _ => return None,
    })
}

/// "cmd+shift+4" for a key press with its modifiers.
pub fn chord(key: Key, m: Modifiers) -> Option<String> {
    let k = key_name(key)?;
    let mut s = String::new();
    // On macOS `ctrl` is Control and `mac_cmd` is Command; elsewhere egui
    // reports Ctrl as `ctrl` and has no separate Windows-key flag.
    if m.ctrl {
        s.push_str("ctrl+");
    }
    if m.alt {
        s.push_str("alt+");
    }
    if m.shift {
        s.push_str("shift+");
    }
    if m.mac_cmd {
        s.push_str("cmd+");
    }
    s.push_str(k);
    Some(s)
}
