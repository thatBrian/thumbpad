//! The macro set as stored in the Thumbpad's flash and sent over USB.
//!
//! ```text
//! header (12 bytes)
//!   magic    "TPM1"
//!   version  u8 = 2     (1 is still read: no folders, default buttons)
//!   count    u8          number of macros
//!   body_len u16 LE      bytes after the header
//!   crc32    u32 LE      IEEE CRC-32 of the body
//! body:
//!   buttons: dpad u8, then A, B, L, R, Menu as 4 bytes each (see `pad`)
//!   folder_count u8, folders: color u8, name_len u8, name
//!   `count` macros, each
//!   folder u8 (0xFF = none)
//!   name_len u8, name (UTF-8, <= MAX_NAME bytes)
//!   step_count u8, steps:
//!     0x01 mods u8 key u8           press a chord and release it
//!     0x02 len u8 text (ASCII)      type text on a US layout
//!     0x03 ms u16 LE                wait
//! ```
//!
//! The decoder borrows from the input and never allocates, so the firmware
//! reads macros straight out of memory-mapped flash.
#![no_std]

#[cfg(feature = "alloc")]
extern crate alloc;

#[cfg(feature = "alloc")]
pub mod shortcut;

pub mod pad;
pub use pad::{Binding, Dpad, Pads};

pub const MAGIC: [u8; 4] = *b"TPM1";
pub const VERSION: u8 = 2;
pub const HEADER_LEN: usize = 12;
pub const MAX_MACROS: usize = 64;
pub const MAX_NAME: usize = 24;
pub const MAX_STEPS: usize = 64;
pub const MAX_FOLDERS: usize = 16;
/// Folder colours are an index into the host's palette of this size.
pub const FOLDER_COLORS: u8 = 6;
/// The folder byte of a macro that is in no folder.
pub const NO_FOLDER: u8 = 0xFF;
/// Largest whole set (header + body); also the firmware's receive buffer.
pub const MAX_SET: usize = 16 * 1024;

const TAG_KEYS: u8 = 0x01;
const TAG_TEXT: u8 = 0x02;
const TAG_WAIT: u8 = 0x03;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step<'a> {
    /// Modifier bits (HID: 1 ctrl, 2 shift, 4 alt, 8 gui) and one usage.
    Keys(u8, u8),
    Text(&'a str),
    Wait(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    TooShort,
    BadMagic,
    BadVersion,
    BadLength,
    BadCrc,
    TooMany,
    BadName,
    BadStep,
    TooLarge,
    BadFolder,
    BadBinding,
}

impl Error {
    pub fn as_str(self) -> &'static str {
        match self {
            Error::TooShort => "too short",
            Error::BadMagic => "not a Thumbpad macro set",
            Error::BadVersion => "unsupported format version",
            Error::BadLength => "length mismatch",
            Error::BadCrc => "checksum mismatch",
            Error::TooMany => "too many macros or steps",
            Error::BadName => "bad macro name",
            Error::BadStep => "bad step",
            Error::TooLarge => "macro set too large",
            Error::BadFolder => "bad folder",
            Error::BadBinding => "bad button setting",
        }
    }
}

/// IEEE CRC-32 (bitwise; the sets are small).
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// Total length (header + body) a header announces, without validating the
/// body. Lets the firmware size a memory-mapped slice before `parse`.
pub fn announced_len(header: &[u8]) -> Option<usize> {
    if header.len() < HEADER_LEN || header[..4] != MAGIC {
        return None;
    }
    let body = u16::from_le_bytes([header[6], header[7]]) as usize;
    let total = HEADER_LEN + body;
    (total <= MAX_SET).then_some(total)
}

/// A validated macro set. Every accessor after `parse` is infallible.
#[derive(Clone, Copy, Debug)]
pub struct Set<'a> {
    version: u8,
    count: u8,
    folder_count: u8,
    pads: Pads,
    folders: &'a [u8],
    macros: &'a [u8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Folder<'a> {
    pub name: &'a str,
    pub color: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct Macro<'a> {
    pub name: &'a str,
    pub folder: Option<u8>,
    step_count: u8,
    steps: &'a [u8],
}

struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn u8(&mut self) -> Result<u8, Error> {
        let b = *self.buf.get(self.pos).ok_or(Error::BadLength)?;
        self.pos += 1;
        Ok(b)
    }
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let s = self.buf.get(self.pos..self.pos + n).ok_or(Error::BadLength)?;
        self.pos += n;
        Ok(s)
    }
}

