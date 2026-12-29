//! Checks of the browsers. Everything runs against a server on this PC with made-up data; no real page, account or profile is touched.
//! The quick ones run with `cargo test`. The ones that open a browser are started one by one, each in its own process (`-- --ignored --exact`),
//! and need the finished program from `cargo build` for CefSharp.
use super::*;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Instant;

static OTHER: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
type Added = (String, Option<String>, Option<String>);
static ADDED: Mutex<Vec<Added>> = Mutex::new(vec![]);
/// Settings and folders are shared, so the quick checks take turns.
static TURN: Mutex<()> = Mutex::new(());

/// What a check uses instead of a real address or value.
pub fn other(name: &str) -> Option<String> { lock(&OTHER).get(name).cloned() }
pub fn replace(name: &str, value: &str) { lock(&OTHER).insert(name.into(), value.into()); }

/// The accounts of the checks: a cookie that ends with `-name` belongs to `name`, everything else is refused.
pub fn add(cookie: &str, password: Option<&str>, json: Option<&str>) -> Option<Out<Option<String>>> {
    lock(&ADDED).push((cookie.into(), password.map(str::to_string), json.map(str::to_string)));
    Some(Ok(cookie.rsplit_once('-').map(|parts| parts.1.to_string()).filter(|name| name.starts_with("Pretend"))))
}

fn cookie(name: &str) -> String { format!("_|WARNING:-DO-NOT-SHARE-THIS.--Sharing-this-will-allow-someone-to-log-in-as-you-and-to-steal-your-ROBUX-and-items.|_{}-{name}", "0A1B2C3D".repeat(40)) }

// A small web server

pub struct Request { pub method: String, pub path: String, pub head: String, pub body: String }
type Pages = Arc<dyn Fn(&Request) -> (&'static str, Vec<u8>) + Send + Sync>;

pub struct Server { pub port: u16, pub seen: Arc<Mutex<Vec<String>>> }

impl Server {
    pub fn start(pages: impl Fn(&Request) -> (&'static str, Vec<u8>) + Send + Sync + 'static) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Server { port: listener.local_addr().unwrap().port(), seen: Arc::default() };
        *lock(&SEEN_LAST) = Some(server.seen.clone());
        let (seen, pages) = (server.seen.clone(), Arc::new(pages) as Pages);
        std::thread::spawn(move || for client in listener.incoming().flatten() {
            let (seen, pages) = (seen.clone(), pages.clone());
            std::thread::spawn(move || answer(client, &seen, &pages));
        });
        server
    }

    pub fn address(&self, path: &str) -> String { format!("http://127.0.0.1:{}{path}", self.port) }
    pub fn got(&self, part: &str) -> bool { lock(&self.seen).iter().any(|path| path.contains(part)) }
    pub fn wait(&self, part: &str, seconds: u64) -> bool { until(seconds, || self.got(part)) }
}

fn answer(mut client: TcpStream, seen: &Mutex<Vec<String>>, pages: &Pages) {
    let (mut head, mut byte) = (vec![], [0]);
    while !head.ends_with(b"\r\n\r\n") { match client.read(&mut byte) { Ok(1) => head.push(byte[0]), _ => return } }
    let head = String::from_utf8_lossy(&head).into_owned();
    let length = head.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").and_then(|value| value.trim().parse().ok())).unwrap_or(0);
    let mut body = vec![0; length];
    let _ = client.read_exact(&mut body);

    let mut words = head.split_whitespace();
    let request = Request { method: words.next().unwrap_or_default().into(), path: words.next().unwrap_or_default().into(), body: String::from_utf8_lossy(&body).into(), head: head.clone() };
    lock(seen).push(request.path.clone());
    let (kind, content) = pages(&request);
    let status = if kind.is_empty() { "404 Not Found" } else { "200 OK" };
    let _ = client.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n", content.len()).as_bytes());
    let _ = client.write_all(&content);
}

fn until(seconds: u64, good: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(seconds);
    loop { if good() { return true; } if Instant::now() > end { return false; } std::thread::sleep(Duration::from_millis(50)); }
}

/// A data folder of its own that goes away again.
struct Place(PathBuf);
impl Place {
    fn new() -> Place {
        let folder = std::env::temp_dir().join(format!("caliburn-check-{}", process::unique()));
        paths::choose(folder.to_str());
        settings::load();
        ui::connect(|_, _| {});
        Place(folder)
    }
}
impl Drop for Place { fn drop(&mut self) { process::remove(&self.0); } }

fn events() -> Arc<Mutex<Vec<(String, Value)>>> {
    let list: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
    let into = list.clone();
    ui::connect(move |name, data| lock(&into).push((name.into(), data)));
    list
}

fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (name, content) in files { zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap(); zip.write_all(content).unwrap(); }
    zip.finish().unwrap().into_inner()
}

// Quick checks

