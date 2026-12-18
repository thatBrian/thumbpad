//! The device connection lives on its own thread: it finds the Thumbpad,
//! keeps the screen stream on, forwards requests, and reconnects by itself
//! (after a push the device restarts, which looks like an unplug).
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use thumbpad_link::{Device, Event, Info, Screen};

pub enum Cmd {
    Buttons(u16),
    Pull,
    Push(Vec<u8>),
    Bootloader,
}

pub enum Ev {
    Connected { port: String, info: Info },
    Disconnected,
    Frame(Screen),
    Pulled(u8, Vec<u8>),
    Pushed(Result<u8, String>),
    Note(String),
}

pub fn spawn(ctx: egui::Context) -> (Sender<Cmd>, Receiver<Ev>) {
    let (cmd_tx, cmd_rx) = channel::<Cmd>();
    let (ev_tx, ev_rx) = channel::<Ev>();
    std::thread::Builder::new()
        .name("thumbpad-device".into())
        .spawn(move || run(cmd_rx, ev_tx, ctx))
        .expect("spawn device thread");
    (cmd_tx, ev_rx)
}

fn run(cmds: Receiver<Cmd>, out: Sender<Ev>, ctx: egui::Context) {
    let send = |e: Ev| {
        let _ = out.send(e);
        ctx.request_repaint();
    };
    loop {
        let mut dev = match Device::open(None).and_then(|mut d| d.info().map(|i| (d, i))) {
            Ok((d, info)) => {
                send(Ev::Connected { port: d.name.clone(), info });
                d
            }
            Err(_) => {
                // Not connected: answer requests so the UI never waits.
                loop {
                    match cmds.try_recv() {
                        Ok(Cmd::Pull | Cmd::Push(_) | Cmd::Bootloader) => {
                            send(Ev::Note("no Thumbpad connected".into()))
                        }
                        Ok(Cmd::Buttons(_)) => {}
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => return,
                    }
                }
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
        };
        let _ = dev.subscribe(true);
        let mut mask = 0u16;
        let mut refreshed = Instant::now();
        let ok = 'session: loop {
            loop {
                let cmd = match cmds.try_recv() {
                    Ok(c) => c,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                };
                match cmd {
                    Cmd::Buttons(m) => {
                        if m != mask {
                            mask = m;
                            if dev.buttons(mask).is_err() {
                                break 'session false;
                            }
                            refreshed = Instant::now();
                        }
                    }
                    Cmd::Pull => match dev.pull() {
                        Ok((source, bytes)) => send(Ev::Pulled(source, bytes)),
                        Err(e) => send(Ev::Note(e)),
                    },
                    Cmd::Push(bytes) => {
                        let r = dev.push(&bytes);
                        let restarting = r.is_ok();
                        send(Ev::Pushed(r));
                        if restarting {
                            break 'session true;
                        }
                    }
                    Cmd::Bootloader => {
                        let _ = dev.bootloader();
                        send(Ev::Note("Thumbpad is in the bootloader, ready to flash".into()));
                        break 'session true;
                    }
                }
            }
            // Held remote buttons expire on the device unless refreshed.
            if mask != 0 && refreshed.elapsed() > Duration::from_millis(80) {
                if dev.buttons(mask).is_err() {
                    break false;
                }
                refreshed = Instant::now();
            }
            match dev.poll(Duration::from_millis(15)) {
                Ok(events) => {
                    for e in events {
                        match e {
                            Event::Frame(px) => send(Ev::Frame(px)),
                            Event::Error(m) => send(Ev::Note(format!("device: {m}"))),
                            _ => {}
                        }
                    }
                }
                Err(_) => break false,
            }
        };
        let _ = ok;
        drop(dev);
        send(Ev::Disconnected);
        std::thread::sleep(Duration::from_millis(700));
    }
}
