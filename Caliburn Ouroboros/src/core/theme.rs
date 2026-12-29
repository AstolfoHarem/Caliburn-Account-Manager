//! RAMTheme.ini: own colours per part of the window. Themes made for the original manager still load.
use super::ini::{Ini, Section};
use super::tools::{Json, lock};
use super::{Out, paths};
use serde_json::{Map, Value};
use std::path::Path;
use std::sync::Mutex;

static GATE: Mutex<()> = Mutex::new(());

const DEFAULTS: &[(&str, &str)] = &[
    ("AccountsBG", "#1E141F"),
    ("AccountsFG", "#FFF8FB"),
    ("ButtonsBG", "#2B202C"),
    ("ButtonsFG", "#FFF8FB"),
    ("ButtonsBC", "#FF95B9"),
    ("ButtonStyle", "Flat"),
    ("FormsBG", "#120C14"),
    ("FormsFG", "#FFF8FB"),
    ("DarkTopBar", "False"),
    ("ShowHeaders", "True"),
    ("TextBoxesBG", "#110C15"),
    ("TextBoxesFG", "#FFFFFF"),
    ("TextBoxesBC", "#4A3341"),
    ("LabelsBC", "#211721"),
    ("LabelsFC", "#CEBECD"),
    ("LabelsTransparent", "True"),
    ("LightImages", "True"),
];

fn find(file: &mut Ini) -> &mut Section {
    let name = file.sections.iter().find(|section| section.exists("AccountsBG") || section.exists("FormsBG")).map_or("Roblox Account Manager".into(), |section| section.name.clone());
    file.section(&name)
}

pub fn load(from: Option<&Path>) -> Out<Value> {
    let _one = lock(&GATE);
    let path = from.map_or_else(paths::theme, Path::to_path_buf);
    let mut file = if path.exists() { Ini::load(&path)? } else { Ini::default() };
    let saved = find(&mut file);

    Ok(Value::Object(DEFAULTS.iter().map(|(name, fallback)| (name.to_string(), saved.get(name).filter(|value| valid(name, value)).unwrap_or(fallback).into())).collect::<Map<_, _>>()))
}

fn valid(name: &str, value: &str) -> bool {
    match DEFAULTS.iter().find(|entry| entry.0 == name).map(|entry| entry.1) {
        None => false,
        Some(color) if color.starts_with('#') => regex!("^#[0-9A-Fa-f]{6}$").is_match(value),
        Some("Flat") => ["Flat", "Popup", "Standard", "System"].contains(&value),
        Some(_) => ["true", "false"].contains(&value.trim().to_ascii_lowercase().as_str()),
    }
}

pub fn save(values: &Value) -> Out {
    let _one = lock(&GATE);
    let path = paths::theme();
    let mut file = if path.exists() { Ini::load(&path)? } else { Ini::default() };
    let section = find(&mut file);

    for (name, value) in values.as_object().into_iter().flatten() {
        let value = value.words();
        if valid(name, &value) { section.set(name, &value) }
    }

    file.save(&path)
}

pub fn reset() -> Out<Value> {
    let path = paths::theme();
    { let _one = lock(&GATE); if path.exists() { std::fs::remove_file(&path)? } }
    load(None)
}