fn read_step<'a>(c: &mut Cursor<'a>) -> Result<Step<'a>, Error> {
    Ok(match c.u8()? {
        TAG_KEYS => Step::Keys(c.u8()?, c.u8()?),
        TAG_TEXT => {
            let n = c.u8()? as usize;
            let t = c.bytes(n)?;
            if !t.iter().all(|&b| b == b'\n' || b == b'\t' || (0x20..0x7F).contains(&b)) {
                return Err(Error::BadStep);
            }
            // ASCII checked above, so this cannot fail.
            Step::Text(core::str::from_utf8(t).map_err(|_| Error::BadStep)?)
        }
        TAG_WAIT => {
            let b = c.bytes(2)?;
            Step::Wait(u16::from_le_bytes([b[0], b[1]]))
        }
        _ => return Err(Error::BadStep),
    })
}

fn read_name<'a>(c: &mut Cursor<'a>) -> Result<&'a str, Error> {
    let n = c.u8()? as usize;
    if n == 0 || n > MAX_NAME {
        return Err(Error::BadName);
    }
    core::str::from_utf8(c.bytes(n)?).map_err(|_| Error::BadName)
}

fn read_folder<'a>(c: &mut Cursor<'a>) -> Result<Folder<'a>, Error> {
    let color = c.u8()?;
    if color >= FOLDER_COLORS {
        return Err(Error::BadFolder);
    }
    Ok(Folder { color, name: read_name(c)? })
}

fn read_macro<'a>(c: &mut Cursor<'a>, version: u8) -> Result<Macro<'a>, Error> {
    let folder = if version == 1 { NO_FOLDER } else { c.u8()? };
    let name = read_name(c)?;
    let step_count = c.u8()?;
    if step_count as usize > MAX_STEPS {
        return Err(Error::TooMany);
    }
    let start = c.pos;
    for _ in 0..step_count {
        read_step(c)?;
    }
    let folder = (folder != NO_FOLDER).then_some(folder);
    Ok(Macro { name, folder, step_count, steps: &c.buf[start..c.pos] })
}

/// Validate a whole set: header, checksum and every macro and step.
pub fn parse(data: &[u8]) -> Result<Set<'_>, Error> {
    if data.len() < HEADER_LEN {
        return Err(Error::TooShort);
    }
    if data[..4] != MAGIC {
        return Err(Error::BadMagic);
    }
    let version = data[4];
    if version != 1 && version != VERSION {
        return Err(Error::BadVersion);
    }
    let count = data[5];
    let body_len = u16::from_le_bytes([data[6], data[7]]) as usize;
    let crc = u32::from_le_bytes([data[8], data[9], data[10], data[11]]);
    if HEADER_LEN + body_len > MAX_SET {
        return Err(Error::TooLarge);
    }
    if data.len() < HEADER_LEN + body_len {
        return Err(Error::BadLength);
    }
    let body = &data[HEADER_LEN..HEADER_LEN + body_len];
    if crc32(body) != crc {
        return Err(Error::BadCrc);
    }
    if count as usize > MAX_MACROS {
        return Err(Error::TooMany);
    }
    let mut c = Cursor { buf: body, pos: 0 };
    let mut pads = Pads::DEFAULT;
    let mut folder_count = 0;
    let mut folders_at = 0;
    if version >= 2 {
        pads = Pads::decode(c.bytes(pad::LEN)?, count)?;
        folder_count = c.u8()?;
        if folder_count as usize > MAX_FOLDERS {
            return Err(Error::BadFolder);
        }
        folders_at = c.pos;
        for _ in 0..folder_count {
            read_folder(&mut c)?;
        }
    }
    let macros_at = c.pos;
    for _ in 0..count {
        if read_macro(&mut c, version)?.folder.is_some_and(|f| f >= folder_count) {
            return Err(Error::BadFolder);
        }
    }
    if c.pos != body.len() {
        return Err(Error::BadLength);
    }
    Ok(Set { version, count, folder_count, pads, folders: &body[folders_at..macros_at], macros: &body[macros_at..] })
}

impl<'a> Set<'a> {
    pub fn len(&self) -> usize {
        self.count as usize
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    pub fn pads(&self) -> Pads {
        self.pads
    }
    pub fn folders(&self) -> impl Iterator<Item = Folder<'a>> + 'a {
        let mut c = Cursor { buf: self.folders, pos: 0 };
        (0..self.folder_count).map(move |_| read_folder(&mut c).expect("validated by parse"))
    }
    pub fn iter(&self) -> impl Iterator<Item = Macro<'a>> + 'a {
        let mut c = Cursor { buf: self.macros, pos: 0 };
        let version = self.version;
        (0..self.count).map(move |_| read_macro(&mut c, version).expect("validated by parse"))
    }
    pub fn get(&self, i: usize) -> Option<Macro<'a>> {
        self.iter().nth(i)
    }
    #[cfg(feature = "alloc")]
    pub fn to_config(&self) -> Config {
        Config {
            pads: self.pads,
            folders: self
                .folders()
                .map(|f| OwnedFolder { name: alloc::string::String::from(f.name), color: f.color })
                .collect(),
            macros: self.iter().map(|m| m.to_owned()).collect(),
        }
    }
}

