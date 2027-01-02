//! Pictures for the window: faces and game icons from Roblox, and the photos of the game storage.
use super::tools::lock;
use super::{Out, http, paths, problem};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// How much stays in memory.
const ROOM: usize = 32 * 1024 * 1024;
const LARGEST: usize = 10 * 1024 * 1024;

/// The newest one is at the end.
static KEPT: Mutex<Vec<(String, Arc<Vec<u8>>)>> = Mutex::new(Vec::new());

/// The icon of a program.
pub fn icon(file: &str) -> Out<Vec<u8>> {
    if file != super::clips::ROBLOX { return super::shell::picture(std::path::Path::new(file), 64, 64, true) }
    let Some(folder) = super::client_settings::roblox_folder(None) else { return problem("Roblox was not found") };
    super::shell::picture(&folder.join("RobloxPlayerBeta.exe"), 64, 64, true)
}

/// The bytes of a picture: a link to rbxcdn.com, photos.example/name for a stored photo, clip:name for a saved clip, or program:file for the icon of a program (program:roblox for the installed Roblox). Everything else is refused.
pub fn load(url: &str) -> Out<Vec<u8>> {
    if let Some(name) = url.strip_prefix("clip:") { return super::clips::cover(name) }
    if let Some(file) = url.strip_prefix("program:") { return icon(file) }
    let photo = url.strip_prefix("https://").unwrap_or(url).strip_prefix("photos.example/");
    if let Some(name) = photo { return match self::photo(name) { Some(file) => Ok(std::fs::read(file)?), None => problem("This picture is gone") } }

    if !allowed(url) { return problem("Pictures only come from Roblox") }

    {
        let mut kept = lock(&KEPT);
        if let Some(index) = kept.iter().position(|picture| picture.0 == url) {
            let picture = kept.remove(index);
            let bytes = picture.1.to_vec();
            kept.push(picture);
            return Ok(bytes);
        }
    }

    let bytes = http::bytes(url)?;
    if bytes.is_empty() || bytes.len() > LARGEST { return problem("This picture can't be shown") }

    let mut kept = lock(&KEPT);
    if !kept.iter().any(|picture| picture.0 == url) { kept.push((url.into(), Arc::new(bytes.clone()))) }
    let mut size: usize = kept.iter().map(|picture| picture.1.len()).sum();
    while size > ROOM { size -= kept.remove(0).1.len() }
    Ok(bytes)
}

/// Only https and only the host Roblox serves pictures from.
fn allowed(url: &str) -> bool {
    let host = http::host(url).filter(|(scheme, _)| scheme == "https").map(|(_, host)| host.to_ascii_lowercase());
    host.is_some_and(|host| host == "rbxcdn.com" || host.ends_with(".rbxcdn.com")) && !url.contains('@')
}

/// The file of a stored photo. The name can't lead out of its folder.
pub fn photo(name: &str) -> Option<PathBuf> {
    let plain = !name.is_empty() && !name.contains(['/', '\\', ':', '%', '?', '*', '"', '<', '>', '|', '\0']) && !name.contains("..") && !name.ends_with(['.', ' ']);
    if !plain { return None }
    Some(paths::photos().join(name)).filter(|file| file.is_file())
}
