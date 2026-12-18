//! The device's behaviour as a pure state machine: buttons and time in,
//! a screen and effects out. The firmware and the simulator both drive it,
//! so what you click through on the Mac is what runs on the Thumby.

use crate::{Buttons, Mode, Screen};

/// Hold Menu this long in gamepad mode to get back to the picker.
pub const MENU_HOLD_MS: u64 = 1000;
/// How long the "Sent" toast stays up.
pub const TOAST_MS: u64 = 1200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Picker,
    Gamepad,
    Macros,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    /// Type the macro at this index.
    RunMacro(usize),
}

pub struct App {
    page: Page,
    mode: Mode,
    macro_sel: usize,
    prev: Buttons,
    menu_down_at: Option<u64>,
    /// Gamepad mode only starts reporting once every button is released, so
    /// the A press that picked the mode never reaches the computer.
    armed: bool,
    toast: Option<(usize, u64)>,
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    pub const fn new() -> Self {
        App {
            page: Page::Picker,
            mode: Mode::Gamepad,
            macro_sel: 0,
            prev: Buttons {
                up: false,
                down: false,
                left: false,
                right: false,
                a: false,
                b: false,
                lb: false,
                rb: false,
                menu: false,
            },
            menu_down_at: None,
            armed: false,
            toast: None,
        }
    }

    /// True on the macro list, where A types a macro. The firmware ignores
    /// remote A presses here: only a physical press may inject keystrokes.
    pub fn on_macro_page(&self) -> bool {
        self.page == Page::Macros
    }

    /// True while the gamepad interface should report the live buttons.
    pub fn gamepad_live(&self) -> bool {
        self.page == Page::Gamepad && self.armed
    }

    pub fn update(&mut self, b: Buttons, now_ms: u64, macro_count: usize) -> Effect {
        let p = self.prev;
        let pressed = |now: bool, before: bool| now && !before;
        self.prev = b;
        if let Some((_, at)) = self.toast {
            if now_ms.saturating_sub(at) >= TOAST_MS {
                self.toast = None;
            }
        }

        match self.page {
            Page::Picker => {
                if pressed(b.up, p.up) || pressed(b.down, p.down) {
                    self.mode = match self.mode {
                        Mode::Gamepad => Mode::Macros,
                        Mode::Macros => Mode::Gamepad,
                    };
                }
                if pressed(b.a, p.a) {
                    self.page = match self.mode {
                        Mode::Gamepad => Page::Gamepad,
                        Mode::Macros => Page::Macros,
                    };
                    self.armed = false;
                    self.menu_down_at = None;
                }
                Effect::None
            }
            Page::Gamepad => {
                if !self.armed && b == Buttons::default() {
                    self.armed = true;
                }
                if b.menu {
                    let since = *self.menu_down_at.get_or_insert(now_ms);
                    if now_ms.saturating_sub(since) >= MENU_HOLD_MS {
                        self.page = Page::Picker;
                        self.menu_down_at = None;
                        self.armed = false;
                    }
                } else {
                    self.menu_down_at = None;
                }
                Effect::None
            }
            Page::Macros => {
                if macro_count > 0 {
                    if pressed(b.up, p.up) {
                        self.macro_sel = self.macro_sel.saturating_sub(1);
                    }
                    if pressed(b.down, p.down) {
                        self.macro_sel = (self.macro_sel + 1).min(macro_count - 1);
                    }
                    // Bumpers page by a screenful.
                    if pressed(b.lb, p.lb) {
                        self.macro_sel = self.macro_sel.saturating_sub(6);
                    }
                    if pressed(b.rb, p.rb) {
                        self.macro_sel = (self.macro_sel + 6).min(macro_count - 1);
                    }
                }
                if pressed(b.b, p.b) {
                    self.page = Page::Picker;
                    return Effect::None;
                }
                if macro_count > 0 && pressed(b.a, p.a) {
                    self.toast = Some((self.macro_sel, now_ms));
                    return Effect::RunMacro(self.macro_sel);
                }
                Effect::None
            }
        }
    }

    pub fn screen<'a>(&self, names: &'a [&'a str], usb_connected: bool) -> Screen<'a> {
        match self.page {
            Page::Picker => Screen::ModePicker { selected: self.mode },
            Page::Gamepad => Screen::Gamepad {
                buttons: self.prev,
                usb_connected,
            },
            Page::Macros => Screen::MacroList {
                names,
                selected: self.macro_sel,
                toast: self.toast.and_then(|(i, _)| names.get(i).copied()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Buttons = Buttons { a: true, ..NONE };
    const DOWN: Buttons = Buttons { down: true, ..NONE };
    const MENU: Buttons = Buttons { menu: true, ..NONE };
    const NONE: Buttons = Buttons {
        up: false,
        down: false,
        left: false,
        right: false,
        a: false,
        b: false,
        lb: false,
        rb: false,
        menu: false,
    };

    #[test]
    fn picking_gamepad_does_not_leak_the_a_press() {
        let mut app = App::new();
        app.update(A, 0, 3);
        assert!(!app.gamepad_live(), "A still held from the picker");
        app.update(NONE, 10, 3);
        assert!(app.gamepad_live());
    }

    #[test]
    fn menu_hold_exits_gamepad_short_press_does_not() {
        let mut app = App::new();
        app.update(A, 0, 3);
        app.update(NONE, 10, 3);
        app.update(MENU, 20, 3);
        app.update(NONE, 500, 3);
        assert!(app.gamepad_live(), "short press stays");
        app.update(MENU, 600, 3);
        app.update(MENU, 600 + MENU_HOLD_MS, 3);
        assert!(!app.gamepad_live());
        assert!(matches!(app.screen(&[], true), Screen::ModePicker { .. }));
    }

    #[test]
    fn macros_select_send_and_toast_expires() {
        let mut app = App::new();
        app.update(DOWN, 0, 3); // picker -> Macros
        app.update(NONE, 10, 3);
        app.update(A, 20, 3); // enter Macros
        app.update(NONE, 30, 3);
        app.update(DOWN, 40, 3);
        app.update(NONE, 50, 3);
        assert_eq!(app.update(A, 60, 3), Effect::RunMacro(1));
        let names = ["x", "y", "z"];
        assert!(matches!(app.screen(&names, true), Screen::MacroList { toast: Some("y"), .. }));
        app.update(NONE, 60 + TOAST_MS, 3);
        assert!(matches!(app.screen(&names, true), Screen::MacroList { toast: None, .. }));
    }

    #[test]
    fn held_a_fires_once() {
        let mut app = App::new();
        app.update(DOWN, 0, 3);
        app.update(NONE, 1, 3);
        app.update(A, 2, 3);
        app.update(NONE, 3, 3);
        assert_eq!(app.update(A, 4, 3), Effect::RunMacro(0));
        assert_eq!(app.update(A, 5, 3), Effect::None);
    }
}