impl<'a> Macro<'a> {
    #[cfg(feature = "alloc")]
    pub fn to_owned(&self) -> OwnedMacro {
        OwnedMacro {
            name: alloc::string::String::from(self.name),
            folder: self.folder,
            steps: self
                .steps()
                .map(|s| match s {
                    Step::Keys(m, k) => OwnedStep::Keys(m, k),
                    Step::Text(t) => OwnedStep::Text(alloc::string::String::from(t)),
                    Step::Wait(ms) => OwnedStep::Wait(ms),
                })
                .collect(),
        }
    }

    pub fn steps(&self) -> impl Iterator<Item = Step<'a>> + 'a {
        let mut c = Cursor { buf: self.steps, pos: 0 };
        (0..self.step_count).map(move |_| read_step(&mut c).expect("validated by parse"))
    }
}

#[cfg(feature = "alloc")]
mod encode {
    use super::*;
    use alloc::string::String;
    use alloc::vec::Vec;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum OwnedStep {
        Keys(u8, u8),
        Text(String),
        Wait(u16),
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct OwnedFolder {
        pub name: String,
        pub color: u8,
    }

    /// Everything the Thumbpad stores: button settings, folders, macros.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Config {
        pub pads: Pads,
        pub folders: Vec<OwnedFolder>,
        pub macros: Vec<OwnedMacro>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct OwnedMacro {
        pub name: String,
        pub folder: Option<u8>,
        pub steps: Vec<OwnedStep>,
    }

    /// Encode a set, enforcing every limit `parse` checks, so whatever
    /// encodes here is accepted by the device.
    pub fn encode(config: &Config) -> Result<Vec<u8>, Error> {
        fn put_name(body: &mut Vec<u8>, name: &str) -> Result<(), Error> {
            if name.is_empty() || name.len() > MAX_NAME {
                return Err(Error::BadName);
            }
            body.push(name.len() as u8);
            body.extend_from_slice(name.as_bytes());
            Ok(())
        }
        let macros = &config.macros;
        if macros.len() > MAX_MACROS {
            return Err(Error::TooMany);
        }
        if config.folders.len() > MAX_FOLDERS {
            return Err(Error::BadFolder);
        }
        let mut body = Vec::new();
        let pads = config.pads.encode();
        Pads::decode(&pads, macros.len() as u8)?;
        body.extend_from_slice(&pads);
        body.push(config.folders.len() as u8);
        for f in &config.folders {
            if f.color >= FOLDER_COLORS {
                return Err(Error::BadFolder);
            }
            body.push(f.color);
            put_name(&mut body, &f.name)?;
        }
        for m in macros {
            if m.folder.is_some_and(|f| f as usize >= config.folders.len()) {
                return Err(Error::BadFolder);
            }
            if m.steps.len() > MAX_STEPS {
                return Err(Error::TooMany);
            }
            body.push(m.folder.unwrap_or(NO_FOLDER));
            put_name(&mut body, &m.name)?;
            body.push(m.steps.len() as u8);
            for s in &m.steps {
                match s {
                    OwnedStep::Keys(mods, key) => body.extend_from_slice(&[TAG_KEYS, *mods, *key]),
                    OwnedStep::Text(t) => {
                        let ok = t.bytes().all(|b| b == b'\n' || b == b'\t' || (0x20..0x7F).contains(&b));
                        if !ok || t.len() > u8::MAX as usize {
                            return Err(Error::BadStep);
                        }
                        body.push(TAG_TEXT);
                        body.push(t.len() as u8);
                        body.extend_from_slice(t.as_bytes());
                    }
                    OwnedStep::Wait(ms) => {
                        body.push(TAG_WAIT);
                        body.extend_from_slice(&ms.to_le_bytes());
                    }
                }
            }
        }
        if HEADER_LEN + body.len() > MAX_SET {
            return Err(Error::TooLarge);
        }
        let mut out = Vec::with_capacity(HEADER_LEN + body.len());
        out.extend_from_slice(&MAGIC);
        out.push(VERSION);
        out.push(macros.len() as u8);
        out.extend_from_slice(&(body.len() as u16).to_le_bytes());
        out.extend_from_slice(&crc32(&body).to_le_bytes());
        out.extend_from_slice(&body);
        Ok(out)
    }
}

#[cfg(feature = "alloc")]
pub use encode::{encode, Config, OwnedFolder, OwnedMacro, OwnedStep};

#[cfg(all(test, feature = "alloc"))]
mod tests {
    use super::*;
    use alloc::string::ToString;
    use alloc::vec;
    use alloc::vec::Vec;

