//! The browsers accounts log in with.
use crate::core::{Fail, Out, accounts, log, paths, problem, settings, ui};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PWSTR};
use wire::{fail, lock, reason};

mod cef;
mod cef_helper;
mod chromium;
mod devtools;
mod firefox;
mod nopecha;
mod process;
mod proxies;
pub mod scraper;
mod webview;
mod window;
mod wire;

/// A browser the user can pick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice { pub id: String, pub name: String, pub note: String, pub ready: bool, pub extras: bool, pub path: String }

/// A place on the screen in real pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area { pub x: i32, pub y: i32, pub width: i32, pub height: i32 }

/// What a window should do once it is open.
#[derive(Clone, Debug, Default)]
pub struct Job {
    /// Cookie of the account that should be signed in.
    pub cookie: Option<String>,
    pub url: String,
    pub script: Option<String>,
    pub join_group: bool,
    /// Waits for a login and adds the account.
    pub login: bool,
    pub user: Option<String>,
    pub password: Option<String>,
    pub area: Option<Area>,
}

const BUILT_IN: &str = "builtin";
const CHROMIUM: &str = "chromium";
const CEF: &str = "cefsharp";

/// One open browser window with its own temporary profile.
trait Session: Send + Sync {
    fn uses_proxy(&self) -> bool { false }
    fn closed(&self) -> bool;
    fn go(&self, url: &str) -> Out;
    /// Runs JavaScript in the page and returns its result as text.
    fn run(&self, script: &str) -> Out<String>;
    fn set_cookie(&self, value: &str) -> Out;
    fn cookie(&self) -> Out<Option<String>>;
    fn close(&self);
    /// Waits until nothing of it is left, for the end of the app.
    fn finish(&self);
}

/// main() calls this first. True when this process was a part of CefSharp and is done.
pub fn helper(arguments: &[String]) -> bool { cef_helper::run(arguments) }

// The list

static FOUND: Mutex<Option<Vec<Choice>>> = Mutex::new(None);

/// Built-in, installed and downloadable browsers.
pub fn list(refresh: bool) -> Vec<Choice> {
    let known = if refresh { None } else { lock(&FOUND).clone() };
    let found = known.unwrap_or_else(|| { let found = installed(); *lock(&FOUND) = Some(found.clone()); found });
    let (chromium, cef) = (chromium::downloaded(), cef::ready());
    let note = |ready: bool, size: &str| if ready { "Downloaded".to_string() } else { format!("Downloads about {size} MB") };

    let mut list = vec![Choice { id: BUILT_IN.into(), name: "Built-in".into(), note: "Nothing to download".into(), ready: true, ..Default::default() }];
    list.extend(found);
    list.push(Choice { id: CHROMIUM.into(), name: "Chromium".into(), note: note(chromium.is_some(), "150"), ready: chromium.is_some(), extras: true, path: String::new() });
    list.push(Choice { id: CEF.into(), name: "CefSharp".into(), note: note(cef, "170"), ready: cef, ..Default::default() });
    list
}

pub fn current() -> Choice {
    let (mut list, wanted) = (list(false), settings::get("General", "Browser"));
    let index = list.iter().position(|browser| browser.id == wanted).unwrap_or(0);
    list.swap_remove(index)
}

fn installed() -> Vec<Choice> {
    const CLIENTS: &str = r"SOFTWARE\Clients\StartMenuInternet";
    let mut list: Vec<Choice> = vec![];

    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            for client in registry_names(hive, CLIENTS, view) {
                let key = format!(r"{CLIENTS}\{client}");
                let Some(file) = registry_text(hive, &format!(r"{key}\shell\open\command"), "", view.0).as_deref().and_then(program_in) else { continue };
                let path = Path::new(&file);
                let program = path.file_stem().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
                if !path.is_file() || program == "iexplore" || list.iter().any(|browser| browser.path.eq_ignore_ascii_case(&file)) { continue; }

                let firefox = path.with_file_name("xul.dll").is_file();
                let name = registry_text(hive, &key, "", view.0).filter(|name| !name.is_empty()).or_else(|| version_text(path, "ProductName")).unwrap_or(client);
                list.push(Choice {
                    id: format!("{}:{program}", if firefox { "firefox" } else { "installed" }),
                    name: name.replace(" Stable", "").replace(" Internet Browser", ""),
                    note: "Installed".into(),
                    ready: true,
                    extras: !firefox,
                    path: file,
                });
            }
        }
    }
    list.sort_by_key(|browser| browser.name.to_lowercase());

    // Two versions of one browser, for example Firefox and Firefox Nightly.
    let mut seen: Vec<String> = vec![];
    for browser in &mut list {
        if seen.contains(&browser.id) { browser.id = format!("{}@{}", browser.id, Path::new(&browser.path).parent().unwrap_or(Path::new("")).display()); }
        else { seen.push(browser.id.clone()); }
    }
    list
}

