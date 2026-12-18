//! Thumbpad wire protocol over the USB serial port.
//!
//! Every message, both directions, is one frame:
//! ```text
//! A5 5A | kind u8 | len u32 LE | payload (len bytes) | crc32 LE
//! ```
//! The CRC-32 (IEEE) covers kind, len and payload. USB already protects
//! the bytes; the sync word and CRC let a reader recover when it opens the
//! port in the middle of a frame.
#![no_std]

pub const PROTO_VERSION: u8 = 4;
pub const SYNC: [u8; 2] = [0xA5, 0x5A];
pub const HEADER_LEN: usize = 7;
pub const CRC_LEN: usize = 4;

/// Message kinds. Host → device below 0x80, device → host from 0x80.
pub mod kind {
    /// → `INFO`.
    pub const GET_INFO: u8 = 0x01;
    /// → `MACROS`.
    pub const PULL_MACROS: u8 = 0x02;
    /// payload: a macro set (`thumbpad-format`) → `PUSH_RESULT`, then restart.
    pub const PUSH_MACROS: u8 = 0x03;
    /// payload: [on u8]. While on, the device sends `FRAME` after each redraw
    /// (and once right away).
    pub const SCREEN: u8 = 0x04;
    /// payload: buttons u16 LE (see `buttons`). Held for `REMOTE_HOLD_MS`
    /// after each message, so a host that dies never leaves a key stuck.
    pub const BUTTONS: u8 = 0x05;
    /// Reboot into the USB bootloader (no reply).
    pub const BOOTLOADER: u8 = 0x06;
    /// payload: [mode u8] (see `preview`). Starts `EVENT`s; lapses after
    /// `PREVIEW_HOLD_MS` unless repeated, so the Thumbpad goes back to normal
    /// by itself when the host goes away.
    pub const PREVIEW: u8 = 0x07;

    /// payload: `Info::encode`.
    pub const INFO: u8 = 0x81;
    /// payload: [source u8] + the stored set (empty when source is built-in).
    pub const MACROS: u8 = 0x82;
    /// payload: [ok u8, count u8] + message (UTF-8).
    pub const PUSH_RESULT: u8 = 0x83;
    /// payload: the 128x128 RGB565 (big-endian) screen, `rle` encoded.
    pub const FRAME: u8 = 0x84;
    /// payload: message (UTF-8).
    pub const ERROR: u8 = 0x85;
    /// payload: `Activity::encode`.
    pub const EVENT: u8 = 0x86;
}

/// Remote buttons stay pressed this long after the last `BUTTONS` message.
pub const REMOTE_HOLD_MS: u64 = 300;

pub const PREVIEW_HOLD_MS: u64 = 1500;

pub mod preview {
    pub const OFF: u8 = 0;
    /// Nothing reaches the computer; the device only reports what it would do.
    pub const TEST: u8 = 1;
    /// Normal output, plus reports.
    pub const LIVE: u8 = 2;
    /// Like `TEST`, with the device held on its Gamepad screen. It goes back
    /// to the screen it was on when this ends.
    pub const GAMEPAD: u8 = 3;
}

/// Something the device did, for Studio's Output list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    /// A button went down in a menu (its bit in `buttons`).
    Press(u16),
    /// Opened a screen: 0 mode picker, 1 gamepad, 2 macros.
    Page(u8),
    Folder(u8),
    /// The highlighted macro changed.
    Select(u8),
    /// A macro ran. `sent`: it was really typed.
    Run { index: u8, sent: bool },
    /// A button went down in Gamepad mode.
    Pad { bit: u16, sent: bool },
    /// The physical buttons held right now; sent whenever that changes.
    Held(u16),
}

impl Activity {
    pub fn encode(self) -> [u8; 4] {
        match self {
            Activity::Press(b) => [0, b as u8, (b >> 8) as u8, 0],
            Activity::Page(p) => [1, p, 0, 0],
            Activity::Folder(f) => [2, f, 0, 0],
            Activity::Select(i) => [3, i, 0, 0],
            Activity::Run { index, sent } => [4, index, 0, sent as u8],
            Activity::Pad { bit, sent } => [5, bit as u8, (bit >> 8) as u8, sent as u8],
            Activity::Held(m) => [6, m as u8, (m >> 8) as u8, 0],
        }
    }
    pub fn decode(p: &[u8]) -> Option<Self> {
        let &[k, a, b, c] = p else { return None };
        let bit = u16::from_le_bytes([a, b]);
        Some(match k {
            0 => Activity::Press(bit),
            1 => Activity::Page(a),
            2 => Activity::Folder(a),
            3 => Activity::Select(a),
            4 => Activity::Run { index: a, sent: c != 0 },
            5 => Activity::Pad { bit, sent: c != 0 },
            6 => Activity::Held(bit),
            _ => return None,
        })
    }
}

pub mod buttons {
    pub const UP: u16 = 1 << 0;
    pub const DOWN: u16 = 1 << 1;
    pub const LEFT: u16 = 1 << 2;
    pub const RIGHT: u16 = 1 << 3;
    pub const A: u16 = 1 << 4;
    pub const B: u16 = 1 << 5;
    pub const LB: u16 = 1 << 6;
    pub const RB: u16 = 1 << 7;
    pub const MENU: u16 = 1 << 8;
}

