//! The downloaded Chromium, or an installed browser built on it, in a temporary profile. Driven through DevTools.
use super::devtools::Page;
use super::process::{self, Running};
use super::proxies::{self, Relay};
use super::wire::{Wire, broken, connect, fail, lock};
use super::{Area, Config, Session, address, headless, nopecha};
use crate::core::{Fail, Out, http, paths, settings};
use serde_json::{Value, json};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

// Download

pub const SNAPSHOTS: &str = "https://storage.googleapis.com/chromium-browser-snapshots/Win_x64";
const FALLBACK: &str = "1069273";

fn folder() -> PathBuf { paths::browsers().join("Chromium") }
fn link(revision: &str) -> String { format!("{}/{revision}/chrome-win.zip", address(SNAPSHOTS)) }

/// The chrome.exe of the downloaded browser.
pub fn downloaded() -> Option<PathBuf> {
    fn find(folder: &Path, depth: u32) -> Option<PathBuf> {
        let file = folder.join("chrome.exe");
        if file.is_file() { return Some(file); }
        if depth == 0 { return None; }
        std::fs::read_dir(folder).ok()?.flatten().filter(|entry| entry.path().is_dir()).find_map(|entry| find(&entry.path(), depth - 1))
    }
    find(&folder(), 4)
}

pub fn delete() -> Out {
    match paths::delete_folder(&folder()) { Err(Fail::Error(_)) => crate::core::problem("Chromium is in use. Close its windows and try again"), done => done }
}

pub fn download(progress: &(dyn Fn(f64) + Sync), stop: &AtomicBool) -> Out {
    let latest = http::get(&format!("{}/LAST_CHANGE", address(SNAPSHOTS))).map(|text| text.trim().to_string()).unwrap_or_default();
    let revision = if !latest.is_empty() && latest.bytes().all(|byte| byte.is_ascii_digit()) { latest } else { FALLBACK.into() };

    std::fs::create_dir_all(paths::browsers()).map_err(fail)?;
    let (file, unpacked) = (paths::browsers().join("chromium.zip"), paths::browsers().join("Chromium.new"));

    let work = || -> Out {
        http::download(&link(&revision), &file, progress, stop)?;
        paths::delete_folder(&unpacked)?;
        super::unzip(&file, &unpacked, stop, |name| Some(name.to_string()))?;
        delete()?;
        std::fs::rename(&unpacked, folder()).map_err(fail)
    };
    let done = work();
    let _ = std::fs::remove_file(&file);
    let _ = paths::delete_folder(&unpacked);
    done?;

    if downloaded().is_none() { return broken("chrome.exe is not in the download"); }
    Ok(())
}

pub fn manual() -> Value { json!({ "name": "Chromium", "link": link(FALLBACK), "inside": "chrome-win", "folder": folder() }) }

// Stealth: the same steps as the plugin of the C# version

const SCRIPTS: &str = include_str!("stealth.js");

/// Tells pages about a normal Chrome instead of one that is controlled.
fn user_agent(agent: &str, product: &str) -> Value {
    let agent = agent.replace("HeadlessChrome/", "Chrome/");
    let version_in = |text: &str| -> String { text.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect() };
    let version = match agent.split_once("Chrome/") { Some((_, rest)) => version_in(rest), None => version_in(product.split_once('/').map_or("", |parts| parts.1)) };
    let platform = ["Mac OS X", "Android", "Linux"].into_iter().find(|name| agent.contains(name)).unwrap_or("Windows");
    let system = agent.split_once("Windows ").and_then(|(_, rest)| rest.split_once(';')).map_or("", |(text, _)| text.trim_start_matches(|c: char| !c.is_ascii_digit()));
    let mobile = agent.contains("Android");

    // The order of the three brands and the look of the made-up one depend on the version, like in Chrome.
    let major: usize = version.split('.').next().and_then(|text| text.parse().ok()).unwrap_or(0);
    let order = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]][major % 6];
    let signs = [" ", " ", ";"];
    let mut brands = [Value::Null, Value::Null, Value::Null];
    brands[order[0]] = json!({ "brand": format!("{}Not{}A{}Brand", signs[order[0]], signs[order[1]], signs[order[2]]), "version": "99" });
    brands[order[1]] = json!({ "brand": "Chromium", "version": major.to_string() });
    brands[order[2]] = json!({ "brand": "Google Chrome", "version": major.to_string() });

    json!({ "userAgent": agent, "platform": platform, "acceptLanguage": "en-US, en", "userAgentMetadata": {
        "brands": brands, "fullVersion": version, "platform": platform, "platformVersion": system, "architecture": if mobile { "" } else { "x86" }, "model": "", "mobile": mobile } })
}