/// The program at the start of a command line, with or without quotes.
fn program_in(command: &str) -> Option<String> {
    let command = command.strip_prefix('"').unwrap_or(command);
    let command = command.split('"').next()?;
    let end = command.to_ascii_lowercase().find(".exe")? + 4;
    (end > 4).then(|| command[..end].to_string())
}

fn registry_names(hive: HKEY, path: &str, view: REG_SAM_FLAGS) -> Vec<String> {
    let (mut key, mut names) = (HKEY::default(), vec![]);
    unsafe {
        if RegOpenKeyExW(hive, &HSTRING::from(path), None, KEY_READ | view, &mut key) != ERROR_SUCCESS { return names; }
        for i in 0.. {
            let (mut name, mut length) = ([0u16; 256], 256);
            if RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut length, None, None, None, None) != ERROR_SUCCESS { break; }
            names.push(String::from_utf16_lossy(&name[..length as usize]));
        }
        let _ = RegCloseKey(key);
    }
    names
}

/// A text from the registry. `view` picks the 64 or 32 bit half.
fn registry_text(hive: HKEY, path: &str, name: &str, view: u32) -> Option<String> {
    let flags = RRF_RT_REG_SZ | match REG_SAM_FLAGS(view) { KEY_WOW64_64KEY => RRF_SUBKEY_WOW6464KEY, KEY_WOW64_32KEY => RRF_SUBKEY_WOW6432KEY, _ => REG_ROUTINE_FLAGS(0) };
    let (path, name, mut size) = (HSTRING::from(path), HSTRING::from(name), 0);
    unsafe {
        if RegGetValueW(hive, &path, &name, flags, None, None, Some(&mut size)) != ERROR_SUCCESS { return None; }
        let mut text = vec![0u16; size as usize / 2 + 1];
        size = text.len() as u32 * 2;
        if RegGetValueW(hive, &path, &name, flags, None, Some(text.as_mut_ptr() as _), Some(&mut size)) != ERROR_SUCCESS { return None; }
        Some(String::from_utf16_lossy(&text).trim_end_matches('\0').to_string())
    }
}

/// A text from the version page of a program.
pub fn version_text(file: &Path, name: &str) -> Option<String> {
    let file = HSTRING::from(file.as_os_str());
    unsafe {
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 { return None; }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, data.as_mut_ptr() as _).ok()?;

        let find = |path: String| {
            let (mut start, mut length) = (std::ptr::null_mut(), 0);
            VerQueryValueW(data.as_ptr() as _, &HSTRING::from(path), &mut start, &mut length).as_bool().then(|| std::slice::from_raw_parts(start as *const u16, length as usize)).filter(|text| !text.is_empty())
        };
        let language = find(r"\VarFileInfo\Translation".into()).map_or((0x409, 0x4b0), |text| (text[0], text[1]));
        find(format!(r"\StringFileInfo\{:04x}{:04x}\{name}", language.0, language.1)).map(|text| String::from_utf16_lossy(text).trim_end_matches('\0').trim().to_string())
    }
}

fn file_version(file: &Path) -> Option<String> { version_text(file, "FileVersion") }

// Downloads

static PREPARING: Mutex<()> = Mutex::new(());
static DOWNLOAD: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

