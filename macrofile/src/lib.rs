//! `macros.toml` ⇄ `OwnedMacro`s ⇄ the binary set, shared by the CLI and
//! Thumbpad Studio so both read and write exactly the same files.
use serde::{Deserialize, Serialize};
pub use thumbpad_format::{encode, parse, OwnedMacro, OwnedStep};
use thumbpad_format::shortcut::{format_step, parse_step};

pub const EXAMPLE: &str = include_str!("../../macros.example.toml");

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(rename = "macro", default)]
    macros: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    steps: Vec<String>,
}

pub fn from_toml(text: &str) -> Result<Vec<OwnedMacro>, String> {
    let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
    file.macros
        .into_iter()
        .map(|e| {
            let steps = e
                .steps
                .iter()
                .map(|s| parse_step(s).map_err(|err| format!("macro \"{}\": {err}", e.name)))
                .collect::<Result<_, _>>()?;
            Ok(OwnedMacro { name: e.name, steps })
        })
        .collect()
}

pub fn to_toml(macros: &[OwnedMacro]) -> String {
    let file = File {
        macros: macros
            .iter()
            .map(|m| Entry { name: m.name.clone(), steps: m.steps.iter().map(format_step).collect() })
            .collect(),
    };
    let body = toml::to_string_pretty(&file).unwrap_or_default();
    format!("# Thumbpad macros (see macros.example.toml for the step syntax)\n\n{body}")
}

/// Validate and encode, with the device's limits.
pub fn to_set(macros: &[OwnedMacro]) -> Result<Vec<u8>, String> {
    encode(macros).map_err(|e| e.as_str().to_string())
}

pub fn from_set(bytes: &[u8]) -> Result<Vec<OwnedMacro>, String> {
    let set = parse(bytes).map_err(|e| e.as_str().to_string())?;
    Ok(set.iter().map(|m| m.to_owned()).collect())
}

pub fn builtins() -> Vec<OwnedMacro> {
    from_toml(EXAMPLE).expect("macros.example.toml is valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_round_trips_through_toml_and_set() {
        let m = builtins();
        assert_eq!(m.len(), 10);
        assert_eq!(from_toml(&to_toml(&m)).unwrap(), m);
        assert_eq!(from_set(&to_set(&m).unwrap()).unwrap(), m);
    }
}
