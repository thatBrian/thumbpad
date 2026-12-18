//! The device's behaviour as a pure state machine: buttons and time in,
//! a screen and effects out. The firmware and the simulator both drive it,
//! so what you click through on the Mac is what runs on the Thumby.

use crate::{Buttons, Library, Mode, Row, Screen};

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
    /// The open folder and the highlighted row in it; `root_sel` is where the
    /// top level was left.
    folder: Option<usize>,
    macro_sel: usize,
    root_sel: usize,
    prev: Buttons,
    menu_down_at: Option<u64>,
    /// Gamepad mode only starts reporting once every button is released, so
    /// the A press that picked the mode never reaches the computer.
    armed: bool,
    /// Held on the Gamepad screen by Studio: the page to go back to.
    pinned: Option<Page>,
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
            folder: None,
            macro_sel: 0,
            root_sel: 0,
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
            pinned: None,
            toast: None,
        }
    }

    /// True on the macro list, where A types a macro. Outside Studio's test
    /// mode the firmware ignores remote A presses here: only a physical
    /// press may inject keystrokes.
    pub fn on_macro_page(&self) -> bool {
        self.page == Page::Macros
    }

    /// 0 mode picker, 1 gamepad, 2 macros (as `thumbpad-proto` reports it).
    pub fn page(&self) -> u8 {
        self.page as u8
    }

    pub fn folder(&self) -> Option<usize> {
        self.folder
    }

    /// The highlighted macro, while the macro list is showing.
    pub fn selected_macro(&self, lib: Library) -> Option<usize> {
        match lib.rows(self.folder).nth(self.macro_sel) {
            Some(Row::Macro(i)) if self.page == Page::Macros => Some(i),
            _ => None,
        }
    }

    /// Hold the app on the Gamepad screen, or let it go back to where it was.
    /// Either way nothing reports until every button is released.
    pub fn pin_gamepad(&mut self, on: bool) {
        match (on, self.pinned) {
            (true, None) => {
                self.pinned = Some(self.page);
                self.page = Page::Gamepad;
            }
            (false, Some(page)) => {
                self.pinned = None;
                self.page = page;
            }
            _ => return,
        }
        self.armed = false;
        self.menu_down_at = None;
        self.toast = None;
    }

    /// True while the gamepad interface should report the live buttons.
    pub fn gamepad_live(&self) -> bool {
        self.page == Page::Gamepad && self.armed
    }

    pub fn update(&mut self, b: Buttons, now_ms: u64, lib: Library) -> Effect {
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
                if b.menu && self.pinned.is_none() {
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
                let macro_count = lib.rows(self.folder).count();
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
                    self.toast = None;
                    if self.folder.take().is_some() {
                        self.macro_sel = self.root_sel;
                    } else {
                        self.page = Page::Picker;
                    }
                    return Effect::None;
                }
                if pressed(b.a, p.a) {
                    match lib.rows(self.folder).nth(self.macro_sel) {
                        Some(Row::Folder(f)) => {
                            self.root_sel = self.macro_sel;
                            self.folder = Some(f);
                            self.macro_sel = 0;
                        }
                        Some(Row::Macro(i)) => {
                            self.toast = Some((i, now_ms));
                            return Effect::RunMacro(i);
                        }
                        None => {}
                    }
                }
                Effect::None
            }
        }
    }

    pub fn screen<'a>(&self, lib: Library<'a>, usb_connected: bool) -> Screen<'a> {
        match self.page {
            Page::Picker => Screen::ModePicker { selected: self.mode },
            Page::Gamepad => Screen::Gamepad {
                buttons: self.prev,
                usb_connected,
            },
            Page::Macros => Screen::MacroList {
                lib,
                folder: self.folder,
                selected: self.macro_sel,
                toast: self.toast.and_then(|(i, _)| lib.names.get(i).copied()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIB: Library = Library { names: &["x", "y", "z"], folder_of: &[], folders: &[] };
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
        app.update(A, 0, LIB);
        assert!(!app.gamepad_live(), "A still held from the picker");
        app.update(NONE, 10, LIB);
        assert!(app.gamepad_live());
    }

    #[test]
    fn menu_hold_exits_gamepad_short_press_does_not() {
        let mut app = App::new();
        app.update(A, 0, LIB);
        app.update(NONE, 10, LIB);
        app.update(MENU, 20, LIB);
        app.update(NONE, 500, LIB);
        assert!(app.gamepad_live(), "short press stays");
        app.update(MENU, 600, LIB);
        app.update(MENU, 600 + MENU_HOLD_MS, LIB);
        assert!(!app.gamepad_live());
        assert!(matches!(app.screen(LIB, true), Screen::ModePicker { .. }));
    }

    #[test]
    fn macros_select_send_and_toast_expires() {
        let mut app = App::new();
        app.update(DOWN, 0, LIB); // picker -> Macros
        app.update(NONE, 10, LIB);
        app.update(A, 20, LIB); // enter Macros
        app.update(NONE, 30, LIB);
        app.update(DOWN, 40, LIB);
        app.update(NONE, 50, LIB);
        assert_eq!(app.update(A, 60, LIB), Effect::RunMacro(1));
        assert!(matches!(app.screen(LIB, true), Screen::MacroList { toast: Some("y"), .. }));
        app.update(NONE, 60 + TOAST_MS, LIB);
        assert!(matches!(app.screen(LIB, true), Screen::MacroList { toast: None, .. }));
    }

    #[test]
    fn pinning_shows_gamepad_and_returns() {
        let mut app = App::new();
        app.update(DOWN, 0, LIB);
        app.update(NONE, 1, LIB);
        app.update(A, 2, LIB); // Macros
        app.update(NONE, 3, LIB);
        app.update(DOWN, 4, LIB);
        app.update(NONE, 5, LIB);
        app.pin_gamepad(true);
        app.update(NONE, 6, LIB);
        assert!(app.gamepad_live());
        app.update(MENU, 10, LIB);
        app.pin_gamepad(true);
        app.update(MENU, 10 + 2 * MENU_HOLD_MS, LIB);
        assert!(app.gamepad_live(), "holding Menu does not leave while pinned");
        app.update(A, 5000, LIB);
        app.pin_gamepad(false);
        assert_eq!(app.update(A, 5001, LIB), Effect::None, "A still held from before runs nothing");
        assert!(app.on_macro_page());
        assert_eq!(app.selected_macro(LIB), Some(1));
    }

    #[test]
    fn folders_open_and_close() {
        const B: Buttons = Buttons { b: true, ..NONE };
        let lib = Library { names: &["loose", "one", "two"], folder_of: &[0xFF, 1, 1], folders: &["Mac", "Dev"] };
        let mut app = App::new();
        let mut t = 0;
        let mut tap = |app: &mut App, b| {
            t += 10;
            let e = app.update(b, t, lib);
            app.update(NONE, t + 5, lib);
            e
        };
        tap(&mut app, DOWN);
        tap(&mut app, A); // Macros: Mac, Dev, loose
        tap(&mut app, DOWN);
        assert_eq!(tap(&mut app, A), Effect::None, "opens Dev");
        assert_eq!(app.folder(), Some(1));
        tap(&mut app, DOWN);
        assert_eq!(app.selected_macro(lib), Some(2));
        assert_eq!(tap(&mut app, A), Effect::RunMacro(2));
        tap(&mut app, B);
        assert_eq!((app.folder(), app.on_macro_page()), (None, true));
        tap(&mut app, DOWN); // from Dev, where it was left, to "loose"
        assert_eq!(tap(&mut app, A), Effect::RunMacro(0));
        tap(&mut app, B);
        assert!(!app.on_macro_page());
    }

    #[test]
    fn held_a_fires_once() {
        let mut app = App::new();
        app.update(DOWN, 0, LIB);
        app.update(NONE, 1, LIB);
        app.update(A, 2, LIB);
        app.update(NONE, 3, LIB);
        assert_eq!(app.update(A, 4, LIB), Effect::RunMacro(0));
        assert_eq!(app.update(A, 5, LIB), Effect::None);
    }
}