fn choice(id: &str) -> Option<Choice> { list(false).into_iter().find(|browser| browser.id == id) }

/// Gets a browser ready, downloading it when needed. The window shows the progress.
pub fn prepare(id: &str) -> Out {
    let Some(browser) = choice(id) else { return problem("This browser is no longer installed") };
    if browser.ready { return Ok(()); }

    let _only = lock(&PREPARING); // one download at a time
    if choice(id).is_some_and(|browser| browser.ready) { return Ok(()); }

    let name = &browser.name;
    let stop = Arc::new(AtomicBool::new(false));
    *lock(&DOWNLOAD) = Some(stop.clone());

    let last = Mutex::new(-1.0);
    let progress = |share: f64| {
        { let mut last = lock(&last); if share - *last < 0.005 && share < 1.0 { return; } *last = share; }
        ui::push("browser", json!({ "id": id, "name": name, "share": share }));
    };
    ui::push("browser", json!({ "id": id, "name": name, "share": 0.0 }));

    let done = if id == CHROMIUM { chromium::download(&progress, &stop) } else { cef::download(&progress, &stop) };
    *lock(&DOWNLOAD) = None;

    let Err(error) = done else {
        ui::push("browser", json!({ "id": id, "name": name, "share": 1.0, "done": true }));
        return Ok(());
    };

    let stopped = matches!(error, Fail::Cancelled) || stop.load(Ordering::SeqCst);
    ui::push("browser", json!({ "id": id, "name": name, "failed": true, "stopped": stopped }));
    if stopped { return Err(Fail::Cancelled); }

    log::error(&format!("{name} could not be downloaded"), &error);
    if let Fail::Problem(_) = error { return Err(error); }
    problem(format!("{name} could not be downloaded. Check your connection or pick another browser"))
}

pub fn stop_download() { if let Some(stop) = &*lock(&DOWNLOAD) { stop.store(true, Ordering::SeqCst); } }

/// Deletes a downloaded browser and gets it again, for when it is broken.
pub fn reinstall(id: &str) -> Out {
    match id { CHROMIUM => chromium::delete()?, CEF => cef::delete()?, _ => return problem("Only downloaded browsers can be installed again") }
    prepare(id)
}

/// Where to get a browser by hand, and the folder it belongs in.
pub fn manual(id: &str) -> Value { if id == CEF { cef::manual() } else { chromium::manual() } }

/// Unpacks a zip. `place` names the file inside the folder, or nothing to leave it out.
fn unzip(file: &Path, folder: &Path, stop: &AtomicBool, place: impl Fn(&str) -> Option<String>) -> Out {
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(file).map_err(fail)?)).map_err(fail)?;
    std::fs::create_dir_all(folder).map_err(fail)?;

    for i in 0..zip.len() {
        if stop.load(Ordering::Relaxed) { return Err(Fail::Cancelled); }
        let mut entry = zip.by_index(i).map_err(fail)?;
        let name = entry.name().map_err(fail)?.replace('\\', "/");
        let Some(name) = place(&name).filter(|name| !name.ends_with('/')) else { continue };

        let inside = Path::new(&name).components().all(|part| matches!(part, std::path::Component::Normal(_))) && !name.contains(':');
        if !inside { return wire::broken("The download is not the expected file"); }
        let path = folder.join(name);
        if let Some(parent) = path.parent() { std::fs::create_dir_all(parent).map_err(fail)?; }
        std::io::copy(&mut entry, &mut std::fs::File::create(path).map_err(fail)?).map_err(fail)?;
    }
    Ok(())
}

/// The real address of a service. Tests replace it with a server on this PC.
fn address(real: &str) -> String {
    #[cfg(test)]
    if let Some(other) = checks::other(real) { return other; }
    real.into()
}

/// Tests open browsers without a window.
fn headless() -> bool {
    #[cfg(test)]
    if checks::other("headless").is_some() { return true; }
    false
}

// BrowserConfig.json

#[derive(Default, Debug, PartialEq)]
struct Config { actions: Vec<(String, String)>, before: Vec<String>, after: Vec<String>, arguments: Vec<String> }

