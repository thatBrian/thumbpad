//! Where the macro set lives: the last 64 KB of the 16 MB flash.
//!
//! At boot the set is copied into RAM and only the copy is used, so a
//! push that erases and rewrites the flash can never pull the bytes out
//! from under a name the screen is drawing. Empty or damaged flash means
//! "use the built-ins".
use embassy_rp::flash::{Blocking, Flash, ERASE_SIZE};
use embassy_rp::peripherals::FLASH;
use static_cell::StaticCell;
use thumbpad_format::{announced_len, parse, Set, HEADER_LEN, MAX_SET};

pub const FLASH_SIZE: usize = 16 * 1024 * 1024;
/// Offset from the start of flash. The firmware image is well under 1 MB
/// at the start; the old MicroPython file area this overlaps is backed up.
pub const STORE_OFFSET: u32 = (FLASH_SIZE - 64 * 1024) as u32;
const XIP_BASE: usize = 0x1000_0000;

pub type DevFlash = Flash<'static, FLASH, Blocking, FLASH_SIZE>;

static COPY: StaticCell<[u8; MAX_SET]> = StaticCell::new();

/// Copy the stored set out of flash and validate the copy. Returns the
/// parsed set and its raw bytes (for `PULL_MACROS`). Call once, at boot,
/// before anything can write the flash.
pub fn load() -> Option<(Set<'static>, &'static [u8])> {
    let copy = COPY.init([0; MAX_SET]);
    // SAFETY: the XIP window maps all 16 MB of flash read-only. Nothing
    // writes the store before this boot-time read; we copy and never keep
    // a reference into flash.
    let mapped = |len: usize| unsafe {
        core::slice::from_raw_parts((XIP_BASE + STORE_OFFSET as usize) as *const u8, len)
    };
    let len = announced_len(mapped(HEADER_LEN))?;
    copy[..len].copy_from_slice(mapped(len));
    let raw: &'static [u8] = &copy[..len];
    parse(raw).ok().map(|set| (set, raw))
}

/// Erase just enough sectors and write the set. The caller validated
/// `data` with `parse` and must reset the chip afterwards whatever this
/// returns: once the erase has begun, flash no longer matches the RAM copy.
pub fn save(flash: &mut DevFlash, data: &[u8]) -> Result<(), embassy_rp::flash::Error> {
    if data.len() > MAX_SET {
        return Err(embassy_rp::flash::Error::OutOfBounds);
    }
    let span = data.len().div_ceil(ERASE_SIZE) * ERASE_SIZE;
    flash.blocking_erase(STORE_OFFSET, STORE_OFFSET + span as u32)?;
    flash.blocking_write(STORE_OFFSET, data)
}