// Window

/// The start arguments Puppeteer uses.
const ARGUMENTS: &[&str] = &[
    "--allow-pre-commit-input", "--disable-background-networking", "--disable-background-timer-throttling", "--disable-backgrounding-occluded-windows", "--disable-breakpad",
    "--disable-client-side-phishing-detection", "--disable-component-extensions-with-background-pages", "--disable-component-update", "--disable-default-apps", "--disable-dev-shm-usage",
    "--disable-hang-monitor", "--disable-ipc-flooding-protection", "--disable-popup-blocking", "--disable-prompt-on-repost", "--disable-renderer-backgrounding", "--disable-sync",
    "--enable-automation", "--enable-blink-features=IdleDetection", "--enable-features=NetworkServiceInProcess2", "--export-tagged-pdf", "--force-color-profile=srgb", "--metrics-recording-only",
    "--no-first-run", "--password-store=basic", "--use-mock-keychain", "--no-default-browser-check", "--remote-debugging-port=0",
];

fn arguments(area: Area, profile: &Path, stealth: bool, proxy: Option<u16>) -> Vec<String> {
    let mut list: Vec<String> = ARGUMENTS.iter().map(|text| text.to_string()).collect();
    let mut off = "Translate,BackForwardCache,AcceptCHFrame,MediaRouter,OptimizationHints".to_string();

    list.push(format!("--user-data-dir={}", profile.display()));
    list.push(format!("--window-size={},{}", area.width, area.height));
    list.push(format!("--window-position={},{}", area.x, area.y));
    if headless() { list.extend(["--headless", "--hide-scrollbars", "--mute-audio"].map(String::from)); }

    let extension = paths::extension();
    if extension.is_dir() {
        list.push(format!("--disable-extensions-except={}", extension.display()));
        list.push(format!("--load-extension={}", extension.display()));
        off.push_str(",DisableLoadExtensionCommandLineSwitch"); // newer browsers ignore the switch above without this
    } else { list.push("--disable-extensions".into()); }

    if !nopecha::key().is_empty() { list.push("--disable-web-security".into()); } // the solver has to read pictures from another site
    if let Some(port) = proxy { list.push(format!("--proxy-server=127.0.0.1:{port}")); }

    // The browser only looks at the last one of these, so the user's own are added to them.
    let mut blink = String::new();
    for own in Config::load().arguments {
        if let Some(names) = own.strip_prefix("--disable-features=") { off = format!("{off},{names}"); }
        else if let Some(names) = own.strip_prefix("--disable-blink-features=") { blink = names.into(); }
        else { list.push(own); }
    }
    if stealth { blink = if blink.is_empty() { "AutomationControlled".into() } else { format!("{blink},AutomationControlled") }; }
    if !blink.is_empty() { list.push(format!("--disable-blink-features={blink}")); }
    list.push(format!("--disable-features={off}"));
    list.push("about:blank".into());
    list
}

/// One argument the way Windows programs read it.
fn quoted(text: &str) -> String {
    let text = text.replace('"', "");
    if !text.contains([' ', '\t']) { return text; }
    match text.split_once('=') { Some((name, value)) if name.starts_with("--") => format!("{name}=\"{value}\""), _ => format!("\"{text}\"") }
}

/// What the thread that reads events has to know. The page has the connection and the connection has this, so this must not keep the page:
/// otherwise all of them would stay in memory after every login.
struct Shared { page: Mutex<Weak<Page>>, found: Mutex<Option<Sender<(String, String)>>>, agent: OnceLock<Value>, watch: Option<Arc<nopecha::Frames>> }

