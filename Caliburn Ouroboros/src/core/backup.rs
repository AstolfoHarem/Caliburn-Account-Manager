//! One file with everything the app saves, locked with a password. It opens on any PC.
use super::tools::{Json, pretty};
use super::{Fail, Out, accounts, client_settings, cryptography, game_store, history, log, paths, places, playtime, problem, settings, shell, theme};
use serde_json::{Value, json};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;

const HEADER: &[u8; 32] = b"Caliburn Account Manager backup1";
/// No real backup is as big. A made-up file could unpack to anything.
const LIMIT: u64 = 1024 * 1024 * 1024;
/// These belong to one PC.
const LOCAL: [(&str, &str); 8] = [("General", "SettingsFrom"), ("General", "CustomClientSettings"), ("General", "FpsBefore"), ("General", "FpsWritten"), ("Interface", "Bounds"), ("Interface", "PillPosition"), ("Performance", "Muted"), ("Performance", "Saving")];

fn broken<T>(_: T) -> Fail { Fail::Problem("This backup is damaged".into()) }

/// Lets the user pick a place and writes the file. Returns its name.
pub fn save(password: &str) -> Out<String> {
    accounts::check_password(password)?;
    if !accounts::ready() { return problem("Open the accounts first") }
    let name = format!("Caliburn backup {}.caliburn", chrono::Local::now().format("%Y-%m-%d"));
    let file = shell::pick_new("Save backup", &name, "caliburn", &[("Caliburn backup (*.caliburn)", "*.caliburn")])?;
    write(&file, password)?;
    Ok(paths::file_name(&file))
}

pub fn write(file: &Path, password: &str) -> Out {
    let all = pack().map_err(|error| Fail::Error(format!("The backup could not be packed: {error}")))?;
    let locked = [HEADER.as_slice(), &cryptography::seal(&all, &cryptography::hash(password))?].concat();
    paths::write_safely(file, &locked)
}

fn pack() -> Out<Vec<u8>> {
    let failed = |error: zip::result::ZipError| Fail::Error(error.to_string());
    let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
    let options = zip::write::SimpleFileOptions::default();
    let mut add = |name: &str, data: &[u8]| -> Out { zip.start_file(name, options).map_err(failed)?; Ok(zip.write_all(data)?) };

    let places = places::saved();
    for (name, value) in [("accounts.json", accounts::saved()), ("favorites.json", places.0), ("recent.json", places.1), ("games.json", game_store::view()), ("history.json", history::view()), ("playtime.json", playtime::saved()), ("settings.json", settings::all()), ("theme.json", theme::load(None)?)] { add(name, pretty(&value).as_bytes())? }
    if paths::proxies().is_file() { add("proxies.txt", &fs::read(paths::proxies())?)? }
    if !settings::get("General", "CustomClientSettings").is_empty() && paths::client_settings().is_file() { add("client.json", &fs::read(paths::client_settings())?)? }

    for photo in game_store::used_photos() {
        let Some(path) = super::pictures::photo(&photo) else { continue };
        add(&format!("photos/{photo}"), &fs::read(path)?)?
    }
    Ok(zip.finish().map_err(failed)?.into_inner())
}

/// Puts everything from a backup next to what is here. Nothing that is here gets lost.
pub fn restore(file: &Path, password: &str, with_settings: bool) -> Out<Value> {
    if accounts::status() == accounts::State::Locked { return problem("Unlock the accounts first") }
    let Ok(data) = fs::read(file) else { return problem("The backup could not be opened") };
    let Some(locked) = data.strip_prefix(HEADER) else { return problem("This is not a Caliburn backup") };
    let Some(all) = cryptography::unseal(locked, &cryptography::hash(password))? else { return problem("Wrong password, or the file is damaged") };

    let mut zip = zip::ZipArchive::new(Cursor::new(all)).map_err(broken)?;
    let mut left = LIMIT;
    let mut take = |name: &str| -> Out<Option<Vec<u8>>> {
        let Ok(entry) = zip.by_name(name) else { return Ok(None) };
        let mut data = vec![];
        entry.take(left).read_to_end(&mut data)?;
        left -= data.len() as u64;
        Ok(Some(data))
    };
    let mut read = |name: &str| -> Out<Value> { take(name)?.map_or(Ok(Value::Null), |data| serde_json::from_slice(&data).map_err(broken)) };

    // Everything is read before the first change, so a damaged file changes nothing.
    let (saved, favorites, recent, games, past) = (read("accounts.json")?, read("favorites.json")?, read("recent.json")?, read("games.json")?, read("history.json")?);
    let (values, colors, played) = (read("settings.json")?, read("theme.json")?, read("playtime.json")?);
    if !saved.is_array() { return Err(broken(())) }

    // The names and colors of tags are kept in the settings, but belong to the accounts.
    let own = |name: &str| values["General"][name].text().and_then(|text| serde_json::from_str::<Value>(&text).ok()).unwrap_or_default();
    accounts::bring_names(own("Groups").items(), own("Tags").items());

    let (added, updated) = accounts::merge(accounts::parse_value(&saved)?)?;
    let games_added = places::merge(&favorites, &recent)?;
    playtime::merge(&played);
    let photos = game_store::merge(&games);
    for name in photos { if let Some(data) = take(&format!("photos/{name}"))? { game_store::restore_photo(&name, &data)? } }
    history::merge(past.items());
    playtime::merged();

    if with_settings {
        for (section, names) in values.as_object().into_iter().flatten() {
            for (name, value) in names.as_object().into_iter().flatten() {
                let place = (section.as_str(), name.as_str());
                if !settings::known(section, name) || LOCAL.contains(&place) || matches!(place, ("General", "Groups" | "Tags")) { continue }
                settings::change(section, name, &value.words())?
            }
        }
        if colors.is_object() { theme::save(&colors)? }
        if let Some(proxies) = take("proxies.txt")? { paths::write_safely(&paths::proxies(), &proxies)? }
        if let Some(client) = take("client.json")? { paths::write_safely(&paths::client_settings(), &client)?; client_settings::use_file(Some(&paths::client_settings()))? }
    }

    log::info(&format!("Backup restored: {added} accounts added, {updated} updated"));
    Ok(json!({ "added": added, "updated": updated, "games": games_added, "store": game_store::view(), "settings": settings::all(), "theme": theme::load(None)? }))
}
