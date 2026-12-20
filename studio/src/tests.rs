//! Drives the real screens with a pretend Thumbpad on the other end.
//! Set STUDIO_SHOTS=dir to also save a picture of each screen.
use std::sync::mpsc::{channel, Receiver, Sender};

use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use thumbpad_link::buttons as btn;
use thumbpad_macrofile::{from_toml, Binding, OwnedStep};

use super::*;

const DEMO: &str = r#"
[gamepad]
l = "hold cmd+z"
r = "macro Screenshot area"
[[folder]]
name = "Mac"
[[folder]]
name = "Dev"
[[macro]]
name = "Screenshot area"
folder = "Mac"
steps = ["cmd+shift+4"]
[[macro]]
name = "Open Terminal"
folder = "Dev"
steps = ["cmd+space", "wait 400", "type Terminal", "wait 300", "enter"]
[[macro]]
name = "git status"
folder = "Dev"
steps = ["type git status", "enter"]
[[macro]]
name = "Lock screen"
steps = ["ctrl+cmd+q"]
"#;

struct Rig {
    h: Harness<'static, Studio>,
    dev: Sender<Ev>,
    cmds: Receiver<Cmd>,
}

impl Rig {
    fn new() -> Self {
        let (tx, cmds) = channel();
        let (dev, rx) = channel();
        let h = Harness::builder()
            .with_size([1180.0, 800.0])
            .with_pixels_per_point(1.0)
            .with_max_steps(8)
            .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::new(tx, rx));
        let mut r = Rig { h, dev, cmds };
        r.step();
        r
    }
    /// Connected to the demo Thumbpad, on `tab`.
    fn on(tab: &str) -> Self {
        let mut r = Rig::new();
        r.plug(&demo());
        assert_eq!(r.s().tab, Tab::Preview, "Studio opens on Preview");
        if tab != "Preview" {
            r.tab(tab);
        }
        r
    }
    fn tab(&mut self, name: &str) {
        self.h.get_by_role_and_label(egui::Role::Tab, name).click();
        // Long enough for the slide between views to finish.
        for _ in 0..40 {
            self.h.step();
        }
    }
    fn plug(&mut self, c: &Config) {
        let info = Info { proto: PROTO_VERSION, source: SOURCE_FLASH, macros: c.macros.len() as u8, version: "abc1234".into() };
        self.dev.send(Ev::Connected(info)).unwrap();
        self.step();
        self.dev.send(Ev::Pulled(SOURCE_FLASH, to_set(c).unwrap())).unwrap();
        self.step();
    }
    /// A few frames: spinners never settle, so `run` would not return.
    fn step(&mut self) {
        for _ in 0..4 {
            self.h.step();
        }
    }
    fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click();
        self.step();
    }
    fn s(&self) -> &Studio {
        self.h.state()
    }
    fn draft(&self) -> Config {
        self.s().doc.draft.to_config()
    }
    fn pushed(&self) -> Option<Config> {
        self.cmds.try_iter().find_map(|c| match c {
            Cmd::Push(b) => Some(from_set(&b).unwrap()),
            _ => None,
        })
    }
    fn shot(&mut self, name: &str) {
        if let Ok(dir) = std::env::var("STUDIO_SHOTS") {
            std::fs::create_dir_all(&dir).unwrap();
            self.h.render().unwrap().save(format!("{dir}/{name}.png")).unwrap();
        }
    }
}

fn demo() -> Config {
    from_toml(DEMO).unwrap()
}

#[test]
fn edit_push_and_reconnect() {
    let mut r = Rig::on("Macros");
    r.click("Folder Dev");
    assert_eq!(r.s().selected, r.s().doc.draft.macros.get(1).map(|m| m.id));
    r.shot("1-macros");

    r.click("Push changes");
    assert!(r.pushed().is_none(), "nothing changed, nothing to push");

    // Add a shortcut step by pressing it.
    r.click("+ Step");
    r.click("Press a key or shortcut");
    r.h.key_press_modifiers(Modifiers { command: true, mac_cmd: true, ..Modifiers::SHIFT }, Key::K);
    r.step();
    r.shot("2-shortcut");
    r.click("Use this");
    assert_eq!(r.draft().macros[1].steps.last(), Some(&OwnedStep::Keys(0x0A, 0x0E)));
    assert_eq!(r.s().doc.summary().unwrap(), "1 macro changed");
    r.shot("3-changed");

    r.click("Push changes");
    let sent = r.pushed().expect("pushed");
    assert_eq!(sent, r.draft());
    r.dev.send(Ev::Pushed(Ok(4))).unwrap();
    r.step();
    r.shot("4-updating");
    r.dev.send(Ev::Disconnected).unwrap();
    r.step();
    assert_eq!(r.s().update.as_ref().unwrap().stage, Stage::Reconnecting);
    r.plug(&sent);
    assert_eq!(r.s().update.as_ref().unwrap().stage, Stage::Done);
    assert!(!r.s().doc.dirty());
}