#[test]
fn the_list() {
    let _turn = lock(&TURN);
    let _place = Place::new();
    let list = list(true);
    assert_eq!((list[0].id.as_str(), list[0].name.as_str(), list[0].ready), ("builtin", "Built-in", true));
    assert_eq!(list[list.len() - 2], Choice { id: "chromium".into(), name: "Chromium".into(), note: "Downloads about 150 MB".into(), ready: false, extras: true, path: "".into() });
    assert_eq!(list[list.len() - 1], Choice { id: "cefsharp".into(), name: "CefSharp".into(), note: "Downloads about 170 MB".into(), ready: false, extras: false, path: "".into() });

    let ids: std::collections::HashSet<_> = list.iter().map(|browser| &browser.id).collect();
    assert_eq!(ids.len(), list.len());
    for browser in &list[1..list.len() - 2] {
        println!("{} | {} | {}", browser.id, browser.name, browser.extras);
        assert!(browser.ready && browser.note == "Installed" && Path::new(&browser.path).is_file() && !browser.name.contains("Stable") && !browser.id.contains("iexplore"));
        assert_eq!(browser.extras, browser.id.starts_with("installed:"));
    }

    settings::set("General", "Browser", "installed:gone");
    assert_eq!(current().id, "builtin");
    settings::set("General", "Browser", "cefsharp");
    assert_eq!(current().id, "cefsharp");
    settings::set("General", "Browser", "");

    assert_eq!(program_in(r#""C:\Program Files\A\a.exe" -x "b.exe""#).as_deref(), Some(r"C:\Program Files\A\a.exe"));
    assert_eq!(program_in(r"C:\b\B.EXE --one").as_deref(), Some(r"C:\b\B.EXE"));
    assert_eq!(program_in("nothing"), None);
}

#[test]
fn places_on_the_screen() {
    let areas = grid_on(Area { x: -1920, y: 0, width: 3840, height: 1080 }, 455, 485);
    assert_eq!((areas[0], areas[1], areas.len()), (Area { x: -1920, y: 0, width: 455, height: 485 }, Area { x: -1920, y: 485, width: 455, height: 485 }, 16));
    assert_eq!(grid_on(Area { x: 0, y: 0, width: 200, height: 100 }, 455, 485), [Area { x: 0, y: 0, width: 455, height: 485 }]);
    assert!(!grid(550, 440).is_empty());
    let middle = window::middle();
    assert!(middle.width > 0 && middle.width <= 880 && middle.height > 0 && middle.height <= 740);
}

/// Windows only allows 10000 icons, brushes and fonts in one program. Other checks run at the same time and have some too, so the best of a few rounds counts: what is really left behind is there in every one.
#[test]
fn the_windows_leave_no_icons() {
    use windows::Win32::{System::Threading::{GR_GDIOBJECTS, GetCurrentProcess, GetGuiResources}, UI::WindowsAndMessaging::{DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW}};
    let _turn = lock(&TURN);
    let _place = Place::new();
    let used = || unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) } as i64;
    let once = || unsafe {
        let frame = window::Frame::create(FAR, |_| true).ok().expect("a window");
        let mut message = MSG::default();
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&message); }
        DestroyWindow(frame.window).unwrap();
    };
    once();
    let mut rounds = vec![];
    while rounds.len() < 5 && !rounds.last().is_some_and(|more| *more < 20) {
        let before = used();
        for _ in 0..5 { once() }
        rounds.push(used() - before);
    }
    assert!(rounds.last().is_some_and(|more| *more < 20), "{rounds:?} more after 5 windows each");
}

