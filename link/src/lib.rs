//! Talk to a Thumbpad over its USB serial port (protocol v4).
use std::io::{Read, Write};
use std::time::{Duration, Instant};

pub use thumbpad_proto::{buttons, kind, preview, Activity, Info as InfoRef, PROTO_VERSION, SCREEN_BYTES, SOURCE_BUILTIN, SOURCE_FLASH};
use thumbpad_proto::{encode, rle, Decoder, HEADER_LEN, CRC_LEN};

pub const VID: u16 = 0x1209;
pub const PID: u16 = 0x0001;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub proto: u8,
    pub source: u8,
    pub macros: u8,
    pub version: String,
}

pub type Screen = Box<[u8; SCREEN_BYTES]>;

/// A message from the device.
#[derive(Clone, Debug)]
pub enum Event {
    Info(Info),
    /// (source, raw set bytes; empty for built-ins)
    Macros(u8, Vec<u8>),
    PushResult { ok: bool, count: u8, msg: String },
    Frame(Screen),
    Error(String),
    Activity(Activity),
}

/// Ports that look like a Thumbpad, best first.
pub fn find() -> Vec<String> {
    let mut found: Vec<String> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .filter(|p| matches!(&p.port_type, serialport::SerialPortType::UsbPort(u) if u.vid == VID && u.pid == PID))
        .map(|p| p.port_name)
        .collect();
    // macOS lists /dev/tty.* and /dev/cu.*; cu is the one to open.
    found.sort_by_key(|n| !n.contains("/cu."));
    found
}

pub struct Device {
    port: Box<dyn serialport::SerialPort>,
    dec: Decoder<Vec<u8>>,
    pub name: String,
}

fn decode_event(k: u8, p: &[u8]) -> Option<Event> {
    Some(match k {
        kind::INFO => {
            let i = InfoRef::decode(p)?;
            Event::Info(Info { proto: i.proto, source: i.source, macros: i.macros, version: i.version.to_string() })
        }
        kind::MACROS => Event::Macros(*p.first()?, p[1..].to_vec()),
        kind::PUSH_RESULT => Event::PushResult {
            ok: *p.first()? != 0,
            count: *p.get(1)?,
            msg: String::from_utf8_lossy(&p[2..]).into_owned(),
        },
        kind::FRAME => {
            let mut px: Screen = Box::new([0; SCREEN_BYTES]);
            if !rle::decode(p, &mut px) {
                return None;
            }
            Event::Frame(px)
        }
        kind::ERROR => Event::Error(String::from_utf8_lossy(p).into_owned()),
        kind::EVENT => Event::Activity(Activity::decode(p)?),
        _ => return None,
    })
}

impl Device {
    pub fn open(port: Option<&str>) -> Result<Self, String> {
        let name = match port {
            Some(p) => p.to_string(),
            None => find().into_iter().next().ok_or("no Thumbpad found: is it plugged in and running Thumbpad?")?,
        };
        let port = serialport::new(&name, 115_200)
            .timeout(Duration::from_millis(20))
            .open()
            .map_err(|e| format!("{name}: {e}"))?;
        Ok(Device { port, dec: Decoder::new(vec![0; thumbpad_proto::RLE_MAX + 64]), name })
    }

    pub fn send(&mut self, k: u8, payload: &[u8]) -> Result<(), String> {
        let mut buf = vec![0; HEADER_LEN + payload.len() + CRC_LEN];
        let n = encode(k, payload, &mut buf).ok_or("frame too large")?;
        self.port.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        self.port.flush().map_err(|e| e.to_string())
    }