#[test]
fn record_types_and_shortcuts() {
    let mut r = Rig::on("Macros");
    r.click("Macro Lock screen");
    r.click("● Record");
    r.h.event(Event::Text("ls".into()));
    r.step();
    r.h.key_press(Key::Enter);
    r.step();
    r.shot("5-recording");
    r.click("■ Stop");
    r.h.event(Event::Text("ignored".into()));
    r.step();
    let steps = &r.draft().macros[3].steps;
    assert_eq!(steps[1..], [OwnedStep::Text("ls".into()), OwnedStep::Keys(0, 0x28)]);
}

#[test]
fn folders_delete_and_undo() {
    let mut r = Rig::on("Macros");
    r.click("+ New folder");
    r.h.event(Event::Text("Games".into()));
    r.step();
    r.h.key_press(Key::Enter);
    r.step();
    assert_eq!(r.draft().folders[2].name, "Games");
    r.click("New macro");
    assert_eq!(r.draft().macros[4].folder, Some(2));
    assert_eq!(r.s().doc.summary().unwrap(), "1 macro changed");

    r.click("Folder Mac");
    r.click("More");
    r.click("Delete macro");
    assert_eq!(r.draft().pads.r, Binding::Off, "the button that ran it is cleared");
    r.shot("6-undo");
    r.click("Undo");
    assert_eq!(r.draft().pads.r, Binding::Macro(0));
}

#[test]
fn dragging_files_a_macro() {
    let mut r = Rig::on("Macros");
    let from = r.h.get_by_label("Macro Lock screen").rect().center();
    let to = r.h.get_by_label("Folder Dev").rect().center();
    r.h.drag_at(from);
    r.step();
    r.h.hover_at(from + vec2(-20.0, -20.0));
    r.step();
    r.h.hover_at(to);
    r.step();
    r.shot("7-dragging");
    r.h.drop_at(to);
    r.step();
    assert_eq!(r.draft().macros[3].folder, Some(1));
}

#[test]
fn gamepad_bindings() {
    let mut r = Rig::on("Preview");
    r.h.get_by_role_and_label(egui::Role::Tab, "Gamepad").click();
    // Catch the slide halfway.
    for _ in 0..60 {
        r.h.run_steps(1);
        let x = r.h.query_by_label_contains("L sends").map(|n| n.rect().left());
        if x.is_some() {
            break;
        }
    }
    r.shot("8a-sliding");
    r.tab("Gamepad");
    assert!(r.h.query_by_label("Output").is_none(), "the side panel has gone");
    r.shot("8-gamepad");

    let mode = |r: &Rig| r.cmds.try_iter().filter_map(|c| if let Cmd::Preview(m) = c { Some(m) } else { None }).last();
    assert_eq!(mode(&r), Some(mode::GAMEPAD));
    r.dev.send(Ev::Activity(Activity::Held(btn::RB))).unwrap();
    r.dev.send(Ev::Activity(Activity::Pad { bit: btn::RB, sent: false })).unwrap();
    r.step();
    assert_eq!((r.s().device_mask, r.s().output.len()), (btn::RB, 0), "lit, not listed");
    r.shot("8e-device-press");
    r.dev.send(Ev::Activity(Activity::Held(0))).unwrap();
    // Another app in front: the Thumbpad is free to play.
    r.h.state_mut().sync_preview(false);
    assert_eq!(mode(&r), Some(mode::OFF));
    r.step();
    assert_eq!(mode(&r), Some(mode::GAMEPAD));

    r.click(if cfg!(target_os = "macos") { "L sends held ⌘ Z" } else { "L sends held Win Z" });
    r.shot("8b-key-popup");
    r.click("L shortcut");
    r.h.key_press(Key::F5);
    r.step();
    r.click("Use this");
    assert_eq!(r.draft().pads.l, Binding::Key { mods: 0, key: 0x3E, hold: true });
    assert_eq!(r.s().doc.summary().unwrap(), "1 button changed");

    // The button on the drawing opens the same choices.
    r.click("Thumbpad A");
    r.shot("8c-button-popup");
    r.click("Button 3");
    assert_eq!(r.draft().pads.a, Binding::Button(2));
    r.click("Macro");
    r.click("Dev / git status");
    assert_eq!(r.draft().pads.a, Binding::Macro(2));
    r.h.key_press(Key::Escape);
    r.step();
    r.click("D-pad sends Gamepad D-pad");
    r.click("W A S D keys");
    assert_eq!(r.draft().pads.dpad, thumbpad_macrofile::Dpad::Wasd);
    assert_eq!(r.s().sent_mask, 0, "clicking here presses nothing on the Thumbpad");
    r.shot("8d-changed");
}

