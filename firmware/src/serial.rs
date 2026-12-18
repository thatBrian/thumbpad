//! The USB serial port the `thumbpad` CLI talks to.
//!
//! Requests (host → device):
//!   "TPIN"                       → one info line
//!   "TPUP" len:u32 LE + set      → validate, save to flash, reply, restart
//! Replies are single lines ending in '\n', shorter than one USB packet.
use embassy_rp::watchdog::Watchdog;
use embassy_time::{with_timeout, Duration, Timer};
use embassy_usb::class::cdc_acm::CdcAcmClass;
use embassy_usb::driver::Driver;
use thumbpad_format::{parse, MAX_SET};

use crate::store::{self, DevFlash};
use crate::Macros;

/// A request must arrive without a gap longer than this between packets.
const GAP: Duration = Duration::from_millis(1000);

struct Line {
    buf: [u8; 63],
    len: usize,
}

impl core::fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let n = s.len().min(self.buf.len() - self.len);
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

async fn reply<'d, D: Driver<'d>>(cdc: &mut CdcAcmClass<'d, D>, args: core::fmt::Arguments<'_>) {
    let mut line = Line { buf: [0; 63], len: 0 };
    let _ = core::fmt::write(&mut line, args);
    let n = line.len.min(62);
    line.buf[n] = b'\n';
    let _ = cdc.write_packet(&line.buf[..n + 1]).await;
}

/// Read exactly `out.len()` bytes; `pending` holds bytes from the last packet
/// that were not consumed yet. Fails on a gap or disconnect.
async fn read_exact<'d, D: Driver<'d>>(
    cdc: &mut CdcAcmClass<'d, D>,
    pending: &mut ([u8; 64], usize, usize),
    out: &mut [u8],
) -> bool {
    let mut filled = 0;
    while filled < out.len() {
        if pending.1 == pending.2 {
            match with_timeout(GAP, cdc.read_packet(&mut pending.0)).await {
                Ok(Ok(n)) => *pending = (pending.0, 0, n),
                _ => return false,
            }
        }
        let take = (pending.2 - pending.1).min(out.len() - filled);
        out[filled..filled + take].copy_from_slice(&pending.0[pending.1..pending.1 + take]);
        pending.1 += take;
        filled += take;
    }
    true
}

pub async fn run<'d, D: Driver<'d>>(
    mut cdc: CdcAcmClass<'d, D>,
    buf: &mut [u8; MAX_SET],
    flash: &mut DevFlash,
    watchdog: &mut Watchdog,
    macros: Macros,
) {
    loop {
        cdc.wait_connection().await;
        let mut pending = ([0u8; 64], 0usize, 0usize);
        loop {
            // Wait as long as needed for the start of a request.
            if pending.1 == pending.2 {
                match cdc.read_packet(&mut pending.0).await {
                    Ok(n) => pending = (pending.0, 0, n),
                    Err(_) => break, // disconnected
                }
            }
            let mut op = [0u8; 4];
            if !read_exact(&mut cdc, &mut pending, &mut op).await {
                pending = ([0; 64], 0, 0);
                continue;
            }
            match &op {
                b"TPIN" => {
                    let (count, source) = match macros {
                        Macros::Builtin => (macros.len(), "builtin"),
                        Macros::Stored(_) => (macros.len(), "flash"),
                    };
                    reply(
                        &mut cdc,
                        format_args!("THUMBPAD {} macros={} source={}", thumbpad_ui::VERSION, count, source),
                    )
                    .await;
                }
                b"TPUP" => {
                    let mut len = [0u8; 4];
                    if !read_exact(&mut cdc, &mut pending, &mut len).await {
                        reply(&mut cdc, format_args!("ERR timed out")).await;
                        pending = ([0; 64], 0, 0);
                        continue;
                    }
                    let len = u32::from_le_bytes(len) as usize;
                    if len > buf.len() {
                        reply(&mut cdc, format_args!("ERR too large: {} > {}", len, buf.len())).await;
                        pending = ([0; 64], 0, 0);
                        continue;
                    }
                    if !read_exact(&mut cdc, &mut pending, &mut buf[..len]).await {
                        reply(&mut cdc, format_args!("ERR timed out mid-transfer")).await;
                        pending = ([0; 64], 0, 0);
                        continue;
                    }
                    let count = match parse(&buf[..len]) {
                        Ok(set) => set.len(),
                        Err(e) => {
                            reply(&mut cdc, format_args!("ERR {}", e.as_str())).await;
                            continue;
                        }
                    };
                    if store::save(flash, &buf[..len]).is_err() {
                        reply(&mut cdc, format_args!("ERR flash write failed")).await;
                        continue;
                    }
                    reply(&mut cdc, format_args!("OK {}", count)).await;
                    // Let the reply leave, then restart to load the new set.
                    Timer::after_millis(100).await;
                    watchdog.trigger_reset();
                }
                _ => {
                    reply(&mut cdc, format_args!("ERR unknown request")).await;
                    pending = ([0; 64], 0, 0);
                }
            }
        }
    }
}
