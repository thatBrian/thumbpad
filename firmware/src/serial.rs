//! The USB serial port: protocol v4 (`thumbpad-proto`) for the CLI and
//! Thumbpad Studio. Two halves run side by side: `rx` decodes requests and
//! queues replies; `tx` sends the replies and, while subscribed, a screen
//! frame after every redraw.
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU8, Ordering};

use embassy_futures::join::join;
use embassy_futures::select::{select, Either};
use embassy_rp::watchdog::Watchdog;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::mutex::Mutex;
use embassy_sync::signal::Signal;
use embassy_time::{with_timeout, Duration, Instant, Timer};
use embassy_usb::class::cdc_acm::{CdcAcmClass, Receiver, Sender};
use embassy_usb::driver::{Driver, EndpointError};
use thumbpad_format::{parse, MAX_SET};
use thumbpad_proto::{header, kind, preview, rle, Activity, Decoder, Info, PROTO_VERSION, RLE_MAX, SCREEN_BYTES};

use crate::store::{self, DevFlash};
use crate::{Fb, Macros};

type Cs = CriticalSectionRawMutex;

/// Set by `SCREEN`; the renderer signals `FRAME_DIRTY` after each blit.
pub static SCREEN_SUB: AtomicBool = AtomicBool::new(false);
pub static FRAME_DIRTY: Signal<Cs, ()> = Signal::new();
/// Remote buttons from `BUTTONS`, and when they were last refreshed (ms).
pub static REMOTE_BTNS: AtomicU16 = AtomicU16::new(0);
pub static REMOTE_AT: AtomicU32 = AtomicU32::new(0);

/// Studio's preview mode and when it was last refreshed (ms).
static PREVIEW: AtomicU8 = AtomicU8::new(preview::OFF);
static PREVIEW_AT: AtomicU32 = AtomicU32::new(0);

/// A write that takes longer than this means nobody is reading the port.
const WRITE_TIMEOUT: Duration = Duration::from_millis(500);

