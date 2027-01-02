//! Checks GitHub for a newer release and replaces the app's files with it. Saved data is never part of a release.
use super::http::{self, Ask};
use super::shell::{self, Program};
use super::tools::{Json, lock, pause};
use super::setup::PROGRAM;
use super::{Fail, Out, clipping, log, packs, paths, players, problem, signature, ui};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

pub const PROJECT: &str = "https://github.com/AstolfoHarem/Caliburn-Account-Manager";
const LATEST: &str = "https://api.github.com/repos/AstolfoHarem/Caliburn-Account-Manager/releases/latest";

/// The release that was found last: its version, its file, and the address of the signature.
static PACKAGE: Mutex<Option<(String, Value, String)>> = Mutex::new(None);

const NOT_SIGNED: &str = "This update is not signed by the maker of the app, so it was not installed";

pub fn version() -> &'static str { env!("CARGO_PKG_VERSION") }

fn parts(version: &str) -> Option<Vec<u32>> {
    let parts: Vec<_> = version.split('.').map(|part| part.trim().parse().ok()).collect::<Option<_>>()?;
    (2..=4).contains(&parts.len()).then_some(parts)
}

/// The newer version, or nothing when this is the latest one.
pub fn check() -> Out<Option<Value>> {
    let reply = Ask::get(LATEST).send()?;
    if reply.status == 404 { return Ok(None) } // nothing released yet
    if !reply.ok() { return problem("GitHub could not be reached") }

    let release = reply.json();
    let assets = release["assets"].items();
    let package = assets.iter().find(|asset| asset["name"].words().ends_with(".zip")).cloned();
    *lock(&PACKAGE) = None;

    let tag = release["tag_name"].words();
    let new = parts(tag.trim_start_matches('v'));
    let (Some(package), Some(new)) = (package, new) else { return Ok(None) };
    if Some(&new) <= parts(version()).as_ref() { return Ok(None) }

    let text = new.iter().map(u32::to_string).collect::<Vec<_>>().join(".");
    let signature = format!("{}.sig", package["name"].words());
    let signature = assets.iter().find(|asset| asset["name"] == signature).map(|asset| asset["browser_download_url"].words()).unwrap_or_default();
    *lock(&PACKAGE) = Some((text.clone(), package.clone(), signature));
    Ok(Some(json!({ "version": text, "notes": release["body"].text(), "size": package["size"].whole().unwrap_or(0) })))
}

/// Downloads the release and starts it. The new version then copies itself over this one.
pub fn install() -> Out {
    if lock(&PACKAGE).is_none() && check()?.is_none() { return problem("This is already the latest version") }
    let Some((version, package, signature)) = lock(&PACKAGE).clone() else { return problem("This is already the latest version") };

    let link = package["browser_download_url"].words();
    let expected = |link: &str| link.to_lowercase().starts_with(&format!("{PROJECT}/releases/download/").to_lowercase());
    if signature.is_empty() { return problem(NOT_SIGNED) }
    if !expected(&link) || !expected(&signature) { return problem("The update has an unexpected address") }

    let folder = paths::update();
    paths::delete_folder(&folder)?;
    fs::create_dir_all(&folder)?;

    let (file, unpacked) = (folder.join("update.zip"), folder.join("files"));
    http::download(&link, &file, &|share| ui::push("progress", json!({ "name": "update", "done": share, "total": 1 })), &AtomicBool::new(false))?;

    // GitHub lists the checksum of every file.
    let digest = hash(&file)?;
    if let Some(wanted) = package["digest"].words().strip_prefix("sha256:") && wanted != digest { return problem("The download is damaged. Try again") }

    let small = paths::with(&file, ".sig");
    http::download(&signature, &small, &|_| {}, &AtomicBool::new(false))?;
    if !signature::valid(&version, &digest, &fs::read_to_string(&small).unwrap_or_default())? {
        paths::delete_folder(&folder)?;
        return problem(NOT_SIGNED);
    }

    unpack(&file, &unpacked)?;
    let Some(program) = files(&unpacked)?.into_iter().find(|file| paths::file_name(file).eq_ignore_ascii_case(PROGRAM)) else { return problem("The update does not contain the app") };

    let folder = |path: PathBuf| path.to_string_lossy().trim_end_matches('\\').to_string();
    let arguments = format!("--replace \"{}\" {} \"{}\"", folder(paths::app()), std::process::id(), folder(paths::data()));
    // The new version doesn't wait forever for this one to close, so the clips come first.
    clipping::finish();
    shell::start(&Program { file: program.to_string_lossy().into(), arguments, shell: true, folder: None }).inspect_err(|_| clipping::go_on())?;
    ui::push("exit", Value::Null);
    Ok(())
}

pub fn hash(file: &Path) -> Out<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(file)?, &mut hash)?;
    Ok(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Refuses paths that lead outside.
fn unpack(file: &Path, to: &Path) -> Out {
    let broken = |error: zip::result::ZipError| Fail::Error(error.to_string());
    let mut archive = zip::ZipArchive::new(fs::File::open(file)?).map_err(broken)?;

    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(broken)?;
        let Some(name) = entry.enclosed_name() else { return Err(Fail::Error("The update holds a path that leads outside".into())) };
        let target = to.join(name);

        if entry.is_dir() { fs::create_dir_all(target)?; continue }
        if let Some(folder) = target.parent() { fs::create_dir_all(folder)? }
        std::io::copy(&mut entry, &mut fs::File::create(target)?)?;
    }

    Ok(())
}

/// Every file in a folder and the folders inside.
fn files(folder: &Path) -> Out<Vec<PathBuf>> {
    let mut found = vec![];

    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() { found.extend(files(&entry.path())?) } else { found.push(entry.path()) }
    }

    Ok(found)
}

/// Runs inside the new version: waits for the old one to close, copies the files and starts it from there.
pub fn replace(target: &str, process: u32, data: &str) -> Out {
    players::wait_for_end(process, 20_000);
    copy_over(&paths::app(), Path::new(target))?;
    shell::start(&Program { file: Path::new(target).join(PROGRAM).to_string_lossy().into(), arguments: format!("--data \"{data}\" --updated"), shell: false, folder: Some(target.into()) })
}

pub fn copy_over(source: &Path, target: &Path) -> Out {
    if !target.join(PROGRAM).is_file() { return problem("The folder to update was not found") }

    for from in files(source)? {
        let name = from.strip_prefix(source).unwrap_or(&from);
        if packs::stays(target, name) { continue }
        let to = target.join(name);
        if let Some(folder) = to.parent() { fs::create_dir_all(folder)? }

        for attempt in 0.. {
            match fs::copy(&from, &to) {
                Err(_) if attempt < 20 => pause(300),
                done => { done?; break }
            }
        }
    }

    Ok(())
}

/// Removes the downloaded files after an update.
pub fn clean() { if let Err(error) = paths::delete_folder(&paths::update()) { log::warn(&format!("The update folder could not be removed: {error}")) } }