#[test]
fn preview_is_silent_until_switched() {
    let mut r = Rig::on("Preview");
    let modes = |r: &Rig| -> Vec<u8> {
        r.cmds.try_iter().filter_map(|c| if let Cmd::Preview(m) = c { Some(m) } else { None }).collect()
    };
    assert_eq!(modes(&r), [mode::TEST]);
    for a in [
        Activity::Page(2),
        Activity::Press(btn::DOWN),
        Activity::Folder(1),
        Activity::Select(1),
        Activity::Run { index: 1, sent: false },
        Activity::Pad { bit: btn::LB, sent: false },
    ] {
        r.dev.send(Ev::Activity(a)).unwrap();
    }
    let px = Box::new([0x12; thumbpad_link::SCREEN_BYTES]);
    r.dev.send(Ev::Frame(px)).unwrap();
    r.step();
    r.h.key_down(Key::Z);
    r.step();
    assert_eq!(r.s().sent_mask, btn::A);
    r.shot("9-preview");
    r.h.key_up(Key::Z);
    std::thread::sleep(Duration::from_millis(80));
    r.step();
    assert_eq!(r.s().sent_mask, 0);
    let held: Vec<u16> = r.cmds.try_iter().filter_map(|c| if let Cmd::Buttons(m) = c { Some(m) } else { None }).collect();
    assert_eq!(held, [btn::A, 0]);
    // A press on the Thumbpad itself lights up, and lists nothing extra.
    let lines = r.s().output.len();
    r.dev.send(Ev::Activity(Activity::Held(btn::B | btn::LB))).unwrap();
    r.step();
    assert_eq!((r.s().device_mask, r.s().output.len()), (btn::B | btn::LB, lines));
    r.shot("9b-device-press");
    r.dev.send(Ev::Activity(Activity::Held(0))).unwrap();
    r.step();
    assert_eq!(r.s().device_mask, 0);
    r.h.get_by_role_and_label(egui::Role::Switch, "Send to computer").click();
    r.step();
    assert_eq!(modes(&r), [mode::LIVE]);
    r.tab("Macros");
    assert_eq!(modes(&r), [mode::OFF]);
}

#[test]
fn unplugging_keeps_edits() {
    let mut r = Rig::new();
    r.shot("10-connect");
    r.dev.send(Ev::Opening).unwrap();
    r.step();
    r.h.get_by_label("Connect your Thumbpad");
    r.h.state_mut().opening = Some(Instant::now() - STUCK_AFTER * 2);
    r.step();
    r.h.get_by_label("Your Thumbpad is not answering");
    r.plug(&demo());
    r.tab("Macros");
    r.click("Macro Lock screen");
    r.click("Paste text…");
    r.h.event(Event::Text("one".into()));
    r.step();
    r.click("Add to macro");
    assert_eq!(r.draft().macros[3].steps.len(), 2);
    r.dev.send(Ev::Disconnected).unwrap();
    r.step();
    r.h.get_by_label("Connect your Thumbpad");
    r.h.get_by_label("Your changes are kept until you can push them.");
    let mut other = demo();
    other.macros.pop();
    r.plug(&other);
    r.shot("11-conflict");
    r.click("Keep my changes");
    assert_eq!(r.draft().macros[3].steps.len(), 2);
    r.click("Discard");
    r.click("Discard changes");
    assert_eq!(r.draft(), other);
}