impl Config {
    fn load() -> Config {
        let Ok(text) = std::fs::read_to_string(paths::browser_config()) else { return Config::default() };
        let data: Value = match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
            Ok(data) => data,
            Err(error) => { log::warn(&format!("BrowserConfig.json could not be read: {error}")); return Config::default(); }
        };

        let find = |name: &str| data.as_object().and_then(|all| all.iter().find(|(key, _)| key.eq_ignore_ascii_case(name))).map(|(_, value)| value);
        let texts = |name: &str| find(name).and_then(Value::as_array).into_iter().flatten().filter_map(|value| value.as_str().map(str::to_string)).collect();
        Config {
            actions: find("PreNavigateActions").and_then(Value::as_object).into_iter().flatten().filter_map(|(url, script)| Some((url.clone(), script.as_str()?.to_string()))).collect(),
            before: texts("PreNavigateScripts"),
            after: texts("PostNavigateScripts"),
            arguments: texts("CustomArguments"),
        }
    }
}

fn is_address(text: &str) -> bool { text.split_once("://").is_some_and(|(scheme, rest)| !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) && !rest.is_empty() && !rest.contains(char::is_whitespace)) }

// Windows

/// Places windows next to each other, across all screens.
pub fn grid(width: i32, height: i32) -> Vec<Area> { grid_on(window::screens(), width, height) }

fn grid_on(screen: Area, width: i32, height: i32) -> Vec<Area> {
    let mut areas = vec![];
    if width > 0 && height > 0 {
        for x in (0..).map(|i| i * width).take_while(|x| x + width / 2 < screen.width) {
            for y in (0..).map(|i| i * height).take_while(|y| y + height / 2 < screen.height) { areas.push(Area { x: screen.x + x, y: screen.y + y, width, height }); }
        }
    }
    if areas.is_empty() { areas.push(Area { x: screen.x, y: screen.y, width, height }); }
    areas
}

/// Every window that is open, so the end of the app can close them.
static OPEN: Mutex<Vec<Arc<dyn Session>>> = Mutex::new(vec![]);

fn create(browser: &Choice, area: Area) -> Out<Arc<dyn Session>> {
    let path = Some(&browser.path).filter(|path| !path.is_empty()).map(PathBuf::from);
    Ok(match browser.id.as_str() {
        BUILT_IN => Arc::new(webview::WebView::open(area)?),
        CEF => Arc::new(cef::Cef::open(area)?),
        id if id.starts_with("firefox:") => Arc::new(firefox::Firefox::open(&browser.path, area)?),
        _ => Arc::new(chromium::Chromium::open(path, area)?),
    })
}

/// Opens a window and does its job.
/// Returns when the job is done, for a login with the username when an account was added, or nothing when the window was closed.
pub fn open(job: Job) -> Out<Option<String>> {
    let browser = current();
    prepare(&browser.id)?;

    let mut session = None;
    let result = create(&browser, job.area.unwrap_or_else(window::middle)).and_then(|opened| {
        { let mut open = lock(&OPEN); open.retain(|session| !session.closed()); open.push(opened.clone()); }
        work(&**session.insert(opened), &job)
    });

    match result {
        Err(Fail::Cancelled) if session.is_none() => Ok(None), // the user closed it while it was loading
        Err(Fail::Error(_)) if session.as_ref().is_some_and(|session| session.closed()) => Ok(None),
        Err(Fail::Error(text)) => {
            log::error(&format!("{} failed", browser.name), &Fail::Error(text));
            if let Some(session) = session { session.close(); }
            ui::push("browser", json!({ "id": browser.id, "name": browser.name, "broken": true }));
            problem(format!("{} could not be opened", browser.name))
        }
        other => other,
    }
}