#[test]
fn the_config() {
    let _turn = lock(&TURN);
    let _place = Place::new();
    assert_eq!(Config::load(), Config::default());

    std::fs::write(paths::browser_config(), r#"{"PreNavigateActions":{"https://a.b/":"one","nowhere":"two"},"preNavigateScripts":["three"],"PostNavigateScripts":["four"],"CustomArguments":["--five"]}"#).unwrap();
    let config = Config::load();
    assert_eq!((config.actions.len(), config.before, config.after, config.arguments), (2, vec!["three".to_string()], vec!["four".to_string()], vec!["--five".to_string()]));
    assert!(is_address("https://a.b/") && !is_address("nowhere") && !is_address("https://a b"));

    std::fs::write(paths::browser_config(), "{ broken").unwrap();
    assert_eq!(Config::load(), Config::default());
    assert!(std::fs::read_to_string(paths::log()).unwrap().contains("BrowserConfig.json could not be read"));
}

#[test]
fn downloads_chromium() {
    let _turn = lock(&TURN);
    let _place = Place::new();
    let events = events();
    let zip = Arc::new(Mutex::new(zipped(&[("chrome-win/chrome.exe", &[7; 300_000]), ("chrome-win/locales/en-US.pak", b"text")])));
    let halt = Arc::new(AtomicBool::new(false));
    let (content, stop) = (zip.clone(), halt.clone());
    let server = Server::start(move |request| match request.path.as_str() {
        "/LAST_CHANGE" => ("text/plain", b"1234567\n".to_vec()),
        "/1234567/chrome-win.zip" => { if stop.load(Ordering::SeqCst) { stop_download(); } ("application/zip", lock(&content).clone()) }
        _ => ("", vec![]),
    });
    replace(chromium::SNAPSHOTS, &server.address(""));

    assert!(manual("chromium")["link"].as_str().unwrap().ends_with("/1069273/chrome-win.zip") && manual("chromium")["inside"] == "chrome-win");
    prepare("chromium").unwrap();
    let browser = choice("chromium").unwrap();
    assert_eq!((browser.ready, browser.note.as_str()), (true, "Downloaded"));
    assert!(paths::browsers().join("Chromium/chrome-win/locales/en-US.pak").is_file());
    assert!(!paths::browsers().join("chromium.zip").exists() && !paths::browsers().join("Chromium.new").exists());
    {
        let events = lock(&events);
        let shares: Vec<f64> = events.iter().map(|event| event.1["share"].as_f64().unwrap()).collect();
        assert!(events.iter().all(|event| event.0 == "browser" && event.1["id"] == "chromium" && event.1["name"] == "Chromium"));
        assert!(shares[0] == 0.0 && shares.windows(2).all(|two| two[0] <= two[1]) && events.last().unwrap().1["done"] == true);
    }

    // Again, this time with a file that is no zip: the old one is gone, as in the C# version, and the message is clear.
    *lock(&zip) = b"no zip".to_vec();
    assert!(matches!(reinstall("chromium"), Err(Fail::Problem(text)) if text == "Chromium could not be downloaded. Check your connection or pick another browser"));
    assert!(lock(&events).last().unwrap().1["failed"] == true && lock(&events).last().unwrap().1["stopped"] == false);
    assert!(!choice("chromium").unwrap().ready);

    // Files outside the folder are refused.
    *lock(&zip) = zipped(&[("chrome-win/chrome.exe", b"a"), ("../outside.txt", b"b")]);
    assert!(prepare("chromium").is_err() && !paths::browsers().join("outside.txt").exists());

    // Stopping: the server asks for it right before it sends the file.
    *lock(&zip) = zipped(&[("chrome-win/chrome.exe", b"a")]);
    halt.store(true, Ordering::SeqCst);
    assert!(matches!(prepare("chromium"), Err(Fail::Cancelled)));
    halt.store(false, Ordering::SeqCst);
    assert!(!choice("chromium").unwrap().ready);
    assert!(lock(&events).last().unwrap().1["stopped"] == true && !paths::browsers().join("chromium.zip").exists());

    assert!(matches!(reinstall("builtin"), Err(Fail::Problem(text)) if text == "Only downloaded browsers can be installed again"));
    assert!(matches!(prepare("nothing"), Err(Fail::Problem(text)) if text == "This browser is no longer installed"));
}

#[test]
fn downloads_cefsharp() {
    let _turn = lock(&TURN);
    let _place = Place::new();
    // libcef.dll with a real version page of another program, so it never counts as ready.
    let package = zipped(&[("CEF/win-x64/locales/en-US.pak", b"text"), ("runtimes/win-x64/native/libcef.dll", b"no program"), ("runtimes/win-x64/native/a.pdb", b""), ("LICENSE.txt", b"other")]);
    let content = package.clone();
    let server = Server::start(move |request| if request.path == "/chromiumembeddedframework.runtime.win-x64/158.0.7/chromiumembeddedframework.runtime.win-x64.158.0.7.nupkg" { ("application/zip", content.clone()) } else { ("", vec![]) });
    replace(cef::NUGET, &server.address(""));

    // The real sum is expected, and this is not the real file.
    assert!(prepare("cefsharp").is_err() && !cef::folder().exists());
    assert!(std::fs::read_to_string(paths::log()).unwrap().contains("The download is not the expected file"));

    replace("hash", &<sha2::Sha256 as sha2::Digest>::digest(&package).iter().map(|byte| format!("{byte:02x}")).collect::<String>());
    assert!(prepare("cefsharp").is_err()); // still not complete
    assert!(std::fs::read_to_string(paths::log()).unwrap().contains("The CefSharp files are incomplete"));
    let files: Vec<_> = ["libcef.dll", "locales/en-US.pak", "a.pdb", "LICENSE.txt"].map(|name| cef::folder().join(name).exists()).into();
    assert_eq!(files, [true, true, false, false]);
    lock(&OTHER).remove("hash");

    // A file in use cannot be deleted.
    let used = std::fs::OpenOptions::new().read(true).share_mode_none().open(cef::folder().join("libcef.dll")).unwrap();
    assert!(matches!(reinstall("cefsharp"), Err(Fail::Problem(text)) if text == "CefSharp is in use. Restart the app and try again"));
    drop(used);
    assert!(manual("cefsharp")["link"].as_str().unwrap().ends_with(".158.0.7.nupkg") && manual("cefsharp")["folder"].as_str().unwrap().ends_with("CefSharp"));
}

trait Alone { fn share_mode_none(&mut self) -> &mut Self; }
impl Alone for std::fs::OpenOptions { fn share_mode_none(&mut self) -> &mut Self { std::os::windows::fs::OpenOptionsExt::share_mode(self, 0) } }

/// Runs a check with a data folder of its own.
pub fn with_place(work: impl FnOnce()) { let _turn = lock(&TURN); let _place = Place::new(); work(); }

// Real browsers. Each check runs alone: caliburn-ouroboros-<hash>.exe --ignored --exact browsers::checks::with_edge

const PAGE: &str = "<!doctype html><title>Login</title><input id=login-username><input id=login-password type=password><button id=login-button onclick=\"fetch('/login?user='+encodeURIComponent(document.querySelector('#login-username').value)+'&password='+encodeURIComponent(document.querySelector('#login-password').value))\">Log In</button><button id=group-join-button onclick=\"fetch('/group')\">Join</button>";
const HTML: &str = "text/html; charset=utf-8";
const FAR: Area = Area { x: -3000, y: -3000, width: 700, height: 600 };

fn login_page() -> Server { Server::start(|request| (HTML, if request.path == "/" { PAGE.into() } else { vec![] })) }

fn use_browser(id: &str) { settings::set("General", "Browser", id); assert_eq!(current().id, id, "is there"); if std::env::var_os("CHECK_WINDOWS").is_none() { replace("headless", "1"); } }

/// Runs a job on its own thread, so a hanging browser fails the check instead of blocking it.
fn start(job: Job) -> std::sync::mpsc::Receiver<Out<Option<String>>> {
    let (sender, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || { let _ = sender.send(open(job)); });
    done
}
fn finish(done: &std::sync::mpsc::Receiver<Out<Option<String>>>, seconds: u64) -> Out<Option<String>> {
    done.recv_timeout(Duration::from_secs(seconds)).unwrap_or_else(|_| panic!("still busy: {} open, seen {:?}, added {}, log {}", open_count(), lock(&SEEN_LAST).as_ref().map(|seen| lock(seen).clone()), lock(&ADDED).len(), log_text()))
}
static SEEN_LAST: Mutex<Option<Arc<Mutex<Vec<String>>>>> = Mutex::new(None);

fn log_text() -> String { std::fs::read_to_string(paths::log()).unwrap_or_default() }
fn open_session() -> Arc<dyn Session> { lock(&OPEN).last().unwrap().clone() }

/// After the end nothing may be left: no profile, no engine folder, and nothing secret in the log.
fn all_gone() {
    let before = Instant::now();
    shutdown();
    println!("     closed in {:.1} s", before.elapsed().as_secs_f64());
    assert!(before.elapsed() < Duration::from_secs(12));
    let left = || std::fs::read_dir(std::env::temp_dir()).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).filter(|name| name.starts_with("caliburn-") && !name.starts_with("caliburn-check-")).collect::<Vec<_>>();
    assert!(until(10, || left().is_empty()), "profiles are left: {:?}", left());
    let engines = paths::browsers().join("CefSharpCache");
    assert!(until(10, || std::fs::read_dir(&engines).map_or(0, |entries| entries.count()) == 0), "engine folders are left");
    let log = log_text();
    println!("     log: {log}");
    assert!(!log.contains("_|WARNING") && !log.contains("Password1") && !log.contains("0A1B2C3D"));
}