/// The same, against the Thumbpad plugged into this machine. Puts back what
/// was on it. `thumbpad-studio-tests --ignored real_thumbpad`
#[test]
#[ignore = "needs a Thumbpad plugged in"]
fn real_thumbpad() {
    let (tx, dev_rx) = device::spawn(egui::Context::default());
    let (_, cmds) = channel();
    let (dev, _) = channel();
    let mut h = Harness::builder()
        .with_size([1180.0, 800.0])
        .with_max_steps(8)
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::new(tx, dev_rx));
    h.step();
    let mut r = Rig { h, dev, cmds };
    fn s_tail(s: &Studio) -> &[preview::Line] {
        &s.output[s.output.len().saturating_sub(4)..]
    }
    fn until(r: &mut Rig, what: &str, ok: impl Fn(&Studio) -> bool) {
        let end = Instant::now() + Duration::from_secs(25);
        while !ok(r.s()) {
            assert!(Instant::now() < end, "timed out: {what}; output: {:#?}", s_tail(r.s()));
            std::thread::sleep(Duration::from_millis(15));
            r.h.step();
        }
    }
    fn push(r: &mut Rig) {
        r.click("Push changes");
        until(r, "push", |s| s.update.as_ref().is_some_and(|u| matches!(u.stage, Stage::Done | Stage::Failed(_))));
        assert_eq!(r.s().update.as_ref().unwrap().stage, Stage::Done);
        until(r, "sheet closes", |s| s.update.is_none());
        assert!(!r.s().doc.dirty());
    }
    /// Tap a key and wait for the Thumbpad to report something.
    fn tap(r: &mut Rig, k: Key) -> String {
        let n = r.s().output.len();
        r.h.key_down(k);
        until(r, "activity", |s| s.output.len() > n);
        r.h.key_up(k);
        until(r, "release", |s| s.sent_mask == 0);
        let end = Instant::now() + Duration::from_millis(120);
        while Instant::now() < end {
            r.h.step();
        }
        let text = |l: &preview::Line| format!("{l:?}");
        r.s().output[n..].iter().map(text).collect::<Vec<_>>().join("\n")
    }

    until(&mut r, "connect", |s| matches!(s.link, Link::Ready(_)));
    let original = r.draft();
    r.h.state_mut().load_for_test(&demo());
    push(&mut r);

    r.tab("Preview");
    until(&mut r, "screen", |s| s.screen.is_some());
    // The mode picker may be on either row: go to Macros via what it reports.
    let mut seen = tap(&mut r, Key::Z);
    if seen.contains("Gamepad") {
        r.h.key_down(Key::Enter);
        until(&mut r, "menu hold leaves gamepad", |s| s.output.iter().any(|l| format!("{l:?}").contains("Mode picker")));
        r.h.key_up(Key::Enter);
        until(&mut r, "release", |s| s.sent_mask == 0);
        tap(&mut r, Key::ArrowDown);
        seen = tap(&mut r, Key::Z);
    }
    assert!(seen.contains("Macros"), "{seen}");
    tap(&mut r, Key::ArrowDown);
    let seen = tap(&mut r, Key::Z);
    assert!(seen.contains("Dev folder") && seen.contains("Open Terminal"), "{seen}");
    let seen = tap(&mut r, Key::Z);
    assert!(seen.contains("Ran") && seen.contains("Open Terminal"), "{seen}");
    r.shot("20-real-preview");

    // The Gamepad tab borrows the screen, then gives the macro list back.
    let pause = |r: &mut Rig| {
        let end = Instant::now() + Duration::from_millis(400);
        until(r, "pause", |_| Instant::now() > end);
    };
    r.tab("Gamepad");
    pause(&mut r);
    r.shot("22-real-gamepad");
    r.tab("Preview");
    pause(&mut r);
    let seen = tap(&mut r, Key::Z);
    assert!(seen.contains("Ran") && seen.contains("Open Terminal"), "back where it was: {seen}");

    // Live: the computer still cannot make it type.
    r.h.get_by_role_and_label(egui::Role::Switch, "Send to computer").click();
    r.step();
    std::thread::sleep(Duration::from_millis(100));
    let n = r.s().output.len();
    r.h.key_down(Key::Z);
    let end = Instant::now() + Duration::from_millis(400);
    until(&mut r, "held A", |_| Instant::now() > end);
    r.h.key_up(Key::Z);
    until(&mut r, "release", |s| s.sent_mask == 0);
    assert_eq!(r.s().output.len(), n, "remote A did something on the macro list: {:?}", s_tail(r.s()));
    tap(&mut r, Key::X);
    tap(&mut r, Key::X);
    tap(&mut r, Key::ArrowUp);
    tap(&mut r, Key::Z);
    let seen = tap(&mut r, Key::Q);
    assert!(seen.contains("Not typed"), "remote L typed: {seen}");
    let seen = tap(&mut r, Key::Z);
    assert!(seen.contains("Button 1"), "{seen}");
    r.shot("21-real-live");

    r.h.state_mut().load_for_test(&original);
    push(&mut r);
    assert_eq!(r.draft(), original);
}