fn work(session: &dyn Session, job: &Job) -> Out<Option<String>> {
    let config = Config::load();
    for (url, script) in config.actions.iter().filter(|(url, _)| is_address(url)) {
        session.go(url)?;
        session.run(script)?;
    }
    for script in &config.before { session.run(script)?; }

    if let Some(cookie) = &job.cookie { session.set_cookie(cookie)?; }

    session.go(if job.url.is_empty() { "https://www.roblox.com/home" } else { &job.url })?;
    if let Some(script) = job.script.as_deref().filter(|script| !script.trim().is_empty()) { session.run(script)?; }
    if job.join_group { click(session, "#group-join-button", 12)?; }

    for script in &config.after { session.run(script)?; }
    if job.login { wait_for_login(session, job) } else { Ok(None) }
}

fn quote(text: &str) -> String { Value::from(text).to_string() }

fn click(session: &dyn Session, selector: &str, seconds: u32) -> Out<bool> {
    let script = format!("(()=>{{const e=document.querySelector({});if(!e||e.disabled)return'';e.click();return'1'}})()", quote(selector));
    repeat(session, &script, seconds * 4)
}

/// Types the way a page with React expects it.
fn fill(session: &dyn Session, selector: &str, value: &str) -> Out<bool> {
    let script = format!("(()=>{{const e=document.querySelector({});if(!e)return'';e.focus();Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(e,{});e.dispatchEvent(new Event('input',{{bubbles:true}}));e.dispatchEvent(new Event('change',{{bubbles:true}}));return'1'}})()", quote(selector), quote(value));
    repeat(session, &script, 40)
}

/// Runs a script four times a second until it says that it worked.
fn repeat(session: &dyn Session, script: &str, times: u32) -> Out<bool> {
    for _ in 0..times {
        if session.closed() { break; }
        if session.run(script)? == "1" { return Ok(true); }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(false)
}

fn wait_for_login(session: &dyn Session, job: &Job) -> Out<Option<String>> {
    let given = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    let mut password = given(&job.password);
    if let Some(user) = given(&job.user) && fill(session, "#login-username", &user)? && let Some(password) = &password && fill(session, "#login-password", password)? {
        click(session, "#login-button", 5)?;
    }

    let mut refused = None;
    while !session.closed() {
        std::thread::sleep(Duration::from_millis(500));

        match look(session, &mut password, &mut refused) {
            Ok(None) => {}
            Ok(user) => { session.close(); return Ok(user); }
            Err(Fail::Problem(text)) => { ui::bad(&text); std::thread::sleep(Duration::from_secs(3)); }
            Err(_) if session.closed() => break,
            Err(error) => log::warn(&format!("Waiting for a login: {}", reason(&error))), // the page was changing
        }
    }
    Ok(None)
}

/// Looks once whether somebody is signed in now.
fn look(session: &dyn Session, password: &mut Option<String>, refused: &mut Option<String>) -> Out<Option<String>> {
    if settings::on("General", "SavePasswords") {
        let typed = session.run("(document.querySelector('#login-password')||document.querySelector('#signup-password')||{}).value||''")?;
        if !typed.is_empty() { *password = Some(typed); }
    }

    let Some(cookie) = session.cookie()?.filter(|cookie| cookie.starts_with("_|WARNING") && Some(cookie) != refused.as_ref()) else { return Ok(None) };

    // With a proxy the page itself says who this is, so the login is only ever used from one address.
    let json = if session.uses_proxy() { Some(session.run("fetch('https://users.roblox.com/v1/users/authenticated',{credentials:'include'}).then(r=>r.text())")?) } else { None };
    if json.as_ref().is_some_and(|json| json.trim().is_empty()) { return Ok(None); } // no answer yet, and nobody else may ask

    let user = add(&cookie, password.as_deref(), json.as_deref())?;
    if user.is_none() { *refused = Some(cookie); }
    Ok(user)
}

fn add(cookie: &str, password: Option<&str>, json: Option<&str>) -> Out<Option<String>> {
    #[cfg(test)]
    if let Some(answer) = checks::add(cookie, password, json) { return answer; }
    accounts::add(cookie, password, json)
}

/// Closes everything that is still open. The app calls it when it ends.
pub fn shutdown() {
    stop_download();
    let open = std::mem::take(&mut *lock(&OPEN));
    std::thread::scope(|scope| for session in &open { scope.spawn(|| { session.close(); session.finish(); }); });
}

#[cfg(test)]
mod checks;