/// The check of the C# version: the login is filled in, scripts run, the group is joined and the cookie comes back.
fn full(id: &str) {
    use_browser(id);
    let server = login_page();
    let begun = Instant::now();
    let done = start(Job {
        cookie: Some(cookie("PretendBrowser")), url: format!("http://localhost:{}/", server.port),
        script: Some("fetch('/script?agent='+encodeURIComponent(navigator.userAgent)+'&driven='+navigator.webdriver)".into()),
        join_group: true, login: true, user: Some("PretendBrowser".into()), password: Some("Password1".into()), area: Some(FAR),
    });
    let user = finish(&done, 60);
    println!("     {id}: {:.1} s, {}", begun.elapsed().as_secs_f64(), lock(&server.seen).iter().find(|path| path.starts_with("/script")).cloned().unwrap_or_default());
    println!("     log: {}", log_text());

    assert!(matches!(user, Ok(Some(ref name)) if name == "PretendBrowser"));
    assert!(server.got("/script?agent=Mozilla"), "runs a script");
    assert!(server.got("/group"), "presses Join Group");
    assert!(server.got("/login?user=PretendBrowser&password=Password1"), "fills in and sends the login");
    assert_eq!(*lock(&ADDED), [(cookie("PretendBrowser"), Some("Password1".to_string()), None)], "hands over the cookie");
    all_gone();
}

#[test] #[ignore] fn with_built_in() { let _place = Place::new(); full("builtin"); }
#[test] #[ignore] fn with_edge() { let _place = Place::new(); full("installed:msedge"); }
/// With a window, because only then Opera GX opens a start page of its own.
#[test] #[ignore] fn with_opera() { let _place = Place::new(); unsafe { std::env::set_var("CHECK_WINDOWS", "1"); } full("installed:opera"); }
#[test] #[ignore] fn with_firefox() { let _place = Place::new(); full("firefox:firefox"); }
#[test] #[ignore] fn with_cefsharp() { with_cef(|| full("cefsharp")); }

