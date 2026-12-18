//! Where the macro set lives: the last 64 KB of the 16 MB flash, read in
//! place through the XIP window. Empty or damaged means "use the built-ins".
use embassy_rp::flash::{Blocking, Flash, ERASE_SIZE};
use embassy_rp::peripherals::FLASH;
use thumbpad_format::{announced_len, parse, Set, HEADER_LEN, MAX_SET};

pub const FLASH_SIZE: usize = 16 * 1024 * 1024;
/// Offset from the start of flash. The firmware image is well under 1 MB
/// at the start; the old MicroPython file area this overlaps is backed up.
pub const STORE_OFFSET: u32 = (FLASH_SIZE - 64 * 1024) as u32;
const XIP_BASE: usize = 0x1000_0000;

pub type DevFlash = Flash<'static, FLASH, Blocking, FLASH_SIZE>;

fn mapped(len: usize) -> &'static [u8] {
    // SAFETY: the XIP window maps all 16 MB of flash read-only for the life
    // of the program; nothing writes this region except `save`, which is
    // always followed by a reset before the slice is read again.
    unsafe { core::slice::from_raw_parts((XIP_BASE + STORE_OFFSET as usize) as *const u8, len) }
}

pub fn load() -> Option<Set<'static>> {
    let len = announced_len(mapped(HEADER_LEN))?;
    parse(mapped(len)).ok()
}

/// Erase just enough sectors and write the set. The caller has already
/// validated `data` with `parse` and resets the chip afterwards.
pub fn save(flash: &mut DevFlash, data: &[u8]) -> Result<(), embassy_rp::flash::Error> {
    debug_assert!(data.len() <= MAX_SET);
    let span = data.len().div_ceil(ERASE_SIZE) * ERASE_SIZE;
    flash.blocking_erase(STORE_OFFSET, STORE_OFFSET + span as u32)?;
    flash.blocking_write(STORE_OFFSET, data)
}