impl Shared {
    fn hear(&self, wire: &Wire, event: &Value) {
        let (method, params) = (event["method"].as_str().unwrap_or_default(), &event["params"]);

        match method {
            "Target.attachedToTarget" => {
                let Some(session) = params["sessionId"].as_str() else { return };
                if params["targetInfo"]["type"] == "page" {
                    if let Some(agent) = self.agent.get() {
                        wire.tell(Some(session), "Page.enable", json!({}));
                        wire.tell(Some(session), "Page.addScriptToEvaluateOnNewDocument", json!({ "source": SCRIPTS }));
                        wire.tell(Some(session), "Network.setUserAgentOverride", agent.clone());
                    }
                    if let Some(found) = &*lock(&self.found) { let _ = found.send((session.into(), params["targetInfo"]["url"].as_str().unwrap_or_default().into())); }
                } else if let Some(watch) = &self.watch { watch.attached(wire, session, &params["targetInfo"]); }
                wire.tell(Some(session), "Runtime.runIfWaitingForDebugger", json!({}));
            }
            "Target.detachedFromTarget" => {
                let page = lock(&self.page).upgrade();
                if let Some(page) = page.filter(|page| page.session.as_deref() == params["sessionId"].as_str()) { page.close(); }
            }
            _ => {
                let page = lock(&self.page).upgrade();
                if let Some(page) = page.filter(|page| page.session.as_deref() == event["sessionId"].as_str()) { page.hear(event); }
                if let Some(watch) = &self.watch { watch.hear(event); }
            }
        }
    }
}

pub struct Chromium { page: Arc<Page>, running: Arc<Running>, ended: AtomicBool, proxied: bool }

impl Chromium {
    pub fn open(program: Option<PathBuf>, area: Area) -> Out<Chromium> {
        let program = program.or_else(downloaded).ok_or_else(|| fail("chrome.exe is missing"))?;
        let proxy = proxies::find()?;
        let (profile, stealth) = (process::profile("chromium"), settings::on("General", "Stealth"));
        std::fs::create_dir_all(&profile).map_err(fail)?;

        let mut command = std::process::Command::new(program);
        for argument in arguments(area, &profile, stealth, proxy.as_ref().map(Relay::port)) { command.raw_arg(quoted(&argument)); }

        let running = Running::start(command, profile)?;
        let opened = Chromium::attach(&running, stealth, proxy);
        if opened.is_err() { let running = running.clone(); std::thread::spawn(move || running.clean(Duration::from_secs(1))); }
        opened
    }

    fn attach(running: &Arc<Running>, stealth: bool, proxy: Option<Relay>) -> Out<Chromium> {
        // The browser writes the port it picked into its profile.
        let (file, until, mut alone) = (running.profile.join("DevToolsActivePort"), Instant::now() + Duration::from_secs(45), None);
        let (port, path) = loop {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            if let Some((port, path)) = text.trim().split_once('\n') && let Ok(port) = port.trim().parse::<u16>() { break (port, path.trim().to_string()); }
            if running.ended() && alone.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(10) { return broken("it closed right after its start"); }
            if Instant::now() > until { return broken("it did not start in time"); }
            std::thread::sleep(Duration::from_millis(50));
        };
        if let Some(process) = process::listener(port) { running.add(process); }

        let proxied = proxy.is_some();
        let (sender, pages) = channel();
        let shared = Arc::new(Shared { page: Mutex::default(), found: Mutex::new(Some(sender)), agent: OnceLock::new(), watch: (!nopecha::key().is_empty()).then(Arc::default) });
        let (hearing, ending) = (shared.clone(), running.clone());
        let wire = connect(port, &path, move |wire, event| hearing.hear(wire, event), move || { drop(proxy); ending.clean(Duration::from_secs(10)); })?;

        if stealth { // before the first page is touched, because every page gets it
            let version = wire.ask(None, "Browser.getVersion", json!({}), 30)?;
            let _ = shared.agent.set(user_agent(version["userAgent"].as_str().unwrap_or_default(), version["product"].as_str().unwrap_or_default()));
        }

        wire.ask(None, "Target.setAutoAttach", json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true, "filter": [{ "type": "page" }] }), 30)?;
        let (session, alone) = own_page(&wire, &pages)?;
        lock(&shared.found).take();

        let page = Arc::new(Page::new(wire.clone(), Some(session.clone())));
        *lock(&shared.page) = Arc::downgrade(&page);
        page.start()?;
        if !alone { let _ = page.ask("Page.bringToFront", json!({}), 10); }
        if let Some(watch) = &shared.watch { watch.start(&page)?; nopecha::watch(watch.clone(), page.clone()); }

        Ok(Chromium { page, running: running.clone(), ended: AtomicBool::new(false), proxied })
    }
}

