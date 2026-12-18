//! Shared demo data and scenarios for the simulator binaries.
use thumbpad_ui::{Buttons, Mode, Screen};

pub const DEMO_MACROS: &[&str] = &[
    "Screenshot area",
    "Email signature",
    "Open terminal",
    "Lock screen",
    "Zoom mute toggle",
    "git status",
    "Paste plain text",
    "Server login",
    "Very long macro name that truncates",
];

/// Named screens rendered by the `shots` binary, in review order.
pub fn scenarios() -> Vec<(&'static str, Screen<'static>)> {
    vec![
        ("01-mode-gamepad", Screen::ModePicker { selected: Mode::Gamepad }),
        ("02-mode-macros", Screen::ModePicker { selected: Mode::Macros }),
        ("03-gamepad-idle", Screen::Gamepad { buttons: Buttons::default(), usb_connected: true }),
        (
            "04-gamepad-pressed",
            Screen::Gamepad {
                buttons: Buttons { up: true, a: true, rb: true, ..Default::default() },
                usb_connected: true,
            },
        ),
        ("05-gamepad-no-usb", Screen::Gamepad { buttons: Buttons::default(), usb_connected: false }),
        ("06-macros-top", Screen::MacroList { names: DEMO_MACROS, selected: 1, toast: None }),
        ("07-macros-scrolled", Screen::MacroList { names: DEMO_MACROS, selected: 8, toast: None }),
        (
            "08-macros-sent",
            Screen::MacroList { names: DEMO_MACROS, selected: 2, toast: Some("Open terminal") },
        ),
        ("09-macros-empty", Screen::MacroList { names: &[], selected: 0, toast: None }),
    ]
}
