//! The device connection lives on its own thread: it finds the Thumbpad,
//! keeps the screen stream on, forwards requests, and reconnects by itself
//! (after a push the device restarts, which looks like an unplug).
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use thumbpad_link::{find, preview, Activity, Device, Event, Info, Screen};

pub enum Cmd {
    Buttons(u16),
    Pull,
    Push(Vec<u8>),
    /// `thumbpad_link::preview` mode; kept alive until changed.
    Preview(u8),
}

pub enum Ev {
    Connected(Info),
    Disconnected,
    /// A Thumbpad is there and we are about to open its port. If nothing
    /// follows, the open itself is stuck: the Thumbpad stopped answering.
    Opening,
    /// A Thumbpad is there but the port will not open.
    Busy,
    Frame(Screen),
    Pulled(u8, Vec<u8>),
    Pushed(Result<u8, String>),
    Activity(Activity),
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
    let mut mode = preview::OFF;
    loop {
        if !find().is_empty() {
            send(Ev::Opening);
        }
        let mut dev = match Device::open(None).and_then(|mut d| d.info().map(|i| (d, i))) {
            Ok((d, info)) => {
                send(Ev::Connected(info));
                d
            }
            Err(_) => {
                if !find().is_empty() {
                    send(Ev::Busy);
                }
                // Not connected: answer requests so the UI never waits.
                loop {
                    match cmds.try_recv() {
                        Ok(Cmd::Push(_)) => send(Ev::Pushed(Err("the Thumbpad is not connected".into()))),
                        Ok(Cmd::Pull) => {}
                        Ok(Cmd::Preview(m)) => mode = m,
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
        let mut previewed = Instant::now();
        if mode != preview::OFF {
            let _ = dev.preview(mode);
        }
        'session: loop {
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
                                break 'session;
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
                            break 'session;
                        }
                    }
                    Cmd::Preview(m) => {
                        mode = m;
                        if dev.preview(m).is_err() {
                            break 'session;
                        }
                        previewed = Instant::now();
                    }
                }
            }
            // The device leaves preview by itself unless told to stay.
            if mode != preview::OFF && previewed.elapsed() > Duration::from_millis(400) {
                if dev.preview(mode).is_err() {
                    break;
                }
                previewed = Instant::now();
            }
            // Held remote buttons expire on the device unless refreshed.
            if mask != 0 && refreshed.elapsed() > Duration::from_millis(80) {
                if dev.buttons(mask).is_err() {
                    break;
                }
                refreshed = Instant::now();
            }
            match dev.poll(Duration::from_millis(15)) {
                Ok(events) => {
                    for e in events {
                        match e {
                            Event::Frame(px) => send(Ev::Frame(px)),
                            Event::Activity(a) => send(Ev::Activity(a)),
                            Event::Error(m) => send(Ev::Note(format!("device: {m}"))),
                            _ => {}
                        }
                    }
                }
                Err(_) => break,
            }
        }
        drop(dev);
        send(Ev::Disconnected);
        std::thread::sleep(Duration::from_millis(700));
    }
}
