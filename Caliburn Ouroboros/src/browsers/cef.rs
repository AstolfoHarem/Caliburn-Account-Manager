//! "CefSharp": the Chromium Embedded Framework. Its files are downloaded from nuget.org when someone picks it. Without .NET there is no
//! CefSharp around it: this app starts itself again as a small helper (`cef_helper.rs`), one for every window, and talks to it through a pipe.
use super::devtools::Page;
use super::process::{self, Running};
use super::wire::{Wire, broken, fail, lock, reason};
use super::{Area, Session, address};
use crate::core::{Fail, Out, http, log, paths, problem};
use serde_json::{Value, json};
use sha2::Digest;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

// Files

pub const NUGET: &str = "https://api.nuget.org/v3-flatcontainer";
const NAME: &str = "chromiumembeddedframework.runtime.win-x64";
pub const VERSION: &str = "158.0.7";
pub const HASH: &str = "49fa6a4aab2520876c5c6de5b87b5af7f5e1eb0cc43b3cf75210a5491488e212";
const FOLDERS: [&str; 2] = ["CEF/win-x64/", "runtimes/win-x64/native/"];

pub fn folder() -> PathBuf { paths::browsers().join("CefSharp") }

/// True when the files are there in the version this app was made for.
pub fn ready() -> bool { complete(&folder()) }
fn complete(folder: &Path) -> bool {
    let file = folder.join("libcef.dll");
    ["icudtl.dat", "resources.pak", "locales/en-US.pak"].iter().all(|name| folder.join(name).is_file()) && super::file_version(&file).is_some_and(|version| version == VERSION || version.starts_with(&format!("{VERSION}.")) || version.starts_with(&format!("{VERSION}+")))
}

fn link() -> String { format!("{}/{NAME}/{VERSION}/{NAME}.{VERSION}.nupkg", address(NUGET)) }

pub fn download(progress: &(dyn Fn(f64) + Sync), stop: &AtomicBool) -> Out {
    let (file, unpacked) = (paths::browsers().join("cefsharp.zip"), paths::browsers().join("CefSharp.new"));
    std::fs::create_dir_all(paths::browsers()).map_err(fail)?;

    let work = || -> Out {
        paths::delete_folder(&unpacked)?;
        http::download(&link(), &file, &|share| progress(share * 0.98), stop)?;
        if hash(&file)? != expected() { return broken("The download is not the expected file"); }
        super::unzip(&file, &unpacked, stop, wanted)?;
        delete()?;
        std::fs::rename(&unpacked, folder()).map_err(fail)
    };
    let done = work();
    let _ = std::fs::remove_file(&file);
    let _ = paths::delete_folder(&unpacked);
    done?;

    if !ready() { return broken("The CefSharp files are incomplete"); }
    Ok(())
}

/// Tests use a small package of their own.
fn expected() -> String {
    #[cfg(test)]
    if let Some(hash) = super::checks::other("hash") { return hash; }
    HASH.into()
}

fn hash(file: &Path) -> Out<String> {
    let (mut file, mut sum, mut part) = (std::fs::File::open(file).map_err(fail)?, sha2::Sha256::new(), vec![0; 1 << 20]);
    loop {
        let read = file.read(&mut part).map_err(fail)?;
        if read == 0 { return Ok(sum.finalize().iter().map(|byte| format!("{byte:02x}")).collect()); }
        sum.update(&part[..read]);
    }
}

/// Where a file of the package belongs, if it is needed.
fn wanted(name: &str) -> Option<String> {
    let folder = FOLDERS.iter().find(|folder| name.get(..folder.len()).is_some_and(|start| start.eq_ignore_ascii_case(folder)))?;
    let rest = &name[folder.len()..];
    (!rest.is_empty() && !rest.ends_with(".pdb") && !rest.ends_with(".xml")).then(|| rest.to_string())
}

pub fn delete() -> Out {
    match paths::delete_folder(&folder()) { Err(Fail::Error(_)) => problem("CefSharp is in use. Restart the app and try again"), done => done }
}

pub fn manual() -> Value { json!({ "name": "CefSharp", "link": link(), "inside": "CEF/win-x64", "folder": folder() }) }

// Window

