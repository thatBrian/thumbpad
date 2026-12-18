//! What each button does in Gamepad mode.
use crate::Error;

/// Button bits, the same layout as `thumbpad-proto`'s `buttons`.
pub const UP: u16 = 1 << 0;
pub const DOWN: u16 = 1 << 1;
pub const LEFT: u16 = 1 << 2;
pub const RIGHT: u16 = 1 << 3;
pub const A: u16 = 1 << 4;
pub const B: u16 = 1 << 5;
pub const L: u16 = 1 << 6;
pub const R: u16 = 1 << 7;
pub const MENU: u16 = 1 << 8;

/// Encoded size: the D-pad byte, then five 4-byte bindings.
pub const LEN: usize = 1 + 5 * 4;
/// Highest key usage the keyboard report can carry (F24).
pub const MAX_KEY: u8 = 0x73;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dpad {
    /// The gamepad's 8-way hat.
    #[default]
    Hat,
    Arrows,
    Wasd,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    Off,
    /// Gamepad button, 0-based (0 = "Button 1").
    Button(u8),
    /// A key or shortcut: held while the button is, or pressed once.
    Key { mods: u8, key: u8, hold: bool },
    /// Runs the macro at this index once per press.
    Macro(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pads {
    pub dpad: Dpad,
    pub a: Binding,
    pub b: Binding,
    pub l: Binding,
    pub r: Binding,
    pub menu: Binding,
}

impl Default for Pads {
    fn default() -> Self {
        Pads::DEFAULT
    }
}

/// What the held buttons add up to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// Gamepad buttons, bit 0 = Button 1.
    pub buttons: u16,
    /// Boot keyboard state.
    pub mods: u8,
    pub keys: [u8; 6],
}

impl Held {
    fn key(&mut self, mods: u8, key: u8) {
        self.mods |= mods;
        if key == 0 || self.keys.contains(&key) {
            return;
        }
        if let Some(slot) = self.keys.iter_mut().find(|k| **k == 0) {
            *slot = key;
        }
    }
}

impl Pads {
    pub const DEFAULT: Pads = Pads {
        dpad: Dpad::Hat,
        a: Binding::Button(0),
        b: Binding::Button(1),
        l: Binding::Button(4),
        r: Binding::Button(5),
        menu: Binding::Button(9),
    };

    pub fn list(&self) -> [(u16, Binding); 5] {
        [(A, self.a), (B, self.b), (L, self.l), (R, self.r), (MENU, self.menu)]
    }

    /// The binding of one button bit (None for the D-pad).
    pub fn get(&self, bit: u16) -> Option<Binding> {
        self.list().into_iter().find(|(b, _)| *b == bit).map(|(_, b)| b)
    }

    /// True when pressing this bit produces keystrokes, which the firmware
    /// only allows for physical presses.
    pub fn types(&self, bit: u16) -> bool {
        match self.get(bit) {
            Some(b) => matches!(b, Binding::Key { .. } | Binding::Macro(_)),
            None => matches!(self.dpad, Dpad::Arrows | Dpad::Wasd),
        }
    }

    pub fn held(&self, mask: u16) -> Held {
        let mut h = Held::default();
        let dirs = match self.dpad {
            Dpad::Arrows => [0x52, 0x51, 0x50, 0x4F],
            Dpad::Wasd => [0x1A, 0x16, 0x04, 0x07],
            Dpad::Hat | Dpad::Off => [0; 4],
        };
        for (bit, key) in [UP, DOWN, LEFT, RIGHT].into_iter().zip(dirs) {
            if mask & bit != 0 {
                h.key(0, key);
            }
        }
        for (bit, binding) in self.list() {
            if mask & bit == 0 {
                continue;
            }
            match binding {
                Binding::Button(n) => h.buttons |= 1 << n,
                Binding::Key { mods, key, hold: true } => h.key(mods, key),
                _ => {}
            }
        }
        h
    }

    pub fn encode(&self) -> [u8; LEN] {
        let mut out = [0; LEN];
        out[0] = self.dpad as u8;
        for (slot, (_, b)) in out[1..].chunks_mut(4).zip(self.list()) {
            slot.copy_from_slice(&match b {
                Binding::Off => [0, 0, 0, 0],
                Binding::Button(n) => [1, n, 0, 0],
                Binding::Key { mods, key, hold } => [2, mods, key, hold as u8],
                Binding::Macro(i) => [3, i, 0, 0],
            });
        }
        out
    }

    pub fn decode(p: &[u8], macro_count: u8) -> Result<Pads, Error> {
        if p.len() != LEN {
            return Err(Error::BadLength);
        }
        let one = |i: usize| match p[1 + i * 4..5 + i * 4] {
            [0, ..] => Ok(Binding::Off),
            [1, n, ..] if n < 16 => Ok(Binding::Button(n)),
            [2, mods, key, hold] if key <= MAX_KEY && hold <= 1 => Ok(Binding::Key { mods, key, hold: hold == 1 }),
            [3, i, ..] if i < macro_count => Ok(Binding::Macro(i)),
            _ => Err(Error::BadBinding),
        };
        let dpad = match p[0] {
            0 => Dpad::Hat,
            1 => Dpad::Arrows,
            2 => Dpad::Wasd,
            3 => Dpad::Off,
            _ => return Err(Error::BadBinding),
        };
        Ok(Pads { dpad, a: one(0)?, b: one(1)?, l: one(2)?, r: one(3)?, menu: one(4)? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_original_gamepad() {
        let h = Pads::DEFAULT.held(A | B | L | R | MENU | UP);
        assert_eq!(h.buttons, 0b10_0011_0011);
        assert_eq!(h.keys, [0; 6]);
    }

    #[test]
    fn keys_combine_and_taps_are_not_held() {
        let p = Pads {
            dpad: Dpad::Wasd,
            a: Binding::Key { mods: 8, key: 0x1D, hold: true },
            b: Binding::Key { mods: 1, key: 0x06, hold: false },
            ..Pads::DEFAULT
        };
        let h = p.held(UP | RIGHT | A | B);
        assert_eq!((h.mods, h.keys), (8, [0x1A, 0x07, 0x1D, 0, 0, 0]));
        assert!(p.types(A) && p.types(B) && p.types(LEFT) && !p.types(L));
        assert_eq!(Pads::decode(&p.encode(), 0), Ok(p));
    }
}
