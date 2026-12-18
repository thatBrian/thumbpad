//! `macros.toml` ⇄ `Config` ⇄ the binary set, shared by the CLI and
//! Thumbpad Studio so both read and write exactly the same files.
use serde::{Deserialize, Serialize};
use thumbpad_format::shortcut::{format_step, parse_step};
pub use thumbpad_format::{encode, parse, Binding, Config, Dpad, OwnedFolder, OwnedMacro, OwnedStep, Pads};

pub const EXAMPLE: &str = include_str!("../../macros.example.toml");

/// Folder colour names, in the order the set stores them.
pub const COLORS: [&str; thumbpad_format::FOLDER_COLORS as usize] = ["orange", "blue", "green", "purple", "red", "teal"];

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(skip_serializing_if = "Option::is_none")]
    gamepad: Option<Gamepad>,
    #[serde(rename = "folder", default, skip_serializing_if = "Vec::is_empty")]
    folders: Vec<FolderEntry>,
    #[serde(rename = "macro", default)]
    macros: Vec<Entry>,
}

#[derive(Deserialize, Serialize, Default)]
#[serde(deny_unknown_fields, default)]
struct Gamepad {
    dpad: Option<String>,
    a: Option<String>,
    b: Option<String>,
    l: Option<String>,
    r: Option<String>,
    menu: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct FolderEntry {
    name: String,
    color: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    steps: Vec<String>,
}

fn parse_binding(s: &str, macros: &[OwnedMacro]) -> Result<Binding, String> {
    let s = s.trim();
    let keys = |rest: &str, hold| match parse_step(rest)? {
        OwnedStep::Keys(mods, key) => Ok(Binding::Key { mods, key, hold }),
        _ => Err(format!("\"{s}\": expected a key or shortcut")),
    };
    match s.split_once(' ').unwrap_or((s, "")) {
        ("none", "") => Ok(Binding::Off),
        ("button", n) => match n.trim().parse::<u8>() {
            Ok(n @ 1..=16) => Ok(Binding::Button(n - 1)),
            _ => Err(format!("\"{s}\": buttons are 1 to 16")),
        },
        ("hold", rest) => keys(rest, true),
        ("press", rest) => keys(rest, false),
        ("macro", name) => {
            // "#3" names a macro by position, for when two share a name.
            let by_number = name.strip_prefix('#').and_then(|n| n.parse::<usize>().ok()).and_then(|n| n.checked_sub(1));
            by_number
                .filter(|i| *i < macros.len())
                .or_else(|| macros.iter().position(|m| m.name == name))
                .map(|i| Binding::Macro(i as u8))
                .ok_or_else(|| format!("\"{s}\": no such macro"))
        }
        _ => Err(format!("\"{s}\": use \"button 1\", \"hold cmd+z\", \"press cmd+z\", \"macro NAME\" or \"none\"")),
    }
}

fn format_binding(b: Binding, macros: &[OwnedMacro]) -> String {
    match b {
        Binding::Off => "none".into(),
        Binding::Button(n) => format!("button {}", n + 1),
        Binding::Key { mods, key, hold } => {
            format!("{} {}", if hold { "hold" } else { "press" }, format_step(&OwnedStep::Keys(mods, key)))
        }
        Binding::Macro(i) => {
            let i = i as usize;
            let name = macros.get(i).map(|m| m.name.as_str()).unwrap_or_default();
            let unique = macros.iter().filter(|m| m.name == name).count() == 1 && !name.starts_with('#');
            if unique { format!("macro {name}") } else { format!("macro #{}", i + 1) }
        }
    }
}

const DPADS: [(Dpad, &str); 4] =
    [(Dpad::Hat, "dpad"), (Dpad::Arrows, "arrows"), (Dpad::Wasd, "wasd"), (Dpad::Off, "none")];

pub fn from_toml(text: &str) -> Result<Config, String> {
    let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
    let folders = file
        .folders
        .into_iter()
        .enumerate()
        .map(|(i, f)| {
            let color = match &f.color {
                None => i % COLORS.len(),
                Some(c) => COLORS
                    .iter()
                    .position(|n| n == c)
                    .ok_or_else(|| format!("folder \"{}\": colors are {}", f.name, COLORS.join(", ")))?,
            };
            Ok(OwnedFolder { name: f.name, color: color as u8 })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let macros = file
        .macros
        .into_iter()
        .map(|e| {
            let steps = e
                .steps
                .iter()
                .map(|s| parse_step(s).map_err(|err| format!("macro \"{}\": {err}", e.name)))
                .collect::<Result<_, _>>()?;
            let folder = match &e.folder {
                None => None,
                Some(f) => Some(
                    folders
                        .iter()
                        .position(|x| x.name == *f)
                        .ok_or_else(|| format!("macro \"{}\": no folder \"{f}\"", e.name))? as u8,
                ),
            };
            Ok(OwnedMacro { name: e.name, folder, steps })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let g = file.gamepad.unwrap_or_default();
    let d = Pads::DEFAULT;
    let one = |v: &Option<String>, default| match v {
        None => Ok(default),
        Some(s) => parse_binding(s, &macros).map_err(|e| format!("gamepad: {e}")),
    };
    let pads = Pads {
        dpad: match &g.dpad {
            None => Dpad::Hat,
            Some(s) => {
                DPADS.iter().find(|(_, n)| n == s).ok_or("gamepad: dpad is \"dpad\", \"arrows\", \"wasd\" or \"none\"")?.0
            }
        },
        a: one(&g.a, d.a)?,
        b: one(&g.b, d.b)?,
        l: one(&g.l, d.l)?,
        r: one(&g.r, d.r)?,
        menu: one(&g.menu, d.menu)?,
    };
    Ok(Config { pads, folders, macros })
}

pub fn to_toml(c: &Config) -> String {
    let p = &c.pads;
    let b = |b| Some(format_binding(b, &c.macros));
    let file = File {
        gamepad: Some(Gamepad {
            dpad: DPADS.iter().find(|(d, _)| *d == p.dpad).map(|(_, n)| n.to_string()),
            a: b(p.a),
            b: b(p.b),
            l: b(p.l),
            r: b(p.r),
            menu: b(p.menu),
        }),
        folders: c
            .folders
            .iter()
            .map(|f| FolderEntry { name: f.name.clone(), color: COLORS.get(f.color as usize).map(|s| s.to_string()) })
            .collect(),
        macros: c
            .macros
            .iter()
            .map(|m| Entry {
                name: m.name.clone(),
                folder: m.folder.and_then(|f| c.folders.get(f as usize)).map(|f| f.name.clone()),
                steps: m.steps.iter().map(format_step).collect(),
            })
            .collect(),
    };
    let body = toml::to_string_pretty(&file).unwrap_or_default();
    format!("# Thumbpad settings (see macros.example.toml for the syntax)\n\n{body}")
}

/// Validate and encode, with the device's limits.
pub fn to_set(c: &Config) -> Result<Vec<u8>, String> {
    encode(c).map_err(|e| e.as_str().to_string())
}

pub fn from_set(bytes: &[u8]) -> Result<Config, String> {
    Ok(parse(bytes).map_err(|e| e.as_str().to_string())?.to_config())
}

/// What a Thumbpad with nothing stored runs (same order as the firmware's).
pub fn builtins() -> Config {
    from_toml(EXAMPLE).expect("macros.example.toml is valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_round_trips_through_toml_and_set() {
        let c = builtins();
        assert_eq!(c.macros.len(), 10);
        assert_eq!(c.pads, Pads::DEFAULT);
        assert_eq!(from_toml(&to_toml(&c)).unwrap(), c);
        assert_eq!(from_set(&to_set(&c).unwrap()).unwrap(), c);
    }

    #[test]
    fn folders_and_buttons_round_trip() {
        let c = from_toml(
            r#"
            [gamepad]
            dpad = "wasd"
            l = "hold cmd+z"
            r = "press f13"
            a = "macro Two"
            b = "none"
            [[folder]]
            name = "Dev"
            color = "purple"
            [[macro]]
            name = "One"
            steps = ["esc"]
            [[macro]]
            name = "Two"
            folder = "Dev"
            steps = ["type hi"]
            [[macro]]
            name = "One"
            steps = []
            "#,
        )
        .unwrap();
        assert_eq!(c.pads.a, Binding::Macro(1));
        assert_eq!(c.pads.menu, Binding::Button(9));
        assert_eq!(c.macros[1].folder, Some(0));
        assert_eq!(from_toml(&to_toml(&c)).unwrap(), c);
        // Two macros share a name: refer to the second by number.
        let mut dup = c;
        dup.pads.a = Binding::Macro(2);
        assert_eq!(from_toml(&to_toml(&dup)).unwrap(), dup);
    }

    #[test]
    fn mistakes_are_named() {
        assert!(from_toml("[gamepad]\na = \"macro Nope\"").unwrap_err().contains("no such macro"));
        assert!(from_toml("[[macro]]\nname=\"x\"\nfolder=\"y\"\nsteps=[]").unwrap_err().contains("no folder"));
    }
}
