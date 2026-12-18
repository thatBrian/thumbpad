//! Thumbpad firmware: the Thumby Color as a USB gamepad and macro pad.
//!
//! One USB device with two HID interfaces (gamepad + keyboard) that are
//! always present; the on-screen mode only decides which one talks, so
//! switching modes never re-enumerates.
#![no_std]
#![no_main]

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use embassy_executor::Spawner;
use embassy_futures::join::join3;
use embassy_rp::gpio::{Input, Level, Output, Pull};
use embassy_rp::peripherals::{DMA_CH0, USB};
use embassy_rp::spi::{self, Spi};
use embassy_rp::{bind_interrupts, dma, usb, Peri};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{with_timeout, Duration, Instant, Timer};
use embassy_usb::class::hid::{
    Config as HidConfig, HidBootProtocol, HidSubclass, HidWriter, State,
};
use embassy_usb::{Builder, Config, Handler};
use embedded_graphics::framebuffer::{buffer_size, Framebuffer};
use embedded_graphics::pixelcolor::raw::{BigEndian, RawU16};
use embedded_graphics::pixelcolor::Rgb565;
use panic_halt as _;
use static_cell::StaticCell;
use thumbpad_ui::app::{App, Effect};
use thumbpad_ui::{Buttons, Screen};

mod keys;
mod lcd;
mod report;

bind_interrupts!(struct Irqs {
    USBCTRL_IRQ => usb::InterruptHandler<USB>;
    DMA_IRQ_0 => dma::InterruptHandler<DMA_CH0>;
});

#[unsafe(link_section = ".bi_entries")]
#[used]
pub static PICOTOOL_ENTRIES: [embassy_rp::binary_info::EntryAddr; 3] = [
    embassy_rp::binary_info::rp_program_name!(c"Thumbpad"),
    embassy_rp::binary_info::rp_program_description!(c"Thumby Color as a USB gamepad / macro pad"),
    embassy_rp::binary_info::rp_cargo_version!(),
];

type Fb = Framebuffer<Rgb565, RawU16, BigEndian, 128, 128, { buffer_size::<Rgb565>(128, 128) }>;
static FRAMEBUFFER: StaticCell<Fb> = StaticCell::new();
static SCREEN: Signal<CriticalSectionRawMutex, Screen<'static>> = Signal::new();
static CONFIGURED: AtomicBool = AtomicBool::new(false);
/// Hold B at power-on: show the panel alignment test until A is pressed.
static EDGE_TEST: AtomicBool = AtomicBool::new(false);
/// Bootloader combo progress, 0 = not held, 1..=100 = showing the countdown.
static COMBO_PCT: AtomicU8 = AtomicU8::new(0);
const COMBO_MS: u64 = 2000;
const COMBO_SHOW_MS: u64 = 300;
static NAMES: [&str; keys::MACROS.len()] = keys::names();

/// The nine buttons. Pin numbers are facts read from TinyCircuits' engine
/// (`engine_io_rp3.h`); every button is active-low with the internal pull-up.
struct Pad<'d> {
    up: Input<'d>,
    down: Input<'d>,
    left: Input<'d>,
    right: Input<'d>,
    a: Input<'d>,
    b: Input<'d>,
    lb: Input<'d>,
    rb: Input<'d>,
    menu: Input<'d>,
}

fn button(pin: Peri<'static, impl embassy_rp::gpio::Pin>) -> Input<'static> {
    let mut i = Input::new(pin, Pull::Up);
    i.set_schmitt(true);
    i
}

impl Pad<'_> {
    fn read(&self) -> Buttons {
        Buttons {
            up: self.up.is_low(),
            down: self.down.is_low(),
            left: self.left.is_low(),
            right: self.right.is_low(),
            a: self.a.is_low(),
            b: self.b.is_low(),
            lb: self.lb.is_low(),
            rb: self.rb.is_low(),
            menu: self.menu.is_low(),
        }
    }
}

struct UsbEvents;
impl Handler for UsbEvents {
    fn configured(&mut self, configured: bool) {
        CONFIGURED.store(configured, Ordering::Relaxed);
    }
    fn reset(&mut self) {
        CONFIGURED.store(false, Ordering::Relaxed);
    }
}

/// Write a report only while the host is listening, and never wait more
/// than a few polls: an unplugged or suspended host must not freeze the UI.
async fn send<'d, D: embassy_usb::driver::Driver<'d>, const N: usize>(
    w: &mut HidWriter<'d, D, N>,
    data: &[u8],
) -> bool {
    CONFIGURED.load(Ordering::Relaxed)
        && matches!(with_timeout(Duration::from_millis(20), w.write(data)).await, Ok(Ok(())))
}

async fn tap<'d, D: embassy_usb::driver::Driver<'d>>(kb: &mut HidWriter<'d, D, 8>, mods: u8, key: u8) {
    send(kb, &[mods, 0, key, 0, 0, 0, 0, 0]).await;
    send(kb, &[0; 8]).await;
}

async fn run_macro<'d, D: embassy_usb::driver::Driver<'d>>(kb: &mut HidWriter<'d, D, 8>, m: &keys::Macro) {
    for step in m.steps {
        match *step {
            keys::Step::Keys(mods, key) => tap(kb, mods, key).await,
            keys::Step::Text(text) => {
                for &c in text.as_bytes() {
                    if let Some((mods, key)) = keys::ascii(c) {
                        tap(kb, mods, key).await;
                    }
                }
            }
            keys::Step::Wait(ms) => Timer::after_millis(ms as u64).await,
        }
    }
}

