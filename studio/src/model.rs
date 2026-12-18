//! What the editor holds: the settings on the Thumbpad (`base`) and the
//! edited copy (`draft`). Macros and folders carry an id, so they can be
//! moved, renamed and deleted without anything pointing at the wrong one.
use egui::{Event, Key, Modifiers};
use thumbpad_format::shortcut::{key_name, parse_step};
use thumbpad_format::{MAX_FOLDERS, MAX_MACROS, MAX_NAME, MAX_STEPS};
use thumbpad_macrofile::{to_set, Binding, Config, Dpad, OwnedFolder, OwnedMacro, OwnedStep, Pads};

use crate::keymap;

/// Longest text one Type step carries.
pub const MAX_TEXT: usize = 255;

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub id: u64,
    pub name: String,
    pub color: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Macro {
    pub id: u64,
    pub name: String,
    pub folder: Option<u64>,
    pub steps: Vec<OwnedStep>,
}

/// `Binding`, pointing at a macro by id.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sends {
    Off,
    Button(u8),
    Key { mods: u8, key: u8, hold: bool },
    Macro(u64),
}

/// The rows of the Gamepad screen after the D-pad.
pub const PAD_NAMES: [&str; 5] = ["A", "B", "L", "R", "Menu"];

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub folders: Vec<Folder>,
    pub macros: Vec<Macro>,
    pub dpad: Dpad,
    pub pads: [Sends; 5],
}

impl Draft {
    pub fn from_config(c: &Config, next_id: &mut u64) -> Self {
        let mut id = || {
            *next_id += 1;
            *next_id
        };
        let folders: Vec<Folder> =
            c.folders.iter().map(|f| Folder { id: id(), name: f.name.clone(), color: f.color }).collect();
        let macros: Vec<Macro> = c
            .macros
            .iter()
            .map(|m| Macro {
                id: id(),
                name: m.name.clone(),
                folder: m.folder.and_then(|f| folders.get(f as usize)).map(|f| f.id),
                steps: m.steps.clone(),
            })
            .collect();
        let pads = c.pads.list().map(|(_, b)| match b {
            Binding::Off => Sends::Off,
            Binding::Button(n) => Sends::Button(n),
            Binding::Key { mods, key, hold } => Sends::Key { mods, key, hold },
            Binding::Macro(i) => macros.get(i as usize).map_or(Sends::Off, |m| Sends::Macro(m.id)),
        });
        Draft { folders, macros, dpad: c.pads.dpad, pads }
    }

    pub fn to_config(&self) -> Config {
        let [a, b, l, r, menu] = self.pads.map(|s| match s {
            Sends::Off => Binding::Off,
            Sends::Button(n) => Binding::Button(n),
            Sends::Key { mods, key, hold } => Binding::Key { mods, key, hold },
            Sends::Macro(id) => {
                self.macros.iter().position(|m| m.id == id).map_or(Binding::Off, |i| Binding::Macro(i as u8))
            }
        });
        Config {
            pads: Pads { dpad: self.dpad, a, b, l, r, menu },
            folders: self.folders.iter().map(|f| OwnedFolder { name: f.name.clone(), color: f.color }).collect(),
            macros: self
                .macros
                .iter()
                .map(|m| OwnedMacro {
                    name: m.name.clone(),
                    folder: m.folder.and_then(|id| self.folders.iter().position(|f| f.id == id)).map(|i| i as u8),
                    steps: m.steps.clone(),
                })
                .collect(),
        }
    }

