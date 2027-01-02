//! Add-ons are small programs that add something to the app. They are only there when somebody installed them.
//! They are signed like an update, and one that was changed afterwards does not start.
use super::tools::{lock, pause};
use super::{Fail, Out, clipping, editor, http, log, paths, problem, signature, ui, updater};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::sync::atomic::AtomicBool;

pub const FOLDER: &str = "Add Ons";
const CLIPPING: &str = "Caliburn Clipping";
/// The recorder, its signature, and the version that was signed.
pub const FILES: [&str; 3] = ["Caliburn-Clipping.exe", "Caliburn-Clipping.exe.sig", "version.txt"];
/// Inside of `FOLDER`: where they are, where they wait while they are loaded, and where the one before is until the new one is in its place.
pub const PLACES: [&str; 3] = ["Clipping", "New", "Old"];
const PROGRAM: &str = "Caliburn-Clipping.exe";

static THERE: Mutex<Option<bool>> = Mutex::new(None);
/// Held while something is installed or removed.
static ONE: Mutex<()> = Mutex::new(());

fn folder() -> PathBuf { paths::inside(FOLDER).join("Clipping") }

/// Whether the clip recorder is installed. Only looked up once, because it is asked for every second.
pub fn clipping() -> bool { *lock(&THERE).get_or_insert_with(|| folder().join(PROGRAM).is_file()) }

pub fn view() -> Value { json!({ "clipping": clipping(), "trouble": clipping::trouble() }) }
pub fn tell() { ui::push("addons", view()) }

/// For trying it out before it is released: a recorder next to the program is taken without a signature. Not part of a release.
#[cfg(any(debug_assertions, feature = "checks"))]
fn own() -> Option<PathBuf> { Some(paths::app().join(PROGRAM)).filter(|file| file.is_file()) }
#[cfg(not(any(debug_assertions, feature = "checks")))]
fn own() -> Option<PathBuf> { None }

/// The recorder, ready to be started.
pub fn program() -> Out<PathBuf> {
    if !clipping() || !signed(&folder())? { return problem("Install Caliburn Clipping again") }
    Ok(folder().join(PROGRAM))
}

fn signed(folder: &Path) -> Out<bool> {
    if own().is_some() { return Ok(true) }
    let text = |name: &str| fs::read_to_string(folder.join(name)).unwrap_or_default();
    signature::valid_for(CLIPPING, text("version.txt").trim(), &updater::hash(&folder.join(PROGRAM))?, &text(&format!("{PROGRAM}.sig")))
}

pub fn install() -> Out {
    let Some(_one) = alone() else { return problem("It is being installed already") };
    let [_, new, old] = PLACES.map(|place| paths::inside(FOLDER).join(place));
    paths::delete_folder(&new)?;
    fs::create_dir_all(&new)?;

    let done = load(&new).and_then(|_| {
        // Until the new one is there nothing may start the old one again.
        *lock(&THERE) = Some(false);
        clipping::stop();
        put(&new, &old)
    });
    if done.is_err() { let _ = paths::delete_folder(&new); let _ = fs::remove_dir(paths::inside(FOLDER)); }
    *lock(&THERE) = None;
    clipping::again();
    tell();
    done
}

/// Nothing when something is being installed or removed already.
fn alone() -> Option<MutexGuard<'static, ()>> { match ONE.try_lock() { Ok(one) => Some(one), Err(TryLockError::Poisoned(one)) => Some(one.into_inner()), Err(TryLockError::WouldBlock) => None } }

/// Puts the new one into its place. When that doesn't work the one before comes back.
fn put(new: &Path, old: &Path) -> Out {
    // A virus scanner can hold a new file for a moment.
    let moved = |from: &Path, to: &Path| { let mut done = fs::rename(from, to); for _ in 0..if cfg!(test) { 3 } else { 60 } { if done.is_ok() { break } pause(150); done = fs::rename(from, to) } done };
    paths::delete_folder(old)?;
    if folder().exists() { moved(&folder(), old)? }
    if let Err(error) = moved(new, &folder()) { if old.exists() { moved(old, &folder())? } return Err(error.into()) }
    if let Err(error) = paths::delete_folder(old) { log::warn(&format!("{CLIPPING}: {error}")) }
    Ok(())
}

fn load(to: &Path) -> Out {
    let file = to.join(PROGRAM);
    if let Some(own) = own() { fs::copy(own, &file)?; return Ok(()) }

    let (link, never) = (format!("{}/releases/download/v{}/{PROGRAM}", updater::PROJECT, updater::version()), AtomicBool::new(false));
    let failed = |error: Fail| { log::error(CLIPPING, &error); Fail::Problem("The download did not work. Try again later".into()) };
    http::download(&link, &file, &|share| ui::push("progress", json!({ "name": "clipping", "done": share, "total": 1 })), &never).map_err(failed)?;
    http::download(&format!("{link}.sig"), &paths::with(&file, ".sig"), &|_| {}, &never).map_err(failed)?;
    fs::write(to.join("version.txt"), updater::version())?;
    if !signed(to)? { return problem("This add-on is not signed by the maker of the app, so it was not installed") }
    Ok(())
}

/// The clips and the settings stay.
pub fn uninstall() -> Out {
    let Some(_one) = alone() else { return problem("It is being installed already") };
    *lock(&THERE) = Some(false);
    clipping::stop();
    let mut done = Ok(());
    for _ in 0..20 { done = paths::delete_folder(&folder()); if done.is_ok() { break } pause(150) }
    let _ = fs::remove_dir(paths::inside(FOLDER));
    clipping::tidy(&paths::clips());
    *lock(&THERE) = None;
    tell();
    done.map_err(|error| { log::error(CLIPPING, &error); Fail::Problem("The add-on is still in use. Try again".into()) })
}

/// The app and its add-ons always have the same version. Without internet the old one goes on working.
pub fn refresh() {
    // The app ended just when the new one was put into its place.
    let old = paths::inside(FOLDER).join(PLACES[2]);
    if !clipping() && old.join(PROGRAM).is_file() && let Some(_one) = alone() && fs::rename(&old, folder()).is_ok() { *lock(&THERE) = None; tell() }
    if !clipping() { return }
    let same = match own() { Some(own) => updater::hash(&own).ok() == updater::hash(&folder().join(PROGRAM)).ok(), None => fs::read_to_string(folder().join("version.txt")).is_ok_and(|version| version.trim() == updater::version()) };
    if same { return }
    // Nobody wants to lose what they are editing.
    while editor::open() { if clipping::closing() { return } pause(1000) }
    if let Err(error) = install() { log::warn(&format!("{CLIPPING} was not updated: {error}")) }
}
