//! Thumbpad firmware: the Thumby Color as a USB gamepad and macro pad.
//!
//! One USB device with two HID interfaces (gamepad + keyboard) that are
//! always present; the on-screen mode only decides which one talks, so
//! switching modes never re-enumerates.
#![no_std]
#![no_main]

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use embassy_executor::Spawner;
use embassy_futures::join::join4;
use embassy_rp::gpio::{Input, Level, Output, Pull};
use embassy_rp::peripherals::{DMA_CH0, USB};
use embassy_rp::spi::{self, Spi};
use embassy_rp::{bind_interrupts, dma, usb, Peri};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::mutex::Mutex;
use embassy_sync::signal::Signal;
use embassy_time::{with_timeout, Duration, Instant, Timer};
use embassy_usb::class::cdc_acm::{CdcAcmClass, State as CdcState};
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
use thumbpad_format::{pad as bits, Binding, Dpad, Pads, MAX_FOLDERS, MAX_MACROS, NO_FOLDER};
use thumbpad_proto::{preview, Activity};
use thumbpad_ui::{Buttons, Library, Screen};

mod keys;
mod lcd;
mod report;
mod serial;
mod store;
mod usbdrv;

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

pub type Fb = Framebuffer<Rgb565, RawU16, BigEndian, 128, 128, { buffer_size::<Rgb565>(128, 128) }>;
static FRAMEBUFFER: StaticCell<Mutex<CriticalSectionRawMutex, Fb>> = StaticCell::new();
static SCREEN: Signal<CriticalSectionRawMutex, Screen<'static>> = Signal::new();
static CONFIGURED: AtomicBool = AtomicBool::new(false);
/// Hold B at power-on: show the panel alignment test until A is pressed.
static EDGE_TEST: AtomicBool = AtomicBool::new(false);
/// Bootloader combo progress, 0 = not held, 1..=100 = showing the countdown.
static COMBO_PCT: AtomicU8 = AtomicU8::new(0);
const COMBO_MS: u64 = 2000;
const COMBO_SHOW_MS: u64 = 300;
static NAMES: StaticCell<[&'static str; MAX_MACROS]> = StaticCell::new();
static FOLDER_OF: StaticCell<[u8; MAX_MACROS]> = StaticCell::new();
static FOLDERS: StaticCell<[&'static str; MAX_FOLDERS]> = StaticCell::new();
static RX_BUF: StaticCell<[u8; thumbpad_format::MAX_SET]> = StaticCell::new();
static RLE_BUF: StaticCell<[u8; thumbpad_proto::RLE_MAX]> = StaticCell::new();

/// The macros the device runs: the set pushed with `thumbpad push`, or the
/// built-ins when flash holds none.
#[derive(Clone, Copy)]
pub enum Macros {
    Builtin,
    Stored(thumbpad_format::Set<'static>),
}

impl Macros {
    pub fn len(&self) -> usize {
        match self {
            Macros::Builtin => keys::MACROS.len(),
            Macros::Stored(set) => set.len(),
        }
    }
}

/// Nine buttons as a mask (`thumbpad-format`'s bits, same as the protocol's).
fn mask_of(b: &Buttons) -> u16 {
    [
        (b.up, bits::UP),
        (b.down, bits::DOWN),
        (b.left, bits::LEFT),
        (b.right, bits::RIGHT),
        (b.a, bits::A),
        (b.b, bits::B),
        (b.lb, bits::L),
        (b.rb, bits::R),
        (b.menu, bits::MENU),
    ]
    .into_iter()
    .fold(0, |m, (on, bit)| if on { m | bit } else { m })
}

/// Each set bit of a mask.
fn each_bit(mask: u16) -> impl Iterator<Item = u16> {
    (0..16).map(|i| 1u16 << i).filter(move |b| mask & b != 0)
}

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

/// Merge buttons pressed remotely (Studio, `thumbpad press`) into the
/// physical ones.
fn with_remote(b: Buttons, mask: u16) -> Buttons {
    use thumbpad_proto::buttons as m;
    let on = |bit: u16| mask & bit != 0;
    Buttons {
        up: b.up || on(m::UP),
        down: b.down || on(m::DOWN),
        left: b.left || on(m::LEFT),
        right: b.right || on(m::RIGHT),
        a: b.a || on(m::A),
        b: b.b || on(m::B),
        lb: b.lb || on(m::LB),
        rb: b.rb || on(m::RB),
        menu: b.menu || on(m::MENU),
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

async fn run_macro<'d, 's, D: embassy_usb::driver::Driver<'d>>(
    kb: &mut HidWriter<'d, D, 8>,
    steps: impl Iterator<Item = keys::Step<'s>>,
) {
    for step in steps {
        match step {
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

async fn run_index<'d, D: embassy_usb::driver::Driver<'d>>(kb: &mut HidWriter<'d, D, 8>, macros: Macros, i: usize) {
    match macros {
        Macros::Builtin => {
            if let Some(m) = keys::MACROS.get(i) {
                run_macro(kb, m.steps.iter().copied()).await;
            }
        }
        Macros::Stored(set) => {
            if let Some(m) = set.get(i) {
                run_macro(kb, m.steps()).await;
            }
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
    let fb: &'static Mutex<CriticalSectionRawMutex, Fb> = FRAMEBUFFER.init(Mutex::new(Fb::new()));

    // USB
    let driver = usbdrv::Patient(usb::Driver::new(p.USB, Irqs));
    // pid.codes test VID/PID: fine for a private device, never for a product.
    let mut config = Config::new(0x1209, 0x0001);
    config.manufacturer = Some("thatBrian");
    config.product = Some("Thumbpad");
    config.serial_number = Some("thumbpad-1");
    config.max_power = 100;
    config.max_packet_size_0 = 64;
    // Composite with a CDC function: use interface association descriptors.
    config.device_class = 0xEF;
    config.device_sub_class = 0x02;
    config.device_protocol = 0x01;
    config.composite_with_iads = true;

    let mut config_desc = [0; 256];
    let mut bos_desc = [0; 256];
    let mut msos_desc = [0; 256];
    let mut control_buf = [0; 64];
    let mut pad_state = State::new();
    let mut kb_state = State::new();
    let mut cdc_state = CdcState::new();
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
    let cdc = CdcAcmClass::new(&mut builder, &mut cdc_state, 64);
    let mut usb = builder.build();

    let loaded = store::load();
    let macros = match loaded {
        Some((set, _)) => Macros::Stored(set),
        None => Macros::Builtin,
    };
    let names = NAMES.init([""; MAX_MACROS]);
    match macros {
        Macros::Builtin => keys::MACROS.iter().zip(names.iter_mut()).for_each(|(m, n)| *n = m.name),
        Macros::Stored(set) => set.iter().zip(names.iter_mut()).for_each(|(m, n)| *n = m.name),
    }
    let folder_of = FOLDER_OF.init([NO_FOLDER; MAX_MACROS]);
    let folders = FOLDERS.init([""; MAX_FOLDERS]);
    let mut folder_count = 0;
    let mut pads = Pads::DEFAULT;
    if let Macros::Stored(set) = macros {
        pads = set.pads();
        set.iter().zip(folder_of.iter_mut()).for_each(|(m, f)| *f = m.folder.unwrap_or(NO_FOLDER));
        for (f, n) in set.folders().zip(folders.iter_mut()) {
            *n = f.name;
            folder_count += 1;
        }
    }
    let lib: Library<'static> =
        Library { names: &names[..macros.len()], folder_of, folders: &folders[..folder_count] };
    let ctx = serial::Ctx {
        fb,
        flash: store::DevFlash::new_blocking(p.FLASH),
        watchdog: embassy_rp::watchdog::Watchdog::new(p.WATCHDOG),
        macros,
        stored: loaded.map(|(_, raw)| raw),
    };
    let rx_buf = RX_BUF.init([0; thumbpad_format::MAX_SET]);
    let rle_buf = RLE_BUF.init([0; thumbpad_proto::RLE_MAX]);

    let input = async {
        let mut app = App::new();
        let mut last_report: Option<[u8; report::LEN]> = None;
        let mut last_screen: Option<Screen<'static>> = None;
        let mut combo_since: Option<u64> = None;
        let mut last_kb = [0u8; 8];
        let mut pad_before = 0u16; // buttons held in Gamepad mode last time round
        let mut told_held: Option<u16> = None; // last `Held` report
        let mut before = 0u16; // buttons held last time round

        if pad.read().b {
            EDGE_TEST.store(true, Ordering::Relaxed);
            SCREEN.signal(app.screen(lib, false));
            while !pad.read().a {
                Timer::after_millis(5).await;
            }
            while pad.read().a {
                Timer::after_millis(5).await;
            }
            EDGE_TEST.store(false, Ordering::Relaxed);
        }

        loop {
            let now = Instant::now().as_millis();
            let physical = pad.read();
            let mut remote = serial::remote_buttons(now);
            // Read once per round: whatever starts in test mode stays silent
            // even if the mode lapses halfway through.
            let mode = serial::preview_mode(now);
            let test = matches!(mode, preview::TEST | preview::GAMEPAD);
            app.pin_gamepad(mode == preview::GAMEPAD);
            let watched = mode != preview::OFF;
            // Retried until it goes out, so a button never looks stuck.
            let held_now = mask_of(&physical);
            if !watched {
                told_held = None;
            } else if told_held != Some(held_now) && serial::report(Activity::Held(held_now)) {
                told_held = Some(held_now);
            }
            if app.on_macro_page() && !test {
                // Never let the host fire a macro: that would be keystroke
                // injection past the OS's input permissions. In test mode
                // nothing is typed, so it may.
                remote &= !thumbpad_proto::buttons::A;
            }
            let b = with_remote(physical, remote);

            // LB + RB + Menu held for 2 s: reboot into the USB bootloader so
            // `picotool load` can flash a new build without the power switch.
            // Physical buttons only: the host must not reach the bootloader
            // through remote presses.
            if physical.lb && physical.rb && physical.menu {
                let held = now - *combo_since.get_or_insert(now);
                if held >= COMBO_SHOW_MS {
                    let pct = (held * 100 / COMBO_MS).clamp(1, 100) as u8;
                    if pct != COMBO_PCT.load(Ordering::Relaxed) {
                        COMBO_PCT.store(pct, Ordering::Relaxed);
                        SCREEN.signal(app.screen(lib, false));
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
            let was = (app.page(), app.folder(), app.selected_macro(lib));
            let in_gamepad = app.gamepad_live();
            let effect = app.update(b, now, lib);

            let mask = mask_of(&b);
            if watched {
                if !in_gamepad {
                    each_bit(mask & !before).for_each(|bit| {
                        serial::report(Activity::Press(bit));
                    });
                }
                if app.page() != was.0 {
                    serial::report(Activity::Page(app.page()));
                }
                match app.folder() {
                    Some(f) if was.1 != Some(f) => {
                        serial::report(Activity::Folder(f as u8));
                    }
                    _ => {}
                }
                match app.selected_macro(lib) {
                    Some(i) if was.2 != Some(i) => {
                        serial::report(Activity::Select(i as u8));
                    }
                    _ => {}
                }
            }
            before = mask;

            // Gamepad mode. Remote presses move the gamepad, but only
            // physical ones reach the keyboard (same rule as the macro list).
            let live = if app.gamepad_live() { mask } else { 0 };
            let physical_live = live & held_now;
            let fresh = live & !pad_before;
            pad_before = live;
            if watched {
                for bit in each_bit(fresh) {
                    let sent = !test && (physical_live & bit != 0 || !pads.types(bit));
                    serial::report(Activity::Pad { bit, sent });
                }
            }
            let (pad_mask, kb_mask) = if test { (0, 0) } else { (live, physical_live) };
            let shown = if pads.dpad == Dpad::Hat && pad_mask != 0 { b } else { Buttons::default() };
            let rep = report::encode(pads.held(pad_mask).buttons, &shown);
            let held = pads.held(kb_mask);
            let k = held.keys;
            let kb = [held.mods, 0, k[0], k[1], k[2], k[3], k[4], k[5]];
            if kb != last_kb && send(&mut kb_hid, &kb).await {
                last_kb = kb;
            }
            if last_report != Some(rep) && send(&mut pad_hid, &rep).await {
                last_report = Some(rep);
            }

            let screen = app.screen(lib, CONFIGURED.load(Ordering::Relaxed));
            if last_screen != Some(screen) {
                SCREEN.signal(screen);
                last_screen = Some(screen);
            }

            if !test {
                for bit in each_bit(fresh & physical_live) {
                    match pads.get(bit) {
                        Some(Binding::Key { mods, key, hold: false }) => tap(&mut kb_hid, mods, key).await,
                        Some(Binding::Macro(i)) => run_index(&mut kb_hid, macros, i as usize).await,
                        _ => continue,
                    }
                    // Both end with every key up: send held keys again.
                    last_kb = [0; 8];
                }
            }
            if let Effect::RunMacro(i) = effect {
                if watched {
                    serial::report(Activity::Run { index: i as u8, sent: !test });
                }
                if !test {
                    run_index(&mut kb_hid, macros, i).await;
                }
            }
            Timer::after_millis(1).await;
        }
    };

    let render = async {
        lcd.init().await;
        let mut lit = false;
        loop {
            let screen = SCREEN.wait().await;
            {
                let mut fb = fb.lock().await;
                let fb = &mut *fb;
                let combo = COMBO_PCT.load(Ordering::Relaxed);
                let _ = if combo > 0 {
                    thumbpad_ui::draw_bootloader(fb, combo)
                } else if EDGE_TEST.load(Ordering::Relaxed) {
                    thumbpad_ui::draw_edge_test(fb)
                } else {
                    thumbpad_ui::draw(&screen, fb)
                };
                lcd.blit(fb.data()).await;
            }
            if serial::SCREEN_SUB.load(Ordering::Relaxed) {
                serial::FRAME_DIRTY.signal(());
            }
            if !lit {
                backlight.set_high();
                lit = true;
            }
        }
    };

    let serial = serial::run(cdc, rx_buf, rle_buf, ctx);

    join4(usb.run(), input, render, serial).await;
}