    pub fn get(&self, id: u64) -> Option<&Macro> {
        self.macros.iter().find(|m| m.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Macro> {
        self.macros.iter_mut().find(|m| m.id == id)
    }
    pub fn folder(&self, id: u64) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    /// "Mac / Screenshot area"
    pub fn path(&self, id: u64) -> String {
        let Some(m) = self.get(id) else { return "Choose a macro".into() };
        match m.folder.and_then(|f| self.folder(f)) {
            Some(f) => format!("{} / {}", f.name, m.name),
            None => m.name.clone(),
        }
    }

    pub fn delete_macro(&mut self, id: u64) {
        self.macros.retain(|m| m.id != id);
        for p in &mut self.pads {
            if *p == Sends::Macro(id) {
                *p = Sends::Off;
            }
        }
    }

    /// The macros in it stay, in no folder.
    pub fn delete_folder(&mut self, id: u64) {
        self.folders.retain(|f| f.id != id);
        for m in &mut self.macros {
            if m.folder == Some(id) {
                m.folder = None;
            }
        }
    }

    /// Move a macro past its neighbour in the same folder view.
    pub fn shift_macro(&mut self, id: u64, visible: &[u64], down: bool) {
        let Some(at) = visible.iter().position(|v| *v == id) else { return };
        let other = if down { visible.get(at + 1) } else { at.checked_sub(1).and_then(|i| visible.get(i)) };
        let pos = |id: u64| self.macros.iter().position(|m| m.id == id);
        if let (Some(a), Some(b)) = (pos(id), other.and_then(|o| pos(*o))) {
            let m = self.macros.remove(a);
            self.macros.insert(b, m);
        }
    }

    /// The first thing that stops this from being pushed, in plain words.
    pub fn problem(&self) -> Option<String> {
        if self.macros.len() > MAX_MACROS {
            return Some(format!("Too many macros: the Thumbpad holds {MAX_MACROS}"));
        }
        if self.folders.len() > MAX_FOLDERS {
            return Some(format!("Too many folders: the Thumbpad holds {MAX_FOLDERS}"));
        }
        for f in &self.folders {
            if let Some(p) = name_problem(&f.name) {
                return Some(format!("Folder “{}”: {p}", f.name));
            }
        }
        for m in &self.macros {
            if let Some(p) = macro_problem(m) {
                return Some(format!("“{}”: {p}", m.name));
            }
        }
        to_set(&self.to_config()).err()
    }
}

fn name_problem(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        Some("needs a name".into())
    } else if !name.chars().all(|c| (' '..='~').contains(&c)) {
        Some("the Thumbpad's screen only shows plain English letters in names".into())
    } else if name.len() > MAX_NAME {
        Some(format!("the name is longer than {MAX_NAME} characters"))
    } else {
        None
    }
}

pub fn macro_problem(m: &Macro) -> Option<String> {
    if let Some(p) = name_problem(&m.name) {
        return Some(p);
    }
    if m.steps.len() > MAX_STEPS {
        return Some(format!("has more than {MAX_STEPS} steps"));
    }
    m.steps.iter().enumerate().find_map(|(i, s)| step_problem(s).map(|p| format!("step {} {p}", i + 1)))
}

pub fn step_problem(s: &OwnedStep) -> Option<String> {
    match s {
        OwnedStep::Keys(0, 0) => Some("needs a key".into()),
        OwnedStep::Text(t) if t.is_empty() => Some("needs some text".into()),
        OwnedStep::Text(t) if t.len() > MAX_TEXT => Some(format!("is longer than {MAX_TEXT} characters")),
        OwnedStep::Text(t) => {
            t.chars().find(|c| !typable(*c)).map(|c| format!("has “{c}”, which is not on a US keyboard"))
        }
        _ => None,
    }
}

pub fn typable(c: char) -> bool {
    c == '\n' || c == '\t' || (' '..='~').contains(&c)
}

pub struct Doc {
    pub base: Draft,
    pub draft: Draft,
    next_id: u64,
}

impl Doc {
    pub fn new(c: &Config) -> Self {
        let mut next_id = 0;
        let base = Draft::from_config(c, &mut next_id);
        Doc { draft: base.clone(), base, next_id }
    }

    pub fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn dirty(&self) -> bool {
        self.base != self.draft
    }

    pub fn macro_changed(&self, id: u64) -> bool {
        self.draft.get(id) != self.base.get(id)
    }