/// Puts the real files in place, from the package that is on this PC already.
fn real_cef() {
    let package = std::env::var("CHECK_CEF").expect("CHECK_CEF: the package of the engine");
    let server = Server::start(move |_| ("application/zip", std::fs::read(&package).unwrap()));
    replace(cef::NUGET, &server.address(""));
    replace("helper", &std::env::var("CHECK_HELPER").expect("CHECK_HELPER: the finished program"));
    let begun = Instant::now();
    prepare("cefsharp").unwrap();
    std::fs::create_dir_all(paths::browsers().join("CefSharpCache/left/over")).unwrap(); // from an earlier run
    println!("     unpacked in {:.1} s, {:?}", begun.elapsed().as_secs_f64(), file_version(&cef::folder().join("libcef.dll")));
}
fn with_cef(work: impl FnOnce()) { let _place = Place::new(); real_cef(); work(); }

// Windows of this check

/// True for a process this check started, directly or not.
fn mine(id: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let born = |id: u32| unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let mut times = [FILETIME::default(); 4];
        let [a, b, c, d] = &mut times;
        let done = GetProcessTimes(process, a, b, c, d);
        let _ = CloseHandle(process);
        done.ok().map(|_| (times[0].dwHighDateTime as u64) << 32 | times[0].dwLowDateTime as u64)
    };
    let mut parents = std::collections::HashMap::new();
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut entry).is_ok();
        while more { parents.insert(entry.th32ProcessID, entry.th32ParentProcessID); more = Process32NextW(list, &mut entry).is_ok(); }
        let _ = CloseHandle(list);
    }
    let mut id = id;
    for _ in 0..8 {
        if id == std::process::id() { return true; }
        // A number can be used again, so a parent has to be older than its child.
        let Some(&parent) = parents.get(&id) else { return false };
        match (born(parent), born(id)) { (Some(parent), Some(child)) if parent <= child => {} _ => return false }
        id = parent;
    }
    false
}

/// The visible windows of this check, as (window, class, title).
fn windows_here() -> Vec<(isize, String, String)> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::BOOL;
    extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        unsafe {
            let mut id = 0;
            GetWindowThreadProcessId(window, Some(&mut id));
            let (mut class, mut title) = ([0u16; 256], [0u16; 256]);
            let length = GetClassNameW(window, &mut class) as usize;
            let class = String::from_utf16_lossy(&class[..length]);
            if IsWindowVisible(window).as_bool() && ["CaliburnBrowser", "Chrome_WidgetWin_1", "MozillaWindowClass"].contains(&class.as_str()) && mine(id) {
                let length = GetWindowTextW(window, &mut title) as usize;
                (*(list.0 as *mut Vec<(isize, String, String)>)).push((window.0 as isize, class, String::from_utf16_lossy(&title[..length])));
            }
        }
        true.into()
    }
    let mut list = vec![];
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut list as *mut _ as isize)); }
    list
}

/// The user closes the window while the app waits for a login: no error, and nothing is added.
fn closes(id: &str) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    unsafe { std::env::set_var("CHECK_WINDOWS", "1"); }
    use_browser(id);
    let server = login_page();
    let done = start(Job { url: format!("http://localhost:{}/", server.port), login: true, user: Some("PretendBrowser".into()), area: Some(FAR), ..Default::default() });
    assert!(until(40, || open_count() == 1 && open_session().run("document.querySelector('#login-username').value").is_ok_and(|text| text == "PretendBrowser")), "the name is filled in");
    let windows = windows_here();
    println!("     {id}: {windows:?}");
    assert_eq!(windows.len(), 1);
    unsafe { PostMessageW(Some(HWND(windows[0].0 as _)), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap(); }
    assert!(matches!(finish(&done, 20), Ok(None)));
    assert!(lock(&ADDED).is_empty() && !log_text().contains("failed"));
    all_gone();
}
fn open_count() -> usize { lock(&OPEN).len() }

#[test] #[ignore] fn closes_built_in() { let _place = Place::new(); closes("builtin"); }
#[test] #[ignore] fn closes_edge() { let _place = Place::new(); closes("installed:msedge"); }
#[test] #[ignore] fn closes_opera() { let _place = Place::new(); closes("installed:opera"); }
#[test] #[ignore] fn closes_firefox() { let _place = Place::new(); closes("firefox:firefox"); }
#[test] #[ignore] fn closes_cefsharp() { with_cef(|| closes("cefsharp")); }

/// Two windows at once: each keeps its own account, and both stay open when the job is done.
fn two(id: &str) {
    use_browser(id);
    let server = login_page();
    let job = |name: &str| Job { cookie: Some(cookie(name)), url: format!("http://localhost:{}/?{name}", server.port), area: Some(FAR), ..Default::default() };
    let (one, other) = (start(job("PretendOne")), start(job("PretendTwo")));
    assert!(matches!((finish(&one, 60), finish(&other, 60)), (Ok(None), Ok(None))));
    let open = lock(&OPEN).clone();
    let mut names: Vec<String> = open.iter().map(|session| session.cookie().unwrap().unwrap().rsplit_once('-').unwrap().1.to_string()).collect();
    names.sort();
    assert_eq!((names, open.iter().any(|session| session.closed())), (vec!["PretendOne".to_string(), "PretendTwo".to_string()], false));
    drop(open);
    all_gone();
}

