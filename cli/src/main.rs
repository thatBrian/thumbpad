//! thumbpad: manage the Thumbpad's macros from the Mac.
//!
//!   thumbpad check macros.toml     validate and summarise, offline
//!   thumbpad push macros.toml      send to the device (it saves and restarts)
//!   thumbpad info                  what the device is running
//!   thumbpad example               print a starter macros.toml
use std::io::{Read, Write};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use serde::Deserialize;
use thumbpad_format::{encode, shortcut::parse_step, OwnedMacro};

const VID: u16 = 0x1209;
const PID: u16 = 0x0001;
const EXAMPLE: &str = include_str!("../../macros.example.toml");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(rename = "macro", default)]
    macros: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    steps: Vec<String>,
}

fn load(path: &str) -> Result<(Vec<OwnedMacro>, Vec<u8>), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let file: File = toml::from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    let mut macros = Vec::new();
    for e in file.macros {
        let mut steps = Vec::new();
        for s in &e.steps {
            steps.push(parse_step(s).map_err(|err| format!("macro \"{}\": {err}", e.name))?);
        }
        macros.push(OwnedMacro { name: e.name, steps });
    }
    let bytes = encode(&macros).map_err(|e| format!("{path}: {}", e.as_str()))?;
    Ok((macros, bytes))
}

fn open_device(port: Option<&str>) -> Result<Box<dyn serialport::SerialPort>, String> {
    let name = match port {
        Some(p) => p.to_string(),
        None => {
            let ports = serialport::available_ports().map_err(|e| e.to_string())?;
            let mut found: Vec<String> = ports
                .into_iter()
                .filter(|p| matches!(&p.port_type, serialport::SerialPortType::UsbPort(u) if u.vid == VID && u.pid == PID))
                .map(|p| p.port_name)
                .collect();
            // macOS lists each port as /dev/tty.* and /dev/cu.*; cu is the one to open.
            found.sort_by_key(|n| !n.contains("/cu."));
            found.into_iter().next().ok_or("no Thumbpad found: is it plugged in and running Thumbpad?")?
        }
    };
    serialport::new(&name, 115_200)
        .timeout(Duration::from_millis(200))
        .open()
        .map_err(|e| format!("{name}: {e}"))
}

fn read_line(port: &mut dyn serialport::SerialPort, wait: Duration) -> Result<String, String> {
    let deadline = Instant::now() + wait;
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    while Instant::now() < deadline {
        match port.read(&mut byte) {
            Ok(1) if byte[0] == b'\n' => return Ok(String::from_utf8_lossy(&line).into_owned()),
            Ok(1) => line.push(byte[0]),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("no answer from the device".into())
}

fn request(port: Option<&str>, frame: &[u8], wait: Duration) -> Result<String, String> {
    let mut dev = open_device(port)?;
    dev.write_all(frame).map_err(|e| e.to_string())?;
    dev.flush().map_err(|e| e.to_string())?;
    read_line(dev.as_mut(), wait)
}

fn summary(macros: &[OwnedMacro], bytes: &[u8]) {
    for (i, m) in macros.iter().enumerate() {
        println!("{:>2}. {:<24} {} step(s)", i + 1, m.name, m.steps.len());
    }
    println!("{} macros, {} bytes", macros.len(), bytes.len());
}

fn run(args: &[String]) -> Result<(), String> {
    let mut port = None;
    let mut rest = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--port" {
            port = Some(it.next().ok_or("--port needs a device path")?.as_str());
        } else {
            rest.push(a.as_str());
        }
    }
    match rest.as_slice() {
        ["check", path] => {
            let (macros, bytes) = load(path)?;
            summary(&macros, &bytes);
            Ok(())
        }
        ["push", path] => {
            let (macros, bytes) = load(path)?;
            let mut frame = b"TPUP".to_vec();
            frame.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            frame.extend_from_slice(&bytes);
            let answer = request(port, &frame, Duration::from_secs(5))?;
            if let Some(err) = answer.strip_prefix("ERR ") {
                return Err(format!("device refused the macros: {err}"));
            }
            summary(&macros, &bytes);
            println!("device: {answer} (restarting with the new macros)");
            Ok(())
        }
        ["info"] => {
            println!("{}", request(port, b"TPIN", Duration::from_secs(2))?);
            Ok(())
        }
        ["example"] => {
            print!("{EXAMPLE}");
            Ok(())
        }
        _ => Err("usage: thumbpad [--port DEV] check FILE | push FILE | info | example".into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("thumbpad: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn example_file_is_valid() {
        let dir = std::env::temp_dir().join("thumbpad-example.toml");
        std::fs::write(&dir, super::EXAMPLE).unwrap();
        let (macros, bytes) = super::load(dir.to_str().unwrap()).unwrap();
        assert_eq!(macros.len(), 10);
        assert!(thumbpad_format::parse(&bytes).is_ok());
    }
}