    fn sample() -> Config {
        let pads = Pads { l: Binding::Key { mods: 8, key: 0x1D, hold: true }, r: Binding::Macro(1), ..Pads::DEFAULT };
        let folders = vec![OwnedFolder { name: "Dev".to_string(), color: 2 }];
        Config { pads, folders, macros: vec![
            OwnedMacro { name: "Screenshot".to_string(), folder: None, steps: vec![OwnedStep::Keys(0x0A, 0x21)] },
            OwnedMacro {
                name: "Open Terminal".to_string(),
                folder: Some(0),
                steps: vec![
                    OwnedStep::Keys(0x08, 0x2C),
                    OwnedStep::Wait(400),
                    OwnedStep::Text("Terminal".to_string()),
                    OwnedStep::Keys(0, 0x28),
                ],
            },
        ] }
    }

    #[test]
    fn round_trip() {
        let bytes = encode(&sample()).unwrap();
        let set = parse(&bytes).unwrap();
        assert_eq!(set.len(), 2);
        let names: Vec<_> = set.iter().map(|m| m.name).collect();
        assert_eq!(names, ["Screenshot", "Open Terminal"]);
        let steps: Vec<_> = set.get(1).unwrap().steps().collect();
        assert_eq!(
            steps,
            [Step::Keys(0x08, 0x2C), Step::Wait(400), Step::Text("Terminal"), Step::Keys(0, 0x28)]
        );
        assert_eq!(announced_len(&bytes), Some(bytes.len()));
        assert_eq!(set.to_config(), sample());
    }

    #[test]
    fn rejects_corruption() {
        let mut bytes = encode(&sample()).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0x01;
        assert_eq!(parse(&bytes).unwrap_err(), Error::BadCrc);
        assert_eq!(parse(b"nope").unwrap_err(), Error::TooShort);
        assert_eq!(parse(&[0xFF; 32]).unwrap_err(), Error::BadMagic);
    }

    #[test]
    fn erased_flash_is_not_a_set() {
        // A fresh flash sector reads as 0xFF.
        assert_eq!(announced_len(&[0xFF; HEADER_LEN]), None);
    }

    #[test]
    fn limits_are_enforced_on_encode() {
        let one = |m| Config { macros: vec![m], ..Config::default() };
        let long = OwnedMacro { name: "x".repeat(MAX_NAME + 1), folder: None, steps: vec![] };
        assert_eq!(encode(&one(long)).unwrap_err(), Error::BadName);
        let bad = OwnedMacro { name: "t".to_string(), folder: None, steps: vec![OwnedStep::Text("é".to_string())] };
        assert_eq!(encode(&one(bad)).unwrap_err(), Error::BadStep);
    }

    #[test]
    fn dangling_references_are_rejected() {
        let mut c = sample();
        c.macros[0].folder = Some(1);
        assert_eq!(encode(&c).unwrap_err(), Error::BadFolder);
        let mut c = sample();
        c.pads.a = Binding::Macro(2);
        assert_eq!(encode(&c).unwrap_err(), Error::BadBinding);
    }

    #[test]
    fn version_1_sets_still_load() {
        // One macro "Esc": press escape, as the first firmware stored it.
        let body = [3, b'E', b's', b'c', 1, TAG_KEYS, 0, 0x29];
        let mut v1 = vec![b'T', b'P', b'M', b'1', 1, 1, body.len() as u8, 0];
        v1.extend_from_slice(&crc32(&body).to_le_bytes());
        v1.extend_from_slice(&body);
        let c = parse(&v1).unwrap().to_config();
        assert_eq!(c.pads, Pads::DEFAULT);
        assert!(c.folders.is_empty());
        assert_eq!(c.macros[0].name, "Esc");
        assert_eq!(c.macros[0].folder, None);
        assert_eq!(c.macros[0].steps, vec![OwnedStep::Keys(0, 0x29)]);
    }

    #[test]
    fn every_truncation_is_rejected_not_panicking() {
        let bytes = encode(&sample()).unwrap();
        for n in 0..bytes.len() {
            assert!(parse(&bytes[..n]).is_err());
        }
    }
}