/// Pictures for the README: `scripts/readme-shots.sh`.
#[test]
#[ignore = "writes the README pictures"]
fn readme_shots() {
    use embedded_graphics::framebuffer::{buffer_size, Framebuffer};
    use embedded_graphics::pixelcolor::{raw::BigEndian, raw::RawU16, Rgb565};
    use thumbpad_ui::{draw, Buttons, Library, Screen};

    const CONFIG: &str = r#"
        [gamepad]
        l = "hold cmd+z"
        r = "macro Screenshot area"
        [[folder]]
        name = "Mac"
        color = "orange"
        [[folder]]
        name = "Dev"
        color = "green"
        [[folder]]
        name = "Meetings"
        color = "purple"
        [[macro]]
        name = "Open Terminal"
        folder = "Dev"
        steps = ["cmd+space", "wait 400", "type Terminal", "wait 300", "enter"]
        [[macro]]
        name = "git status"
        folder = "Dev"
        steps = ["type git status", "enter"]
        [[macro]]
        name = "Run tests"
        folder = "Dev"
        steps = ["type cargo test", "enter"]
        [[macro]]
        name = "Screenshot area"
        folder = "Mac"
        steps = ["cmd+shift+4"]
        [[macro]]
        name = "Mission Control"
        folder = "Mac"
        steps = ["ctrl+up"]
        [[macro]]
        name = "Lock screen"
        folder = "Mac"
        steps = ["ctrl+cmd+q"]
        [[macro]]
        name = "Mute"
        folder = "Meetings"
        steps = ["cmd+shift+a"]
        [[macro]]
        name = "Paste plain text"
        steps = ["cmd+alt+shift+v"]
    "#;
    let config = from_toml(CONFIG).unwrap();
    let frame = |s: Screen| {
        let mut fb = Framebuffer::<Rgb565, RawU16, BigEndian, 128, 128, { buffer_size::<Rgb565>(128, 128) }>::new();
        draw(&s, &mut fb).unwrap();
        Ev::Frame(Box::new(*fb.data()))
    };
    let names: Vec<&str> = config.macros.iter().map(|m| m.name.as_str()).collect();
    let folder_of: Vec<u8> = config.macros.iter().map(|m| m.folder.unwrap_or(0xFF)).collect();
    let folders: Vec<&str> = config.folders.iter().map(|f| f.name.as_str()).collect();
    let lib = Library { names: &names, folder_of: &folder_of, folders: &folders };

    let (tx, cmds) = channel();
    let (dev, rx) = channel();
    let h = Harness::builder()
        .with_size([1180.0 + 16.0, 760.0 + 16.0])
        .with_pixels_per_point(2.0)
        .with_step_dt(1.0 / 25.0)
        .with_max_steps(8)
        .build_ui_state(|ui, s: &mut Studio| s.frame(ui), Studio::new(tx, rx));
    let mut r = Rig { h, dev, cmds };
    let settle = |r: &mut Rig| (0..30).for_each(|_| r.h.step());
    r.step();
    r.shot("connect");

    r.plug(&config);
    for a in [Activity::Page(2), Activity::Press(btn::DOWN), Activity::Press(btn::A), Activity::Folder(1), Activity::Select(0), Activity::Run { index: 0, sent: false }] {
        r.dev.send(Ev::Activity(a)).unwrap();
    }
    r.dev.send(frame(Screen::MacroList { lib, folder: Some(1), selected: 0, toast: None })).unwrap();
    r.dev.send(Ev::Activity(Activity::Held(btn::A))).unwrap();
    settle(&mut r);
    r.shot("preview");

    r.dev.send(Ev::Activity(Activity::Held(0))).unwrap();
    settle(&mut r);
    r.shot("slide-000");
    r.dev.send(frame(Screen::Gamepad { buttons: Buttons::default(), usb_connected: true })).unwrap();
    r.h.state_mut().tab = Tab::Gamepad;
    for i in 1..=14 {
        r.h.step();
        r.shot(&format!("slide-{i:03}"));
    }
    settle(&mut r);
    r.h.get_by_label("R sends Mac / Screenshot area").click();
    settle(&mut r);
    r.h.remove_cursor();
    settle(&mut r);
    r.shot("gamepad");
    r.h.key_press(Key::Escape);
    settle(&mut r);

    r.tab("Macros");
    r.click("Folder Dev");
    r.click("Macro Open Terminal");
    r.h.remove_cursor();
    settle(&mut r);
    r.shot("macros");
}