/// The empty page this app asked for, and whether it is the only one. Opera GX opens a start page of its own next to it,
/// and that one sends every address to a new tab.
fn own_page(wire: &Wire, pages: &Receiver<(String, String)>) -> Out<(String, bool)> {
    let (mut other, mut until) = (None, Instant::now() + Duration::from_secs(10));
    for asked in [false, true] {
        if asked {
            wire.ask(None, "Target.createTarget", json!({ "url": "about:blank" }), 30)?;
            until = Instant::now() + Duration::from_secs(10);
        }
        while let Ok((session, url)) = pages.recv_timeout(until.saturating_duration_since(Instant::now())) {
            if url.is_empty() || url == "about:blank" { return Ok((session, other.is_none())); }
            if other.replace(session).is_none() && !asked { until = Instant::now() + Duration::from_secs(3); }
        }
    }
    other.map(|session| (session, false)).ok_or_else(|| fail("the browser opened no page"))
}

impl Session for Chromium {
    fn uses_proxy(&self) -> bool { self.proxied }
    fn closed(&self) -> bool { self.ended.load(Ordering::SeqCst) || self.page.closed() }
    fn go(&self, url: &str) -> Out { self.page.go(url, Some("https://google.com/"), "DOMContentLoaded", 120) }
    fn run(&self, script: &str) -> Out<String> { self.page.run(script, 120) }
    fn set_cookie(&self, value: &str) -> Out { self.page.set_cookie(value) }
    fn cookie(&self) -> Out<Option<String>> { self.page.cookie() }

    fn close(&self) {
        if !self.ended.swap(true, Ordering::SeqCst) { let _ = self.page.wire.ask(None, "Browser.close", json!({}), 10); }
    }

    fn finish(&self) { self.running.clean(Duration::from_secs(3)); }
}

#[cfg(test)]
mod checks {
    use super::*;

    #[test]
    fn nothing_stays_after_a_login() {
        let shared = Arc::new(Shared { page: Mutex::default(), found: Mutex::default(), agent: OnceLock::new(), watch: None });
        let hearing = shared.clone();
        let wire = Wire::new(|_| true, move |wire, event| hearing.hear(wire, event));
        let page = Arc::new(Page::new(wire.clone(), Some("one".into())));
        *lock(&shared.page) = Arc::downgrade(&page);

        wire.receive(r#"{"method":"Target.detachedFromTarget","params":{"sessionId":"two"}}"#);
        assert!(!page.closed(), "another page was closed");
        wire.receive(r#"{"method":"Target.detachedFromTarget","params":{"sessionId":"one"}}"#);
        assert!(page.closed(), "it still hears the browser");

        let left = (Arc::downgrade(&wire), Arc::downgrade(&page));
        drop((shared, wire, page));
        assert!(left.0.upgrade().is_none() && left.1.upgrade().is_none());
    }

    #[test]
    fn arguments_and_agent() {
        assert_eq!(quoted(r"--user-data-dir=C:\a b\c"), r#"--user-data-dir="C:\a b\c""#);
        assert_eq!(quoted("--one=two"), "--one=two");
        let agent = user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/131.0.6778.86 Safari/537.36", "HeadlessChrome/131.0.6778.86");
        assert!(agent["userAgent"].as_str().unwrap().contains(" Chrome/131.0.6778.86"));
        let data = &agent["userAgentMetadata"];
        assert_eq!((data["fullVersion"].as_str(), data["platform"].as_str(), data["platformVersion"].as_str(), data["mobile"].as_bool()), (Some("131.0.6778.86"), Some("Windows"), Some("10.0"), Some(false)));
        // 131 % 6 = 5: the order 2, 1, 0
        assert_eq!(data["brands"], json!([{ "brand": "Google Chrome", "version": "131" }, { "brand": "Chromium", "version": "131" }, { "brand": ";Not A Brand", "version": "99" }]));
    }
}
