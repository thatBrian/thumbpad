//! thumbpad: manage a Thumbpad from the command line.
//!
//!   thumbpad check macros.toml       validate and summarise, offline
//!   thumbpad push macros.toml        send to the device (it saves and restarts)
//!   thumbpad pull [macros.toml]      read the device's macros (stdout if no file)
//!   thumbpad info                    what the device is running
//!   thumbpad screenshot shot.png     save what is on the screen
//!   thumbpad press down a ...        tap buttons (up down left right a b lb rb menu)
//!   thumbpad bootloader              reboot into the USB bootloader
//!   thumbpad example                 print a starter macros.toml
use std::process::ExitCode;
use std::time::Duration;

use thumbpad_link::{button_mask, to_rgb8, Device, SOURCE_FLASH};
use thumbpad_macrofile::{builtins, from_set, from_toml, to_set, to_toml, OwnedMacro, EXAMPLE};

fn load(path: &str) -> Result<(Vec<OwnedMacro>, Vec<u8>), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let macros = from_toml(&text).map_err(|e| format!("{path}: {e}"))?;
    let bytes = to_set(&macros).map_err(|e| format!("{path}: {e}"))?;
    Ok((macros, bytes))
}

fn summary(macros: &[OwnedMacro], bytes: usize) {
    for (i, m) in macros.iter().enumerate() {
        println!("{:>2}. {:<24} {} step(s)", i + 1, m.name, m.steps.len());
    }
    println!("{} macros, {} bytes", macros.len(), bytes);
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
            summary(&macros, bytes.len());
            Ok(())
        }
        ["push", path] => {
            let (macros, bytes) = load(path)?;
            let count = Device::open(port)?.push(&bytes)?;
            summary(&macros, bytes.len());
            println!("device saved {count} macros and is restarting");
            Ok(())
        }
        ["pull", out @ ..] if out.len() <= 1 => {
            let (source, bytes) = Device::open(port)?.pull()?;
            let macros = if source == SOURCE_FLASH { from_set(&bytes)? } else { builtins() };
            let text = to_toml(&macros);
            match out.first() {
                Some(path) => {
                    std::fs::write(path, text).map_err(|e| format!("{path}: {e}"))?;
                    let from = if source == SOURCE_FLASH { "flash" } else { "built-ins" };
                    println!("wrote {} macros ({from}) to {path}", macros.len());
                }
                None => print!("{text}"),
            }
            Ok(())
        }
        ["info"] => {
            let mut dev = Device::open(port)?;
            let i = dev.info()?;
            let source = if i.source == SOURCE_FLASH { "flash" } else { "built-in" };
            println!("{}: Thumbpad {} (protocol {}), {} macros from {source}", dev.name, i.version, i.proto, i.macros);
            Ok(())
        }
        ["screenshot", path] => {
            let px = Device::open(port)?.screenshot()?;
            let file = std::fs::File::create(path).map_err(|e| format!("{path}: {e}"))?;
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), 128, 128);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().map_err(|e| e.to_string())?;
            w.write_image_data(&to_rgb8(&px)).map_err(|e| e.to_string())?;
            println!("saved {path}");
            Ok(())
        }
        ["press", buttons @ ..] if !buttons.is_empty() => {
            let mut dev = Device::open(port)?;
            for b in buttons {
                // "a+b" presses both together.
                let mut mask = 0;
                for part in b.split('+') {
                    mask |= button_mask(part).ok_or_else(|| format!("unknown button \"{part}\""))?;
                }
                dev.press(mask, Duration::from_millis(120))?;
                std::thread::sleep(Duration::from_millis(150));
            }
            Ok(())
        }
        ["bootloader"] => Device::open(port)?.bootloader(),
        ["example"] => {
            print!("{EXAMPLE}");
            Ok(())
        }
        _ => Err("usage: thumbpad [--port DEV] check FILE | push FILE | pull [FILE] | info | screenshot FILE.png | press BUTTON... | bootloader | example".into()),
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