    /// "2 macros changed", or None when nothing is.
    pub fn summary(&self) -> Option<String> {
        if !self.dirty() {
            return None;
        }
        let (b, d) = (&self.base, &self.draft);
        let edited = d.macros.iter().filter(|m| self.macro_changed(m.id)).count();
        let deleted = b.macros.iter().filter(|m| d.get(m.id).is_none()).count();
        let pads = b.pads.iter().zip(&d.pads).filter(|(a, b)| a != b).count() + (b.dpad != d.dpad) as usize;
        let plural = |n: usize, what: &str| format!("{n} {what}{} changed", if n == 1 { "" } else { "s" });
        Some(match (edited + deleted, pads) {
            (0, 0) if b.folders != d.folders => "Folders changed".into(),
            (0, 0) => "Order changed".into(),
            (m, 0) => plural(m, "macro"),
            (0, p) => plural(p, "button"),
            (m, p) => plural(m + p, "setting"),
        })
    }

    /// The Thumbpad reports holding `c`. Returns false when that is neither
    /// what we loaded nor what we edited while there are edits to lose: the
    /// user has to choose.
    pub fn device_has(&mut self, c: &Config) -> bool {
        if self.draft.to_config() == *c {
            self.base = self.draft.clone();
        } else if self.base.to_config() != *c {
            if self.dirty() {
                return false;
            }
            self.load(c);
        }
        true
    }

    pub fn load(&mut self, c: &Config) {
        self.base = Draft::from_config(c, &mut self.next_id);
        self.draft = self.base.clone();
    }

    /// Keep the edits, now measured against a different Thumbpad's contents.
    pub fn rebase(&mut self, c: &Config) {
        self.base = Draft::from_config(c, &mut self.next_id);
    }
}

/// Turn one input event into recorded steps. Plain characters gather into a
/// Type step; keys with ⌘/⌃/⌥ and keys like Return become Press steps.
pub fn record(steps: &mut Vec<OwnedStep>, event: &Event, mods: Modifiers) -> bool {
    let before = steps.len();
    match event {
        Event::Text(t) if !mods.ctrl && !mods.alt && !mods.command => {
            let t: String = t.chars().filter(|c| (' '..='~').contains(c)).collect();
            if t.is_empty() {
                return false;
            }
            match steps.last_mut() {
                Some(OwnedStep::Text(s)) if s.len() + t.len() <= MAX_TEXT => {
                    s.push_str(&t);
                    return true;
                }
                _ if before < MAX_STEPS => steps.push(OwnedStep::Text(t)),
                _ => {}
            }
        }
        _ => {
            if let Some((m, k)) = pressed(event, mods) {
                let types = key_name(k).is_some_and(|n| n.len() == 1 || n == "space");
                if !(types && m & !thumbpad_format::shortcut::SHIFT == 0) && before < MAX_STEPS {
                    steps.push(OwnedStep::Keys(m, k));
                }
            }
        }
    }
    steps.len() != before
}

/// The key or shortcut an event stands for. egui turns ⌘C/⌘X/⌘V into
/// clipboard events, so those are turned back.
pub fn pressed(event: &Event, mods: Modifiers) -> Option<(u8, u8)> {
    let (key, mods) = match event {
        Event::Key { key, pressed: true, repeat: false, modifiers, .. } => (*key, *modifiers),
        Event::Copy => (Key::C, mods),
        Event::Cut => (Key::X, mods),
        Event::Paste(_) => (Key::V, mods),
        _ => return None,
    };
    match parse_step(&keymap::chord(key, mods)?) {
        Ok(OwnedStep::Keys(m, k)) => Some((m, k)),
        _ => None,
    }
}

/// Pasted text as steps: each line typed, Return between lines.
pub fn paste_steps(text: &str) -> Vec<OwnedStep> {
    let mut out = Vec::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push(OwnedStep::Keys(0, 0x28));
        }
        let chars: Vec<char> = line.chars().collect();
        out.extend(chars.chunks(MAX_TEXT).map(|c| OwnedStep::Text(c.iter().collect())));
    }
    out
}

/// The keycaps for a shortcut, modifiers first.
pub fn caps(mods: u8, key: u8) -> Vec<String> {
    use thumbpad_format::shortcut::{ALT, CTRL, GUI, SHIFT};
    let mac = cfg!(target_os = "macos");
    let mut v: Vec<String> =
        [(CTRL, "⌃", "Ctrl"), (ALT, "⌥", "Alt"), (SHIFT, "⇧", "Shift"), (GUI, "⌘", "Win")]
            .into_iter()
            .filter(|(bit, ..)| mods & bit != 0)
            .map(|(_, m, w)| if mac { m } else { w }.to_string())
            .collect();
    if key != 0 {
        v.push(key_label(key));
    }
    v
}