/// The file that is started as the helper: this app itself.
fn program() -> Out<PathBuf> {
    #[cfg(test)]
    if let Some(file) = super::checks::other("helper") { return Ok(file.into()); }
    std::env::current_exe().map_err(fail)
}

pub struct Cef { page: Arc<Page>, running: Arc<Running> }

impl Cef {
    pub fn open(area: Area) -> Out<Cef> {
        static TIDY: std::sync::Once = std::sync::Once::new();
        TIDY.call_once(tidy); // before the first folder of this run is made

        // Every window has an engine of its own, and those must not share a folder.
        let profile = paths::browsers().join("CefSharpCache").join(process::unique());
        std::fs::create_dir_all(&profile).map_err(fail)?;

        let mut child = std::process::Command::new(program()?).arg(super::cef_helper::SWITCH).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(fail)?;
        let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else { return broken("no pipe") };
        let running = Running::adopt(&child, profile.clone());

        let start = json!({ "folder": folder(), "cache": profile, "x": area.x, "y": area.y, "width": area.width, "height": area.height });
        let sent = writeln!(input, "{start}").and_then(|_| input.flush());

        let (sender, ready) = channel();
        // The page has the connection, so the connection must not keep the page: both would stay in memory after every login.
        let page: Arc<Mutex<Weak<Page>>> = Arc::default();
        let input = Mutex::new(input);
        let hearing = (page.clone(), Mutex::new(sender));
        let wire = Wire::new(move |text| { let mut input = lock(&input); writeln!(input, "{text}").and_then(|_| input.flush()).is_ok() }, move |_, event| hear(event, &hearing.0, &hearing.1));

        let (listening, ending) = (wire.clone(), running.clone());
        std::thread::spawn(move || {
            for line in BufReader::with_capacity(1 << 16, output).lines() { match line { Ok(line) => listening.receive(&line), Err(_) => break } }
            listening.end();
            ending.clean(Duration::from_secs(10));
        });
        sent.map_err(fail)?;

        match ready.recv_timeout(Duration::from_secs(60)) {
            Ok(result) => result?,
            Err(RecvTimeoutError::Disconnected) => return broken("it closed right after its start"),
            Err(_) => { running.clean(Duration::ZERO); return broken("it did not start in time"); }
        }

        let opened = Arc::new(Page::new(wire, None));
        *lock(&page) = Arc::downgrade(&opened);
        opened.start()?;
        Ok(Cef { page: opened, running })
    }
}

/// The helper adds three events of its own to those of the page.
fn hear(event: &Value, page: &Mutex<Weak<Page>>, ready: &Mutex<Sender<Out>>) {
    let current = lock(page).upgrade();
    match event["method"].as_str().unwrap_or_default() {
        "helper.ready" => { let _ = lock(ready).send(Ok(())); }
        "helper.failed" => { let _ = lock(ready).send(broken(event["params"]["text"].as_str().unwrap_or_default())); }
        "helper.closed" => { match current { Some(page) => page.close(), None => { let _ = lock(ready).send(Err(Fail::Cancelled)); } } } // the user closed the window
        _ => if let Some(page) = current { page.hear(event) },
    }
}

impl Session for Cef {
    fn closed(&self) -> bool { self.page.closed() }
    fn go(&self, url: &str) -> Out { self.page.go(url, None, "load", 60) }
    fn run(&self, script: &str) -> Out<String> { self.page.run(script, 30) }
    fn set_cookie(&self, value: &str) -> Out { self.page.set_cookie(value) }
    fn cookie(&self) -> Out<Option<String>> { self.page.cookie() }

    fn close(&self) {
        if let Err(error) = self.page.ask("helper.close", json!({}), 10) && !self.page.closed() { log::warn(&format!("CefSharp: {}", reason(&error))); }
        self.page.close();
    }

    fn finish(&self) { self.page.wire.tell(None, "helper.end", json!({})); self.running.clean(Duration::from_secs(3)); }
}

/// Removes what earlier runs left behind, for example after a crash. A folder that is still in use stays.
fn tidy() {
    let Ok(entries) = std::fs::read_dir(paths::browsers().join("CefSharpCache")) else { return };
    for entry in entries.flatten() {
        let (folder, old) = (entry.path(), entry.path().with_extension("old"));
        if folder == old || std::fs::rename(&folder, &old).is_ok() { let _ = paths::delete_folder(&old); }
    }
}
