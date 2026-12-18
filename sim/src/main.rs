//! Renders every UI scenario to PNG (no window needed):
//!   shots/<name>.png      4x scale, one per screen
//!   shots/<name>@1x.png   true size
//!   shots/contact-sheet.png  all screens side by side at 3x
use embedded_graphics::{pixelcolor::Rgb565, prelude::*, primitives::Rectangle};
use embedded_graphics_simulator::{OutputSettingsBuilder, SimulatorDisplay};
use thumbpad_ui::{draw, HEIGHT, WIDTH};

fn main() {
    let out = std::path::Path::new("shots");
    std::fs::create_dir_all(out).unwrap();
    let scenarios = thumbpad_sim::scenarios();

    let x4 = OutputSettingsBuilder::new().scale(4).build();
    let x1 = OutputSettingsBuilder::new().scale(1).build();
    for (name, screen) in &scenarios {
        let mut disp = SimulatorDisplay::<Rgb565>::new(Size::new(WIDTH, HEIGHT));
        draw(screen, &mut disp).unwrap();
        disp.to_rgb_output_image(&x4).save_png(out.join(format!("{name}.png"))).unwrap();
        disp.to_rgb_output_image(&x1).save_png(out.join(format!("{name}@1x.png"))).unwrap();
    }

    let mut edge = SimulatorDisplay::<Rgb565>::new(Size::new(WIDTH, HEIGHT));
    thumbpad_ui::draw_edge_test(&mut edge).unwrap();
    edge.to_rgb_output_image(&x4).save_png(out.join("10-edge-test.png")).unwrap();

    for (name, pct) in [("11-bootloader-hold", 60u8), ("12-bootloader-ready", 100)] {
        let mut b = SimulatorDisplay::<Rgb565>::new(Size::new(WIDTH, HEIGHT));
        thumbpad_ui::draw_bootloader(&mut b, pct).unwrap();
        b.to_rgb_output_image(&x4).save_png(out.join(format!("{name}.png"))).unwrap();
    }

    // Contact sheet: 3 columns, 8px gutters, light grey background.
    let cols = 3u32;
    let gap = 8u32;
    let rows = (scenarios.len() as u32).div_ceil(cols);
    let mut sheet = SimulatorDisplay::<Rgb565>::new(Size::new(
        cols * WIDTH + (cols + 1) * gap,
        rows * HEIGHT + (rows + 1) * gap,
    ));
    sheet.clear(Rgb565::new(24, 48, 24)).unwrap();
    for (i, (_, screen)) in scenarios.iter().enumerate() {
        let (c, r) = (i as u32 % cols, i as u32 / cols);
        let area = Rectangle::new(
            Point::new((gap + c * (WIDTH + gap)) as i32, (gap + r * (HEIGHT + gap)) as i32),
            Size::new(WIDTH, HEIGHT),
        );
        draw(screen, &mut sheet.cropped(&area)).unwrap();
    }
    let x3 = OutputSettingsBuilder::new().scale(3).build();
    sheet.to_rgb_output_image(&x3).save_png(out.join("contact-sheet.png")).unwrap();
    println!("wrote {} screens to {}", scenarios.len(), out.display());
}