pub fn key_label(key: u8) -> String {
    let Some(n) = key_name(key) else { return format!("Key {key}") };
    match n.as_str() {
        "enter" => "Return".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "pageup" => "Page Up".into(),
        "pagedown" => "Page Down".into(),
        "capslock" => "Caps Lock".into(),
        _ => n[..1].to_uppercase() + &n[1..],
    }
}

/// "⌘ Space · wait 400 ms · type “Terminal” · Return"
pub fn describe(steps: &[OwnedStep], waits: bool) -> String {
    let parts: Vec<String> = steps
        .iter()
        .filter_map(|s| match s {
            OwnedStep::Keys(m, k) => Some(caps(*m, *k).join(" ")),
            OwnedStep::Text(t) => Some(format!("type “{t}”")),
            OwnedStep::Wait(ms) => waits.then(|| format!("wait {ms} ms")),
        })
        .collect();
    if parts.is_empty() { "No steps yet".into() } else { parts.join(" · ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thumbpad_macrofile::builtins;

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    #[test]
    fn edits_survive_moves_and_deletes() {
        let mut d = Doc::new(&builtins());
        assert_eq!(d.draft.to_config(), builtins());
        assert_eq!(d.summary(), None);
        let (first, third) = (d.draft.macros[0].id, d.draft.macros[2].id);
        d.draft.pads[3] = Sends::Macro(third);
        assert_eq!(d.summary().unwrap(), "1 button changed");
        d.draft.delete_macro(first);
        // The button still points at the same macro, now second.
        assert_eq!(d.draft.to_config().pads.r, Binding::Macro(1));
        assert_eq!(d.summary().unwrap(), "2 settings changed");
        d.draft.delete_macro(third);
        assert_eq!(d.draft.to_config().pads.r, Binding::Off);
    }

    #[test]
    fn reconnecting_never_drops_edits_silently() {
        let on_device = builtins();
        let mut d = Doc::new(&on_device);
        d.draft.macros[0].name = "Mine".into();
        assert!(d.device_has(&on_device) && d.dirty(), "same Thumbpad: edits kept");
        let mut other = builtins();
        other.macros.pop();
        assert!(!d.device_has(&other), "another one: ask");
        let pushed = d.draft.to_config();
        assert!(d.device_has(&pushed) && !d.dirty(), "our push arrived");
    }

    #[test]
    fn recording_gathers_text_and_keeps_shortcuts() {
        let mut s = Vec::new();
        let none = Modifiers::NONE;
        let cmd = Modifiers { command: true, mac_cmd: true, ..none };
        record(&mut s, &key(Key::H, none), none);
        record(&mut s, &Event::Text("h".into()), none);
        record(&mut s, &key(Key::I, Modifiers::SHIFT), Modifiers::SHIFT);
        record(&mut s, &Event::Text("I".into()), Modifiers::SHIFT);
        record(&mut s, &key(Key::Enter, none), none);
        record(&mut s, &key(Key::S, cmd), cmd);
        record(&mut s, &Event::Copy, cmd);
        assert_eq!(
            s,
            [
                OwnedStep::Text("hI".into()),
                OwnedStep::Keys(0, 0x28),
                OwnedStep::Keys(8, 0x16),
                OwnedStep::Keys(8, 0x06)
            ]
        );
    }

    #[test]
    fn problems_are_explained() {
        let mut d = Doc::new(&builtins());
        assert_eq!(d.draft.problem(), None);
        d.draft.macros[1].steps = vec![OwnedStep::Text("café".into())];
        assert!(d.draft.problem().unwrap().contains("é"));
        d.draft.macros[0].name = " ".into();
        assert!(d.draft.problem().unwrap().contains("needs a name"));
        assert_eq!(paste_steps("a\n\nb").len(), 4);
    }
}