fn hid_config<'a>(descriptor: &'a [u8], max_packet_size: u16) -> HidConfig<'a> {
    HidConfig {
        report_descriptor: descriptor,
        request_handler: None,
        poll_ms: 1,
        max_packet_size,
        hid_subclass: HidSubclass::No,
        hid_boot_protocol: HidBootProtocol::None,
    }
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_rp::init(Default::default());

    let pad = Pad {
        up: button(p.PIN_1),
        left: button(p.PIN_0),
        down: button(p.PIN_3),
        right: button(p.PIN_2),
        a: button(p.PIN_21),
        b: button(p.PIN_25),
        lb: button(p.PIN_6),
        rb: button(p.PIN_22),
        menu: button(p.PIN_26),
    };

    // Screen: SPI0 mode 3. Backlight stays off until the first frame lands.
    let mut spi_config = spi::Config::default();
    spi_config.frequency = 75_000_000;
    spi_config.polarity = spi::Polarity::IdleHigh;
    spi_config.phase = spi::Phase::CaptureOnSecondTransition;
    let mut lcd = lcd::Lcd {
        spi: Spi::new_txonly(p.SPI0, p.PIN_18, p.PIN_19, p.DMA_CH0, Irqs, spi_config),
        dc: Output::new(p.PIN_16, Level::High),
        cs: Output::new(p.PIN_17, Level::High),
        rst: Output::new(p.PIN_4, Level::High),
    };
    let mut backlight = Output::new(p.PIN_7, Level::Low);
    let fb = FRAMEBUFFER.init(Fb::new());

    // USB
    let driver = usb::Driver::new(p.USB, Irqs);
    // pid.codes test VID/PID: fine for a private device, never for a product.
    let mut config = Config::new(0x1209, 0x0001);
    config.manufacturer = Some("thatBrian");
    config.product = Some("Thumbpad");
    config.serial_number = Some("thumbpad-1");
    config.max_power = 100;
    config.max_packet_size_0 = 64;

    let mut config_desc = [0; 256];
    let mut bos_desc = [0; 256];
    let mut msos_desc = [0; 256];
    let mut control_buf = [0; 64];
    let mut pad_state = State::new();
    let mut kb_state = State::new();
    let mut events = UsbEvents;

    let mut builder = Builder::new(
        driver,
        config,
        &mut config_desc,
        &mut bos_desc,
        &mut msos_desc,
        &mut control_buf,
    );
    builder.handler(&mut events);
    let mut pad_hid =
        HidWriter::<_, 8>::new(&mut builder, &mut pad_state, hid_config(report::GAMEPAD_DESCRIPTOR, 8));
    let mut kb_hid =
        HidWriter::<_, 8>::new(&mut builder, &mut kb_state, hid_config(keys::KEYBOARD_DESCRIPTOR, 8));
    let mut usb = builder.build();

    let input = async {
        let mut app = App::new();
        let mut last_report: Option<[u8; report::LEN]> = None;
        let mut last_screen: Option<Screen<'static>> = None;
        let mut combo_since: Option<u64> = None;

        if pad.read().b {
            EDGE_TEST.store(true, Ordering::Relaxed);
            SCREEN.signal(app.screen(&NAMES, false));
            while !pad.read().a {
                Timer::after_millis(5).await;
            }
            while pad.read().a {
                Timer::after_millis(5).await;
            }
            EDGE_TEST.store(false, Ordering::Relaxed);
        }

        loop {
            let b = pad.read();
            let now = Instant::now().as_millis();

            // LB + RB + Menu held for 2 s: reboot into the USB bootloader so
            // `picotool load` can flash a new build without the power switch.
            if b.lb && b.rb && b.menu {
                let held = now - *combo_since.get_or_insert(now);
                if held >= COMBO_SHOW_MS {
                    let pct = (held * 100 / COMBO_MS).clamp(1, 100) as u8;
                    if pct != COMBO_PCT.load(Ordering::Relaxed) {
                        COMBO_PCT.store(pct, Ordering::Relaxed);
                        SCREEN.signal(app.screen(&NAMES, false));
                    }
                }
                if held >= COMBO_MS {
                    // Let the "Bootloader" frame reach the glass first.
                    Timer::after_millis(60).await;
                    embassy_rp::rom_data::reset_to_usb_boot(0, 0);
                }
                Timer::after_millis(1).await;
                continue;
            } else if combo_since.take().is_some() && COMBO_PCT.swap(0, Ordering::Relaxed) != 0 {
                last_screen = None; // redraw the normal screen
            }
            let effect = app.update(b, now, keys::MACROS.len());

            let shown = if app.gamepad_live() { b } else { Buttons::default() };
            let rep = report::encode(&shown);
            if last_report != Some(rep) && send(&mut pad_hid, &rep).await {
                last_report = Some(rep);
            }

            let screen = app.screen(&NAMES, CONFIGURED.load(Ordering::Relaxed));
            if last_screen != Some(screen) {
                SCREEN.signal(screen);
                last_screen = Some(screen);
            }

            if let Effect::RunMacro(i) = effect {
                run_macro(&mut kb_hid, &keys::MACROS[i]).await;
            }
            Timer::after_millis(1).await;
        }
    };

    let render = async {
        lcd.init().await;
        let mut lit = false;
        loop {
            let screen = SCREEN.wait().await;
            let combo = COMBO_PCT.load(Ordering::Relaxed);
            let _ = if combo > 0 {
                thumbpad_ui::draw_bootloader(fb, combo)
            } else if EDGE_TEST.load(Ordering::Relaxed) {
                thumbpad_ui::draw_edge_test(fb)
            } else {
                thumbpad_ui::draw(&screen, fb)
            };
            lcd.blit(fb.data()).await;
            if !lit {
                backlight.set_high();
                lit = true;
            }
        }
    };

    join3(usb.run(), input, render).await;
}
