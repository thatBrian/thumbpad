//! Interactive simulator: arrow keys = D-pad, Z = A, X = B, Q/W = bumpers,
//! Enter = Menu, Tab = cycle screens. Run with `cargo run -p thumbpad-sim --bin window --features window`.
use embedded_graphics::{pixelcolor::Rgb565, prelude::*};
use embedded_graphics_simulator::{
    sdl2::Keycode, OutputSettingsBuilder, SimulatorDisplay, SimulatorEvent, Window,
};
use thumbpad_ui::{draw, Buttons, Mode, Screen, HEIGHT, WIDTH};

fn main() {
    let mut disp = SimulatorDisplay::<Rgb565>::new(Size::new(WIDTH, HEIGHT));
    let mut win = Window::new("Thumbpad", &OutputSettingsBuilder::new().scale(4).build());
    let macros = thumbpad_sim::DEMO_MACROS;
    let mut page = 0usize; // 0 picker, 1 gamepad, 2 macros
    let mut mode = Mode::Gamepad;
    let mut buttons = Buttons::default();
    let mut sel = 0usize;
    let mut toast: Option<(&str, u32)> = None;

    loop {
        let screen = match page {
            0 => Screen::ModePicker { selected: mode },
            1 => Screen::Gamepad { buttons, usb_connected: true },
            _ => Screen::MacroList { names: macros, selected: sel, toast: toast.map(|t| t.0) },
        };
        draw(&screen, &mut disp).unwrap();
        win.update(&disp);
        if let Some((_, ttl)) = toast.as_mut() {
            *ttl = ttl.saturating_sub(1);
            if *ttl == 0 { toast = None; }
        }

        for ev in win.events() {
            let (key, down) = match ev {
                SimulatorEvent::Quit => return,
                SimulatorEvent::KeyDown { keycode, repeat: false, .. } => (keycode, true),
                SimulatorEvent::KeyUp { keycode, .. } => (keycode, false),
                _ => continue,
            };
            match key {
                Keycode::Up => buttons.up = down,
                Keycode::Down => buttons.down = down,
                Keycode::Left => buttons.left = down,
                Keycode::Right => buttons.right = down,
                Keycode::Z => buttons.a = down,
                Keycode::X => buttons.b = down,
                Keycode::Q => buttons.lb = down,
                Keycode::W => buttons.rb = down,
                Keycode::Return => buttons.menu = down,
                Keycode::Tab if down => page = (page + 1) % 3,
                _ => {}
            }
            if !down { continue; }
            match (page, key) {
                (0, Keycode::Up | Keycode::Down) => {
                    mode = if mode == Mode::Gamepad { Mode::Macros } else { Mode::Gamepad }
                }
                (0, Keycode::Z) => page = if mode == Mode::Gamepad { 1 } else { 2 },
                (1, Keycode::Return) => page = 0,
                (2, Keycode::Up) => sel = sel.saturating_sub(1),
                (2, Keycode::Down) => sel = (sel + 1).min(macros.len() - 1),
                (2, Keycode::Z) => toast = Some((macros[sel], 40)),
                (2, Keycode::X) => page = 0,
                _ => {}
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
}
