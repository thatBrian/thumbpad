//! Shared demo data and scenarios for the simulator binaries.
use thumbpad_ui::{Buttons, Library, Mode, Screen};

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

const FLAT: Library = Library { names: DEMO_MACROS, folder_of: &[], folders: &[] };
const FILED: Library = Library {
    names: DEMO_MACROS,
    folder_of: &[0, 3, 1, 0, 2, 1, 1, 0xFF, 0xFF],
    folders: &["Mac", "Dev", "Zoom", "Snippets"],
};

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
        ("06-macros-top", Screen::MacroList { lib: FLAT, folder: None, selected: 1, toast: None }),
        ("07-macros-scrolled", Screen::MacroList { lib: FLAT, folder: None, selected: 8, toast: None }),
        (
            "08-macros-sent",
            Screen::MacroList { lib: FLAT, folder: None, selected: 2, toast: Some("Open terminal") },
        ),
        ("09-macros-empty", Screen::MacroList { lib: Library { names: &[], folder_of: &[], folders: &[] }, folder: None, selected: 0, toast: None }),
        ("13-folders", Screen::MacroList { lib: FILED, folder: None, selected: 1, toast: None }),
        ("14-in-folder", Screen::MacroList { lib: FILED, folder: Some(1), selected: 0, toast: None }),
    ]
}