enum Out {
    Info,
    Macros,
    PushResult { ok: bool, count: u8, msg: &'static str },
    Error(&'static str),
    Event(Activity),
}

static OUT: Channel<Cs, Out, 16> = Channel::new();

pub struct Ctx {
    pub fb: &'static Mutex<Cs, Fb>,
    pub flash: DevFlash,
    pub watchdog: Watchdog,
    pub macros: Macros,
    pub stored: Option<&'static [u8]>,
}

/// Remote buttons as a mask, or 0 once they have gone stale.
pub fn remote_buttons(now_ms: u64) -> u16 {
    let at = REMOTE_AT.load(Ordering::Relaxed);
    if (now_ms as u32).wrapping_sub(at) as u64 <= thumbpad_proto::REMOTE_HOLD_MS {
        REMOTE_BTNS.load(Ordering::Relaxed)
    } else {
        0
    }
}

/// The preview mode, or `OFF` once the host stopped refreshing it.
pub fn preview_mode(now_ms: u64) -> u8 {
    let at = PREVIEW_AT.load(Ordering::Relaxed);
    if (now_ms as u32).wrapping_sub(at) as u64 <= thumbpad_proto::PREVIEW_HOLD_MS {
        PREVIEW.load(Ordering::Relaxed)
    } else {
        preview::OFF
    }
}

/// Queue an activity report. False if it was dropped because the host is
/// not keeping up.
pub fn report(a: Activity) -> bool {
    OUT.try_send(Out::Event(a)).is_ok()
}

pub async fn run<'d, D: Driver<'d>>(
    cdc: CdcAcmClass<'d, D>,
    rx_buf: &'static mut [u8; MAX_SET],
    rle_buf: &'static mut [u8; RLE_MAX],
    mut ctx: Ctx,
) {
    let (tx, rx) = cdc.split();
    let fb = ctx.fb;
    let macros = ctx.macros;
    let stored = ctx.stored;
    join(rx_loop(rx, rx_buf, &mut ctx), tx_loop(tx, rle_buf, fb, macros, stored)).await;
}

async fn rx_loop<'d, D: Driver<'d>>(mut rx: Receiver<'d, D>, buf: &'static mut [u8; MAX_SET], ctx: &mut Ctx) {
    let mut dec = Decoder::new(buf);
    let mut pkt = [0u8; 64];
    loop {
        rx.wait_connection().await;
        dec.reset();
        loop {
            let n = match rx.read_packet(&mut pkt).await {
                Ok(n) => n,
                Err(_) => break,
            };
            let mut reset_after = false;
            let mut bootloader = false;
            dec.feed(&pkt[..n], |k, p| match k {
                kind::GET_INFO => {
                    let _ = OUT.try_send(Out::Info);
                }
                kind::PULL_MACROS => {
                    let _ = OUT.try_send(Out::Macros);
                }
                kind::SCREEN => {
                    let on = p.first().copied().unwrap_or(0) != 0;
                    SCREEN_SUB.store(on, Ordering::Relaxed);
                    if on {
                        FRAME_DIRTY.signal(());
                    }
                }
                kind::BUTTONS if p.len() >= 2 => {
                    REMOTE_BTNS.store(u16::from_le_bytes([p[0], p[1]]), Ordering::Relaxed);
                    REMOTE_AT.store(Instant::now().as_millis() as u32, Ordering::Relaxed);
                }
                kind::PREVIEW => {
                    PREVIEW.store(p.first().copied().unwrap_or(preview::OFF), Ordering::Relaxed);
                    PREVIEW_AT.store(Instant::now().as_millis() as u32, Ordering::Relaxed);
                }
                kind::BOOTLOADER => bootloader = true,
                kind::PUSH_MACROS => {
                    let out = match parse(p) {
                        Err(e) => Out::PushResult { ok: false, count: 0, msg: e.as_str() },
                        Ok(set) => {
                            // From here on flash may not match the RAM copy:
                            // restart whatever the outcome.
                            reset_after = true;
                            match store::save(&mut ctx.flash, p) {
                                Ok(()) => Out::PushResult { ok: true, count: set.len() as u8, msg: "saved" },
                                Err(_) => Out::PushResult { ok: false, count: 0, msg: "flash write failed" },
                            }
                        }
                    };
                    let _ = OUT.try_send(out);
                }
                _ => {
                    let _ = OUT.try_send(Out::Error("unknown request"));
                }
            });
            if reset_after {
                // Give tx a moment to send the result; never wait for the host.
                Timer::after_millis(300).await;
                ctx.watchdog.trigger_reset();
            }
            if bootloader {
                Timer::after_millis(50).await;
                embassy_rp::rom_data::reset_to_usb_boot(0, 0);
            }
        }
        SCREEN_SUB.store(false, Ordering::Relaxed);
        PREVIEW.store(preview::OFF, Ordering::Relaxed);
    }
}

/// Packs a frame into 64-byte USB packets, ending with a zero-length
/// packet when the last one was full so the host sees the end at once.
struct Packer {
    buf: [u8; 64],
    n: usize,
    last_full: bool,
}

impl Packer {
    async fn push<'d, D: Driver<'d>>(&mut self, tx: &mut Sender<'d, D>, mut data: &[u8]) -> Result<(), EndpointError> {
        while !data.is_empty() {
            let take = (64 - self.n).min(data.len());
            self.buf[self.n..self.n + take].copy_from_slice(&data[..take]);
            self.n += take;
            data = &data[take..];
            if self.n == 64 {
                write(tx, &self.buf).await?;
                self.n = 0;
                self.last_full = true;
            }
        }
        Ok(())
    }

    async fn finish<'d, D: Driver<'d>>(&mut self, tx: &mut Sender<'d, D>) -> Result<(), EndpointError> {
        if self.n > 0 {
            write(tx, &self.buf[..self.n]).await
        } else if self.last_full {
            write(tx, &[]).await
        } else {
            Ok(())
        }
    }
}

async fn write<'d, D: Driver<'d>>(tx: &mut Sender<'d, D>, data: &[u8]) -> Result<(), EndpointError> {
    match with_timeout(WRITE_TIMEOUT, tx.write_packet(data)).await {
        Ok(r) => r,
        Err(_) => Err(EndpointError::Disabled),
    }
}

async fn send<'d, D: Driver<'d>>(tx: &mut Sender<'d, D>, k: u8, parts: &[&[u8]]) -> Result<(), EndpointError> {
    let len: usize = parts.iter().map(|p| p.len()).sum();
    let (h, mut crc) = header(k, len as u32);
    for p in parts {
        crc.update(p);
    }
    let mut pk = Packer { buf: [0; 64], n: 0, last_full: false };
    pk.push(tx, &h).await?;
    for p in parts {
        pk.push(tx, p).await?;
    }
    pk.push(tx, &crc.finish().to_le_bytes()).await?;
    pk.finish(tx).await
}

async fn tx_loop<'d, D: Driver<'d>>(
    mut tx: Sender<'d, D>,
    rle_buf: &'static mut [u8; RLE_MAX],
    fb: &'static Mutex<Cs, Fb>,
    macros: Macros,
    stored: Option<&'static [u8]>,
) {
    loop {
        tx.wait_connection().await;
        loop {
            let res = match select(OUT.receive(), FRAME_DIRTY.wait()).await {
                Either::First(out) => match out {
                    Out::Info => {
                        let source = match macros {
                            Macros::Builtin => thumbpad_proto::SOURCE_BUILTIN,
                            Macros::Stored(_) => thumbpad_proto::SOURCE_FLASH,
                        };
                        let info = Info {
                            proto: PROTO_VERSION,
                            source,
                            macros: macros.len() as u8,
                            version: thumbpad_ui::VERSION,
                        };
                        let mut p = [0u8; 40];
                        let n = info.encode(&mut p);
                        send(&mut tx, kind::INFO, &[&p[..n]]).await
                    }
                    Out::Macros => match stored {
                        Some(raw) => send(&mut tx, kind::MACROS, &[&[thumbpad_proto::SOURCE_FLASH], raw]).await,
                        None => send(&mut tx, kind::MACROS, &[&[thumbpad_proto::SOURCE_BUILTIN]]).await,
                    },
                    Out::PushResult { ok, count, msg } => {
                        send(&mut tx, kind::PUSH_RESULT, &[&[ok as u8, count], msg.as_bytes()]).await
                    }
                    Out::Event(a) => send(&mut tx, kind::EVENT, &[&a.encode()]).await,
                    Out::Error(msg) => send(&mut tx, kind::ERROR, &[msg.as_bytes()]).await,
                },
                Either::Second(()) => {
                    if !SCREEN_SUB.load(Ordering::Relaxed) {
                        continue;
                    }
                    let n = {
                        let fb = fb.lock().await;
                        let px: &[u8; SCREEN_BYTES] = fb.data().try_into().unwrap();
                        rle::encode(px, rle_buf)
                    };
                    send(&mut tx, kind::FRAME, &[&rle_buf[..n]]).await
                }
            };
            if res.is_err() {
                // Host stopped reading: stop streaming until asked again.
                SCREEN_SUB.store(false, Ordering::Relaxed);
                break;
            }
        }
    }
}