    /// Read whatever arrived (up to `wait`) and return decoded events.
    pub fn poll(&mut self, wait: Duration) -> Result<Vec<Event>, String> {
        let deadline = Instant::now() + wait;
        let mut events = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match self.port.read(&mut chunk) {
                Ok(0) => {}
                Ok(n) => self.dec.feed(&chunk[..n], |k, p| events.extend(decode_event(k, p))),
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(e) => return Err(e.to_string()),
            }
            if !events.is_empty() || Instant::now() >= deadline {
                return Ok(events);
            }
        }
    }

    /// Send a request and wait for the first event `pick` accepts.
    pub fn request<T>(
        &mut self,
        k: u8,
        payload: &[u8],
        wait: Duration,
        mut pick: impl FnMut(Event) -> Option<T>,
    ) -> Result<T, String> {
        self.send(k, payload)?;
        let deadline = Instant::now() + wait;
        while Instant::now() < deadline {
            for e in self.poll(Duration::from_millis(50))? {
                if let Event::Error(m) = &e {
                    return Err(format!("device: {m}"));
                }
                if let Some(t) = pick(e) {
                    return Ok(t);
                }
            }
        }
        Err("no answer from the device (is it running a Thumbpad build with protocol v4?)".into())
    }

    pub fn info(&mut self) -> Result<Info, String> {
        self.request(kind::GET_INFO, &[], Duration::from_secs(2), |e| match e {
            Event::Info(i) => Some(i),
            _ => None,
        })
    }

    pub fn pull(&mut self) -> Result<(u8, Vec<u8>), String> {
        self.request(kind::PULL_MACROS, &[], Duration::from_secs(3), |e| match e {
            Event::Macros(s, b) => Some((s, b)),
            _ => None,
        })
    }

    /// Returns the macro count the device saved. The device restarts after.
    pub fn push(&mut self, set: &[u8]) -> Result<u8, String> {
        let (ok, count, msg) = self.request(kind::PUSH_MACROS, set, Duration::from_secs(5), |e| match e {
            Event::PushResult { ok, count, msg } => Some((ok, count, msg)),
            _ => None,
        })?;
        if ok {
            Ok(count)
        } else {
            Err(format!("device refused the macros: {msg}"))
        }
    }

    pub fn subscribe(&mut self, on: bool) -> Result<(), String> {
        self.send(kind::SCREEN, &[on as u8])
    }

    pub fn screenshot(&mut self) -> Result<Screen, String> {
        let shot = self.request(kind::SCREEN, &[1], Duration::from_secs(2), |e| match e {
            Event::Frame(px) => Some(px),
            _ => None,
        });
        let _ = self.subscribe(false);
        shot
    }

    /// Hold `mask` (see `buttons`); the device drops it after
    /// `REMOTE_HOLD_MS` unless refreshed.
    pub fn buttons(&mut self, mask: u16) -> Result<(), String> {
        self.send(kind::BUTTONS, &mask.to_le_bytes())
    }

    /// Press and release, refreshing while held.
    pub fn press(&mut self, mask: u16, hold: Duration) -> Result<(), String> {
        let end = Instant::now() + hold;
        while Instant::now() < end {
            self.buttons(mask)?;
            std::thread::sleep(Duration::from_millis(50));
        }
        self.buttons(0)
    }

    /// See `preview`; repeat within `PREVIEW_HOLD_MS` to keep it on.
    pub fn preview(&mut self, mode: u8) -> Result<(), String> {
        self.send(kind::PREVIEW, &[mode])
    }

    pub fn bootloader(&mut self) -> Result<(), String> {
        self.send(kind::BOOTLOADER, &[])
    }
}

/// RGB565 big-endian → RGB8, for PNGs and textures.
pub fn to_rgb8(px: &[u8; SCREEN_BYTES]) -> Vec<u8> {
    px.chunks(2)
        .flat_map(|c| {
            let v = u16::from_be_bytes([c[0], c[1]]);
            let r = ((v >> 11) & 0x1F) as u8;
            let g = ((v >> 5) & 0x3F) as u8;
            let b = (v & 0x1F) as u8;
            [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)]
        })
        .collect()
}

pub fn button_mask(name: &str) -> Option<u16> {
    Some(match name.to_ascii_lowercase().as_str() {
        "up" => buttons::UP,
        "down" => buttons::DOWN,
        "left" => buttons::LEFT,
        "right" => buttons::RIGHT,
        "a" => buttons::A,
        "b" => buttons::B,
        "lb" | "l" => buttons::LB,
        "rb" | "r" => buttons::RB,
        "menu" => buttons::MENU,
        _ => return None,
    })
}