pub const SOURCE_BUILTIN: u8 = 0;
pub const SOURCE_FLASH: u8 = 1;

pub const SCREEN_W: usize = 128;
pub const SCREEN_H: usize = 128;
pub const SCREEN_BYTES: usize = SCREEN_W * SCREEN_H * 2;
/// Worst case for `rle::encode` (every pixel its own run).
pub const RLE_MAX: usize = SCREEN_W * SCREEN_H * 3;

#[derive(Clone, Copy, Default)]
pub struct Crc32(u32);

impl Crc32 {
    pub const fn new() -> Self {
        Crc32(0xFFFF_FFFF)
    }
    pub fn update(&mut self, data: &[u8]) {
        let mut crc = self.0;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        self.0 = crc;
    }
    pub fn finish(self) -> u32 {
        !self.0
    }
}

/// The 7 header bytes for a frame, and the CRC state already fed with
/// kind and len; feed the payload, then append `finish().to_le_bytes()`.
pub fn header(kind: u8, len: u32) -> ([u8; HEADER_LEN], Crc32) {
    let l = len.to_le_bytes();
    let h = [SYNC[0], SYNC[1], kind, l[0], l[1], l[2], l[3]];
    let mut crc = Crc32::new();
    crc.update(&h[2..]);
    (h, crc)
}

/// Write a whole frame into `out`; returns its length, or None if it
/// does not fit.
pub fn encode(kind: u8, payload: &[u8], out: &mut [u8]) -> Option<usize> {
    let total = HEADER_LEN + payload.len() + CRC_LEN;
    if out.len() < total {
        return None;
    }
    let (h, mut crc) = header(kind, payload.len() as u32);
    crc.update(payload);
    out[..HEADER_LEN].copy_from_slice(&h);
    out[HEADER_LEN..HEADER_LEN + payload.len()].copy_from_slice(payload);
    out[HEADER_LEN + payload.len()..total].copy_from_slice(&crc.finish().to_le_bytes());
    Some(total)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum St {
    Sync0,
    Sync1,
    Head,
    Body,
    Crc,
}

/// Incremental frame reader over any byte buffer (a static array on the
/// device, a `Vec` on the host). Frames larger than the buffer are skipped.
pub struct Decoder<B> {
    buf: B,
    st: St,
    head: [u8; 5],
    hn: usize,
    len: usize,
    n: usize,
    crc: [u8; 4],
    cn: usize,
}

impl<B: AsMut<[u8]> + AsRef<[u8]>> Decoder<B> {
    pub fn new(buf: B) -> Self {
        Decoder { buf, st: St::Sync0, head: [0; 5], hn: 0, len: 0, n: 0, crc: [0; 4], cn: 0 }
    }

    pub fn reset(&mut self) {
        self.st = St::Sync0;
    }

    /// Feed bytes; `on_frame(kind, payload)` runs for each valid frame.
    pub fn feed(&mut self, data: &[u8], mut on_frame: impl FnMut(u8, &[u8])) {
        let cap = self.buf.as_ref().len();
        for &b in data {
            match self.st {
                St::Sync0 => {
                    if b == SYNC[0] {
                        self.st = St::Sync1;
                    }
                }
                St::Sync1 => {
                    self.st = match b {
                        x if x == SYNC[1] => {
                            self.hn = 0;
                            St::Head
                        }
                        x if x == SYNC[0] => St::Sync1,
                        _ => St::Sync0,
                    };
                }
                St::Head => {
                    self.head[self.hn] = b;
                    self.hn += 1;
                    if self.hn == 5 {
                        self.len = u32::from_le_bytes([self.head[1], self.head[2], self.head[3], self.head[4]]) as usize;
                        if self.len > cap {
                            self.st = St::Sync0; // too big for us: resync
                        } else {
                            self.n = 0;
                            self.cn = 0;
                            self.st = if self.len == 0 { St::Crc } else { St::Body };
                        }
                    }
                }
                St::Body => {
                    self.buf.as_mut()[self.n] = b;
                    self.n += 1;
                    if self.n == self.len {
                        self.st = St::Crc;
                    }
                }
                St::Crc => {
                    self.crc[self.cn] = b;
                    self.cn += 1;
                    if self.cn == 4 {
                        let mut c = Crc32::new();
                        c.update(&self.head);
                        let payload = &self.buf.as_ref()[..self.len];
                        c.update(payload);
                        if c.finish() == u32::from_le_bytes(self.crc) {
                            on_frame(self.head[0], payload);
                        }
                        self.st = St::Sync0;
                    }
                }
            }
        }
    }
}

/// What the device reports about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info<'a> {
    pub proto: u8,
    pub source: u8,
    pub macros: u8,
    pub version: &'a str,
}