#[test] #[ignore] fn two_built_in() { let _place = Place::new(); two("builtin"); }
#[test] #[ignore] fn two_edge() { let _place = Place::new(); two("installed:msedge"); }
#[test] #[ignore] fn two_firefox() { let _place = Place::new(); two("firefox:firefox"); }
#[test] #[ignore] fn two_cefsharp() { with_cef(|| two("cefsharp")); }

/// The things in BrowserConfig.json, the extension folder and what pages see of the browser.
#[test] #[ignore]
fn extras_edge() {
    let _place = Place::new();
    use_browser("installed:msedge");
    let server = login_page();
    let site = format!("http://localhost:{}", server.port);
    std::fs::create_dir_all(paths::extension()).unwrap();
    std::fs::write(paths::extension().join("manifest.json"), r#"{"manifest_version":3,"name":"Check","version":"1","content_scripts":[{"matches":["http://localhost/*"],"js":["a.js"]}]}"#).unwrap();
    std::fs::write(paths::extension().join("a.js"), "fetch('/extension')").unwrap();
    std::fs::write(paths::browser_config(), json!({ "PreNavigateActions": { format!("{site}/first"): "fetch('/action')" }, "PreNavigateScripts": ["fetch('/before')"], "PostNavigateScripts": ["fetch('/after?'+encodeURIComponent(navigator.userAgent))"], "CustomArguments": ["--user-agent=CheckAgent HeadlessChrome/140.0.0.0 end", "--disable-features=One"] }).to_string()).unwrap();

    let done = start(Job { url: format!("{site}/"), area: Some(FAR), ..Default::default() });
    assert!(matches!(finish(&done, 60), Ok(None)));
    println!("     {:?}", lock(&server.seen));
    for part in ["/first", "/action", "/before", "/after"] { assert!(server.wait(part, 5), "{part}"); }
    let session = open_session();
    let see = |script: &str| session.run(script).unwrap();
    let seen: Vec<(&str, String)> = [
        ("webdriver", "String(navigator.webdriver)"), ("languages", "navigator.languages.join()"), ("vendor", "navigator.vendor"), ("cores", "navigator.hardwareConcurrency"), ("plugins", "navigator.plugins.length"),
        ("agent", "navigator.userAgent"), ("codec", "document.createElement('video').canPlayType('video/mp4; codecs=\"avc1.42E01E\"')"), ("chrome", "typeof window.chrome"),
        ("webgl", "(()=>{const g=document.createElement('canvas').getContext('webgl');return g?g.getParameter(37445)+'|'+g.getParameter(37446):'no webgl'})()"),
        ("permission", "navigator.permissions.query({name:'notifications'}).then(p=>Notification.permission+'|'+p.state)"),
        ("outer", "outerWidth>0&&outerHeight>0"), ("frame", "(()=>{const f=document.createElement('iframe');f.srcdoc='x';document.body.append(f);return String(f.contentWindow.navigator.webdriver)+typeof f.contentWindow.chrome})()"),
        ("native", "Object.getOwnPropertyDescriptor(Navigator.prototype,'vendor')?.get.toString()??'gone'"), ("problems", "String(window.__problems)"),
    ].into_iter().map(|(name, script)| (name, see(script))).collect();
    for (name, value) in &seen { println!("     {name}: {value}"); }
    let value = |name: &str| seen.iter().find(|entry| entry.0 == name).unwrap().1.as_str();
    assert!(["false", "undefined"].contains(&value("webdriver")));
    assert_eq!((value("languages"), value("vendor"), value("cores"), value("codec")), ("en-US,en", "Google Inc.", "4", "probably"));
    assert_eq!(value("agent"), "CheckAgent Chrome/140.0.0.0 end");
    assert!(value("plugins") != "0" && value("chrome") == "object" && value("outer") == "true");
    assert!(value("webgl") == "Intel Inc.|Intel Iris OpenGL Engine" || value("webgl") == "no webgl");
    assert!(server.wait("/extension", 5), "the extension runs");
    all_gone();
}

/// Everything goes through the proxy, and the page itself is asked who signed in.
#[test] #[ignore]
fn proxy_edge() {
    let _place = Place::new();
    use_browser("installed:msedge");
    // The page stands in for the answer of the real service, and has none at first.
    let page = format!("<script>const real=fetch;window.fetch=(url,o)=>String(url).startsWith('https://')?Promise.resolve(new Response(window.answer||'')):real(url,o);setTimeout(()=>window.answer='{{\"id\":77}}',3000)</script>{PAGE}");
    let server = Server::start(move |request| (HTML, if request.path == "/" { page.clone().into() } else { vec![] }));
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let port = proxies::checks::pretend("socks5", "me:secret", server.port, asked.clone());
    replace(proxies::CHECK, "http://auth.example/");
    settings::set("General", "UseProxies", "true");
    std::fs::write(paths::proxies(), format!("socks5://127.0.0.1:{port}@me:secret\n")).unwrap();

    let done = start(Job { cookie: Some(cookie("PretendBrowser")), url: "http://far.example/".into(), login: true, user: Some("PretendBrowser".into()), password: Some("Password1".into()), area: Some(FAR), ..Default::default() });
    let user = finish(&done, 60);
    println!("     {:?}", lock(&asked));
    assert!(matches!(user, Ok(Some(ref name)) if name == "PretendBrowser"));
    assert!(lock(&asked).iter().any(|host| host == "far.example:80") && server.got("/login?user=PretendBrowser"));
    assert_eq!(*lock(&ADDED), [(cookie("PretendBrowser"), Some("Password1".to_string()), Some(r#"{"id":77}"#.to_string()))]);

    // None of them works: the message is for the user, and no window opens.
    std::fs::write(paths::proxies(), format!("socks5://127.0.0.1:{port}@me:wrong\n")).unwrap();
    assert!(matches!(finish(&start(Job { url: "http://far.example/".into(), ..Default::default() }), 30), Err(Fail::Problem(text)) if text == "None of the proxies worked"));
    all_gone();
}

/// A browser that cannot start is reported, and the window learns about it.
#[test] #[ignore]
fn broken_browser() {
    let _place = Place::new();
    let events = events();
    std::fs::create_dir_all(paths::browsers().join("Chromium/chrome-win")).unwrap();
    std::fs::write(paths::browsers().join("Chromium/chrome-win/chrome.exe"), "no program").unwrap();
    settings::set("General", "Browser", "chromium");
    assert!(matches!(open(Job::default()), Err(Fail::Problem(text)) if text == "Chromium could not be opened"));
    assert!(lock(&events).iter().any(|event| event.0 == "browser" && event.1["id"] == "chromium" && event.1["broken"] == true));
    assert!(log_text().contains("Chromium failed"));
    all_gone();
}

/// The helper of the original manager, on a made-up page with a made-up service: it finds the frame, asks, marks and (when allowed) presses the answer.
fn solver(press: bool, other_site: bool) {
    let _place = Place::new();
    use_browser("installed:msedge");
    settings::set("General", "NopechaKey", "pretend-key");
    settings::set("General", "NopechaAutoSolve", if press { "true" } else { "false" });

    const INNER: &str = r#"<!doctype html><button id=home_children_button onclick="this.remove();document.querySelector('#game').hidden=false;fetch('/begun?'+event.isTrusted)">Start</button>
<div id=game hidden><div id=game_children_text><h2>Pick the third</h2></div><img id=game_challengeItem_image src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" width=9 height=9>
<ul><li id=image1><a>1</a><li id=image2><a>2</a><li id=image3><a onclick="fetch('/picked?'+event.isTrusted)">3</a></ul></div>
<script>setInterval(()=>{const c=document.querySelector('#image3 a').style.backgroundColor;if(c&&!window.told){window.told=1;fetch('/marked?'+encodeURIComponent(c))}},100)</script>"#;
    let service = {
        let asked = Mutex::new(0);
        Server::start(move |request| ("application/json", if request.method == "POST" {
            let body: Value = serde_json::from_str(&request.body).unwrap_or_default();
            let good = body["key"] == "pretend-key" && body["type"] == "funcaptcha" && body["task"] == "Pick the third" && body["image_data"][0] == "R0lGODlhAQABAAAAACw=" && !request.head.to_lowercase().contains("cookie");
            if good { br#"{"data":"job1"}"#.to_vec() } else { br#"{"error":1,"message":"wrong"}"#.to_vec() }
        } else if { let mut asked = lock(&asked); *asked += 1; *asked < 2 } { br#"{"error":14,"message":"not yet"}"#.to_vec() } else { br#"{"data":[false,false,true,false]}"#.to_vec() }))
    };
    replace(nopecha::SERVICE, &service.address("/"));

    let host = if other_site { "127.0.0.1" } else { "localhost" };
    let server = Server::start(move |request| (HTML, if request.path == "/" { let port = request.head.lines().find_map(|line| line.strip_prefix("Host: ")).and_then(|host| host.split_once(':')).map_or("", |parts| parts.1); format!("<!doctype html><p style='height:120px'>Above</p><iframe name=CaptchaFrame style='margin-left:60px' width=400 height=300 src='http://{host}:{port}/inner'></iframe>").into() } else if request.path == "/inner" { INNER.into() } else { vec![] }));

    assert!(matches!(finish(&start(Job { url: format!("http://localhost:{}/", server.port), area: Some(FAR), ..Default::default() }), 60), Ok(None)));
    let marked = server.wait("/marked", 25);
    println!("     {:?} {:?}", lock(&server.seen), lock(&service.seen));
    assert!(server.got("/begun?true"), "presses start with a real click");
    assert!(marked && server.got("rgb(0%2C%20255%2C%200)"), "marks the answer");
    assert_eq!(server.wait("/picked?true", if press { 8 } else { 3 }), press, "presses it only when allowed");
    all_gone();
    assert!(!log_text().contains("pretend-key"));
}

#[test] #[ignore] fn solver_marks() { solver(false, false); }
#[test] #[ignore] fn solver_presses() { solver(true, false); }
#[test] #[ignore] fn solver_other_site() { solver(true, true); }

/// For looking at the window and for ending the app the hard way: opens a browser and waits.
#[test] #[ignore]
fn stays_open() {
    let _place = Place::new();
    unsafe { std::env::set_var("CHECK_WINDOWS", "1"); }
    let id = std::env::var("CHECK_ID").unwrap();
    if id == "cefsharp" { real_cef(); }
    use_browser(&id);
    let server = Server::start(|_| (HTML, format!("{PAGE}<body style='background:#fff;color:#c00;font-size:40px'>Page").into()));
    finish(&start(Job { url: format!("http://localhost:{}/some/page", server.port), area: Some(FAR), ..Default::default() }), 60).unwrap();
    std::thread::sleep(Duration::from_millis(700));
    std::fs::write(std::env::temp_dir().join("open.txt"), windows_here().iter().map(|window| format!("{}\n", window.0)).collect::<String>()).unwrap();
    std::thread::sleep(Duration::from_secs(20));
    all_gone();
}

/// The address bar and the buttons of the window around the built-in browser and CefSharp.
fn frame(id: &str) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{HSTRING, PCWSTR};
    unsafe { std::env::set_var("CHECK_WINDOWS", "1"); }
    use_browser(id);
    let server = Server::start(|request| (HTML, format!("<title>Title of {}</title>Page", request.path).into()));
    let at = |path: &str| format!("http://localhost:{}{path}", server.port);
    finish(&start(Job { url: at("/one"), area: Some(FAR), ..Default::default() }), 60).unwrap();

    let session = open_session();
    let see = |script: &str| session.run(script).unwrap_or_default();
    let window = HWND(windows_here()[0].0 as _);
    let find = |class: &str, text: Option<&str>| unsafe { let text = text.map(HSTRING::from); FindWindowExW(Some(window), None, &HSTRING::from(class), text.as_ref().map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr()))).unwrap() };
    let (address, back, reload) = (find("EDIT", None), find("BUTTON", Some("Back")), find("BUTTON", Some("Reload")));
    let send = |control: HWND, message: u32, wide: usize, long: isize| unsafe { SendMessageW(control, message, Some(WPARAM(wide)), Some(LPARAM(long))) };
    let shown = || { let mut text = [0u16; 512]; let length = send(address, WM_GETTEXT, 512, text.as_mut_ptr() as isize).0 as usize; String::from_utf16_lossy(&text[..length]) };
    let count = |path: &str| lock(&server.seen).iter().filter(|seen| *seen == path).count();

    assert!(until(5, || shown() == at("/one") && windows_here()[0].2 == "Title of /one"), "{} {:?}", shown(), windows_here());
    let text = HSTRING::from(format!("  {} ", at("/two")));
    send(address, WM_SETTEXT, 0, text.as_ptr() as isize);
    send(address, WM_KEYDOWN, 13, 0);
    assert!(server.wait("/two", 5) && until(5, || shown() == at("/two") && windows_here()[0].2 == "Title of /two"), "the address bar opens a page");
    send(back, 0xF5, 0, 0); // a click
    assert!(until(5, || see("location.pathname") == "/one" && shown() == at("/one")), "back");
    let before = count("/one");
    send(reload, 0xF5, 0, 0);
    assert!(until(5, || count("/one") > before), "reload");

    let size = || see("innerWidth+'x'+innerHeight");
    let first = size();
    unsafe { SetWindowPos(window, None, -2900, -2900, 900, 500, SWP_NOZORDER | SWP_NOACTIVATE).unwrap(); }
    assert!(until(5, || size() != first));
    let mut client = Default::default();
    unsafe { GetClientRect(window, &mut client).unwrap(); }
    println!("     {id}: {first} -> {}, inside {}x{}", size(), client.right, client.bottom);
    let ratio: f64 = see("devicePixelRatio").parse().unwrap();
    assert!(until(5, || size() == format!("{}x{}", (client.right as f64 / ratio).round(), ((client.bottom - 42 * (ratio * 96.0) as i32 / 96) as f64 / ratio).round())), "the page fills the window: {}", size());

    // Other kinds of addresses are not opened from here.
    let text = HSTRING::from("file:///C:/");
    send(address, WM_SETTEXT, 0, text.as_ptr() as isize);
    send(address, WM_KEYDOWN, 13, 0);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(see("location.pathname"), "/one");
    all_gone();
}

#[test] #[ignore] fn frame_built_in() { let _place = Place::new(); frame("builtin"); }
#[test] #[ignore] fn frame_cefsharp() { with_cef(|| frame("cefsharp")); }

/// Without the engine of Windows the user reads what is missing.
#[test] #[ignore]
fn no_engine() {
    let _place = Place::new();
    unsafe { std::env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", paths::inside("nothing")); }
    use_browser("builtin");
    let result = finish(&start(Job { url: "http://localhost:1/".into(), area: Some(FAR), ..Default::default() }), 20);
    assert!(matches!(result, Err(Fail::Problem(ref text)) if text.starts_with("The Microsoft Edge WebView2 Runtime is missing")), "{result:?}");
    assert!(until(5, || windows_here().is_empty()), "its window closes again");
    all_gone();
}