impl<'a> Info<'a> {
    pub fn encode(&self, out: &mut [u8]) -> usize {
        let v = &self.version.as_bytes()[..self.version.len().min(32)];
        out[0] = self.proto;
        out[1] = self.source;
        out[2] = self.macros;
        out[3] = v.len() as u8;
        out[4..4 + v.len()].copy_from_slice(v);
        4 + v.len()
    }
    pub fn decode(p: &'a [u8]) -> Option<Self> {
        let n = *p.get(3)? as usize;
        let version = core::str::from_utf8(p.get(4..4 + n)?).ok()?;
        Some(Info { proto: p[0], source: p[1], macros: p[2], version })
    }
}

/// Run-length coding for the screen: (count 1..=255, hi, lo) per run of
/// equal RGB565 pixels. The UI is flat colour, so frames shrink ~10-20x.
pub mod rle {
    use super::{RLE_MAX, SCREEN_BYTES};

    pub fn encode(pixels: &[u8; SCREEN_BYTES], out: &mut [u8; RLE_MAX]) -> usize {
        let mut o = 0;
        let mut i = 0;
        while i < SCREEN_BYTES {
            let px = [pixels[i], pixels[i + 1]];
            let mut run = 1;
            while run < 255 && i + run * 2 < SCREEN_BYTES && pixels[i + run * 2..i + run * 2 + 2] == px {
                run += 1;
            }
            out[o] = run as u8;
            out[o + 1] = px[0];
            out[o + 2] = px[1];
            o += 3;
            i += run * 2;
        }
        o
    }

    pub fn decode(data: &[u8], out: &mut [u8; SCREEN_BYTES]) -> bool {
        let mut o = 0;
        for run in data.chunks(3) {
            let [n, hi, lo] = *run else { return false };
            for _ in 0..n {
                if o + 2 > SCREEN_BYTES {
                    return false;
                }
                out[o] = hi;
                out[o + 1] = lo;
                o += 2;
            }
        }
        o == SCREEN_BYTES
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec;
    use std::vec::Vec;

    #[test]
    fn frames_round_trip_and_resync() {
        let mut wire = Vec::new();
        let mut buf = [0u8; 64];
        wire.extend_from_slice(&[0x00, 0xA5, 0x13, 0xA5]); // junk, incl. a false sync start
        let n = encode(kind::GET_INFO, &[], &mut buf).unwrap();
        wire.extend_from_slice(&buf[..n]);
        let n = encode(kind::BUTTONS, &[0x11, 0x00], &mut buf).unwrap();
        wire.extend_from_slice(&buf[..n]);
        let mut corrupt = buf[..n].to_vec();
        corrupt[8] ^= 0xFF;
        wire.extend_from_slice(&corrupt); // bad CRC: dropped

        let mut got = Vec::new();
        let mut d = Decoder::new([0u8; 64]);
        // Feed one byte at a time: frames split across USB packets.
        for b in &wire {
            d.feed(core::slice::from_ref(b), |k, p| got.push((k, p.to_vec())));
        }
        assert_eq!(got, vec![(kind::GET_INFO, vec![]), (kind::BUTTONS, vec![0x11, 0x00])]);
    }

    #[test]
    fn oversized_frames_are_skipped() {
        let mut buf = [0u8; 128];
        let n = encode(kind::PUSH_MACROS, &[7u8; 100], &mut buf).unwrap();
        let mut d = Decoder::new([0u8; 16]);
        let mut count = 0;
        d.feed(&buf[..n], |_, _| count += 1);
        let m = encode(kind::GET_INFO, &[], &mut buf).unwrap();
        d.feed(&buf[..m], |_, _| count += 1);
        assert_eq!(count, 1, "the big frame is skipped, the next one still decodes");
    }

    #[test]
    fn info_round_trip() {
        let info = Info { proto: PROTO_VERSION, source: SOURCE_FLASH, macros: 3, version: "dbfb6cd+" };
        let mut buf = [0u8; 64];
        let n = info.encode(&mut buf);
        assert_eq!(Info::decode(&buf[..n]), Some(info));
    }

    #[test]
    fn activity_round_trip() {
        for a in [
            Activity::Press(buttons::MENU),
            Activity::Page(2),
            Activity::Folder(3),
            Activity::Select(63),
            Activity::Run { index: 1, sent: true },
            Activity::Pad { bit: buttons::MENU, sent: false },
            Activity::Held(buttons::MENU | buttons::A),
        ] {
            assert_eq!(Activity::decode(&a.encode()), Some(a));
        }
    }

    #[test]
    fn rle_round_trip() {
        let mut px = [0u8; SCREEN_BYTES];
        for (i, p) in px.chunks_mut(2).enumerate() {
            let c = if (i / 7) % 3 == 0 { 0x1234u16 } else { (i % 512) as u16 };
            p.copy_from_slice(&c.to_be_bytes());
        }
        let mut enc = [0u8; RLE_MAX];
        let n = rle::encode(&px, &mut enc);
        let mut out = [0u8; SCREEN_BYTES];
        assert!(rle::decode(&enc[..n], &mut out));
        assert_eq!(px, out);

        let flat = [0u8; SCREEN_BYTES];
        assert_eq!(rle::encode(&flat, &mut enc), (16384usize).div_ceil(255) * 3);
    }
}
