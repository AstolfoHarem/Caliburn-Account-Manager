//! The other side of `cef.rs`: a copy of this app that shows one CefSharp window. The main app writes one request per line to its input,
//! the answers and events of the page come back the same way. The engine starts further copies for its own processes.
//! It is used through its C interface, because the C++ one needs a C++ compiler. The layouts come from the headers of CEF 158 (crate cef-dll-sys).
use super::window::{Act, Frame, WORK};
use super::wire::{broken, fail, lock, reason};
use super::{Area, cef::VERSION};
use crate::core::Out;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::cell::Cell;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{MoveWindow, PostMessageW, WM_CLOSE, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_TABSTOP, WS_VISIBLE};
use windows::core::{HSTRING, PCSTR};

pub const SWITCH: &str = "--cef";
/// Tells the engine's own processes where the files are.
const FOLDER: &str = "CALIBURN_CEF";

// Layouts. Functions that are not used are only counted, so the others sit in the right place.

/// The newest version the headers know. CEF wants to hear it before anything else.
const API: i32 = 999999;

#[repr(C)]
struct Base { size: usize, add: extern "C" fn(*mut c_void), release: extern "C" fn(*mut c_void) -> i32, one: extern "C" fn(*mut c_void) -> i32, some: extern "C" fn(*mut c_void) -> i32 }
/// Everything CEF passes around: the base and a row of functions.
#[repr(C)]
struct Thing<const N: usize> { base: Base, calls: [*const c_void; N] }

const APP: usize = 5;
const COMMAND: usize = 21;
const CLIENT: usize = 20;
const LIFE: usize = 6;
const DISPLAY: usize = 13;
const OBSERVER: usize = 5;
const BROWSER: usize = 21;
const HOST: usize = 73;
const FRAMES: usize = 26;

#[repr(C)]
#[derive(Clone, Copy)]
struct Text { start: *const u16, length: usize, free: *const c_void }
impl Default for Text { fn default() -> Text { Text { start: std::ptr::null(), length: 0, free: std::ptr::null() } } }

#[repr(C)]
#[derive(Default)]
struct Settings {
    size: usize, no_sandbox: i32, subprocess: Text, framework: Text, bundle: Text, own_loop: i32, external_pump: i32, windowless: i32, ignore_arguments: i32,
    cache: Text, root_cache: Text, keep_session_cookies: i32, agent: Text, agent_product: Text, locale: Text, log_file: Text, log_level: i32, log_items: i32, javascript: Text,
    resources: Text, locales: Text, port: i32, stack: i32, background: u32, languages: Text, schemes: Text, no_default_schemes: i32, policy: Text, icon: i32,
    no_signals: i32, views_popup: i32, keychain: Text, keychain_account: Text,
}

#[repr(C)]
#[derive(Default)]
struct PageSettings {
    size: usize, rate: i32, fonts: [Text; 6], font_sizes: [i32; 4], encoding: Text, states: [i32; 12], background: u32, more: [i32; 3],
}

#[repr(C)]
#[derive(Default)]
struct WindowInfo { size: usize, ex_style: u32, name: Text, style: u32, bounds: [i32; 4], parent: HWND, menu: isize, windowless: i32, shared: i32, external: i32, window: HWND, look: i32 }

/// The functions of libcef.dll.
struct Library(HMODULE);
unsafe impl Send for Library {}
unsafe impl Sync for Library {}
static LIBRARY: OnceLock<Library> = OnceLock::new();

/// Calls a function of the library by its name.
macro_rules! cef { ($name:literal, fn($($kind:ty),*) $(-> $back:ty)?, $($value:expr),*) => {{
    let library = LIBRARY.get().ok_or_else(|| fail("libcef.dll is not loaded"))?;
    let found = unsafe { GetProcAddress(library.0, PCSTR(concat!($name, "\0").as_ptr())) }.ok_or_else(|| fail(concat!($name, " is missing")))?;
    #[allow(clippy::missing_transmute_annotations)]
    let call: unsafe extern "C" fn($($kind),*) $(-> $back)? = unsafe { std::mem::transmute(found) };
    unsafe { call($($value),*) }
}} }

/// Calls the function at a place of an object.
macro_rules! at { ($thing:expr, $count:ident, $index:literal, fn($($kind:ty),*) $(-> $back:ty)? $(, $value:expr)*) => {{
    let thing = $thing as *mut Thing<$count>;
    let call: unsafe extern "C" fn(*mut c_void $(, $kind)*) $(-> $back)? = std::mem::transmute((*thing).calls[$index]);
    call(thing as *mut c_void $(, $value)*)
}} }

fn load(folder: &Path) -> Out {
    let library = unsafe { LoadLibraryExW(&HSTRING::from(folder.join("libcef.dll").as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH) }.map_err(fail)?;
    let _ = LIBRARY.set(Library(library));
    let hash = cef!("cef_api_hash", fn(i32, i32) -> *const i8, API, 0);
    if hash.is_null() { return Err(fail(format!("libcef.dll is not version {VERSION}"))); }
    Ok(())
}

// Objects this side gives to CEF. They live as long as the process, so nothing is counted.

extern "C" fn add(_: *mut c_void) {}
extern "C" fn release(_: *mut c_void) -> i32 { 0 }
extern "C" fn one(_: *mut c_void) -> i32 { 0 }
extern "C" fn some(_: *mut c_void) -> i32 { 1 }

fn thing<const N: usize>(calls: &[(usize, *const c_void)]) -> *mut c_void {
    let mut new = Box::new(Thing::<N> { base: Base { size: size_of::<Thing<N>>(), add, release, one, some }, calls: [std::ptr::null(); N] });
    for (index, call) in calls { new.calls[*index] = *call; }
    Box::into_raw(new) as *mut c_void
}

/// Gives back an object CEF handed over.
unsafe fn done(thing: *mut c_void) { unsafe { if let Some(base) = (thing as *mut Base).as_ref() { (base.release)(thing); } } }

static LIFE_SPAN: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static SCREEN: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
extern "C" fn get_life_span(_: *mut c_void) -> *mut c_void { LIFE_SPAN.load(SeqCst) }
extern "C" fn get_display(_: *mut c_void) -> *mut c_void { SCREEN.load(SeqCst) }

// The state of the one window

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static MAIN: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static MAIN_HOST: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// The hosts of all open browsers, popups included.
static HOSTS: Mutex<Vec<(i32, usize)>> = Mutex::new(vec![]);
static CLOSING: AtomicBool = AtomicBool::new(false);
/// Requests for the page, and work for the thread of the window.
static REQUESTS: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
/// What the window currently shows.
static SHOWN: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

/// The page is there, but not in its place yet.
static NEW: AtomicBool = AtomicBool::new(false);
static ENDING: AtomicBool = AtomicBool::new(false);
thread_local! { static FRAME: Cell<Option<Frame>> = const { Cell::new(None) }; }
const BACKGROUND: u32 = 0xff181019;

fn post(message: u32) { let window = WINDOW.load(SeqCst); if window != 0 { unsafe { let _ = PostMessageW(Some(HWND(window as _)), message, WPARAM(0), LPARAM(0)); } } }

fn say(text: &[u8]) {
    let mut output = std::io::stdout().lock();
    let _ = output.write_all(text).and_then(|_| output.write_all(b"\n")).and_then(|_| output.flush());
}
fn tell(name: &str, params: Value) { say(json!({ "method": format!("helper.{name}"), "params": params }).to_string().as_bytes()); }

unsafe fn is_main(browser: *mut c_void) -> bool {
    let main = MAIN.load(SeqCst);
    unsafe { !main.is_null() && !browser.is_null() && at!(main, BROWSER, 10, fn() -> i32) == at!(browser, BROWSER, 10, fn() -> i32) }
}

extern "C" fn created(_: *mut c_void, browser: *mut c_void) {
    unsafe {
        let host = at!(browser, BROWSER, 1, fn() -> *mut c_void);
        lock(&HOSTS).push((at!(browser, BROWSER, 10, fn() -> i32), host as usize));
        if !MAIN.load(SeqCst).is_null() { done(browser); return; } // a popup

        MAIN.store(browser, SeqCst);
        MAIN_HOST.store(host, SeqCst);
        let observer = thing::<OBSERVER>(&[(0, message as *const c_void)]);
        let _registration = at!(host, HOST, 28, fn(*mut c_void) -> *mut c_void, observer); // kept, because letting go of it ends the messages
        NEW.store(true, SeqCst);
        post(WORK); // puts the page into its place
        tell("ready", json!({}));
    }
}

/// An answer or event of the page.
extern "C" fn message(_: *mut c_void, browser: *mut c_void, start: *const u8, length: usize) -> i32 {
    unsafe { say(std::slice::from_raw_parts(start, length)); done(browser); }
    1
}

extern "C" fn closing(_: *mut c_void, browser: *mut c_void) -> i32 {
    unsafe {
        // Popups have a window of their own, which CEF closes. The main one sits in this app's window.
        if is_main(browser) { CLOSING.store(true, SeqCst); }
        done(browser);
    }
    0
}

extern "C" fn closed(_: *mut c_void, browser: *mut c_void) {
    unsafe {
        let id = at!(browser, BROWSER, 10, fn() -> i32);
        let main = is_main(browser);
        let left = { let mut hosts = lock(&HOSTS); let host = hosts.iter().position(|host| host.0 == id).map(|index| hosts.remove(index).1); let left = hosts.len(); drop(hosts); if let Some(host) = host { done(host as *mut c_void); } left };

        if main {
            MAIN_HOST.store(std::ptr::null_mut(), SeqCst);
            done(MAIN.swap(std::ptr::null_mut(), SeqCst));
            tell("closed", json!({}));
        }
        done(browser);
        if left == 0 { quit(); }
    }
}

fn quit() { let _ = (|| -> Out { cef!("cef_quit_message_loop", fn(),); Ok(()) })(); }

unsafe fn read(text: *const Text) -> String {
    unsafe { text.as_ref().filter(|text| !text.start.is_null()).map(|text| String::from_utf16_lossy(std::slice::from_raw_parts(text.start, text.length))).unwrap_or_default() }
}

extern "C" fn address_changed(_: *mut c_void, browser: *mut c_void, frame: *mut c_void, url: *const Text) {
    unsafe {
        if is_main(browser) && at!(frame, FRAMES, 15, fn() -> i32) != 0 { lock(&SHOWN).0 = read(url); post(WORK); }
        done(frame);
        done(browser);
    }
}

extern "C" fn title_changed(_: *mut c_void, browser: *mut c_void, title: *const Text) {
    unsafe {
        if is_main(browser) { lock(&SHOWN).1 = read(title); post(WORK); }
        done(browser);
    }
}

/// Without this the engine looks for updates of its parts and leaves folders behind.
extern "C" fn arguments(_: *mut c_void, _: *const Text, command: *mut c_void) {
    unsafe { at!(command, COMMAND, 14, fn(*const Text), &utf16("disable-component-update")); done(command); }
}

// The window

fn utf16(text: impl AsRef<std::ffi::OsStr>) -> Text {
    use std::os::windows::ffi::OsStrExt;
    let text: &'static [u16] = Box::leak(text.as_ref().encode_wide().collect::<Vec<u16>>().into_boxed_slice());
    Text { start: text.as_ptr(), length: text.len(), free: std::ptr::null() }
}

/// Puts the page into the window below the address bar.
fn fit(area: RECT) {
    let host = MAIN_HOST.load(SeqCst);
    if host.is_null() || area.bottom <= area.top { return; }
    unsafe { let _ = MoveWindow(at!(host, HOST, 5, fn() -> HWND), area.left, area.top, area.right - area.left, area.bottom - area.top, true); }
}

fn act(act: Act) -> bool {
    let (main, host) = (MAIN.load(SeqCst), MAIN_HOST.load(SeqCst));
    unsafe {
        match act {
            Act::Close => {
                if CLOSING.load(SeqCst) || host.is_null() { return true; }
                at!(host, HOST, 1, fn(i32), 1); // asks the page to go; it then closes this window for good
            }
            Act::Gone => {
                CLOSING.store(true, SeqCst);
                if lock(&HOSTS).is_empty() { tell("closed", json!({})); quit(); }
            }
            Act::Work => {
                if let Some(frame) = FRAME.get() {
                    let shown = lock(&SHOWN).clone();
                    frame.show_address(&shown.0);
                    frame.show_title(&shown.1);
                    if !host.is_null() && NEW.swap(false, SeqCst) { fit(frame.inside()); }
                }
                if ENDING.load(SeqCst) { for (_, host) in lock(&HOSTS).clone() { at!(host as *mut c_void, HOST, 1, fn(i32), 1); } }
                loop {
                    let request = lock(&REQUESTS).pop_front();
                    match request { Some(request) if !host.is_null() => { at!(host, HOST, 26, fn(*const u8, usize) -> i32, request.as_ptr(), request.len()); } _ => break }
                }
            }
            Act::Back if !main.is_null() && at!(main, BROWSER, 2, fn() -> i32) != 0 => at!(main, BROWSER, 3, fn()),
            Act::Reload if !main.is_null() => at!(main, BROWSER, 7, fn()),
            Act::Go(url) if !main.is_null() && url.starts_with("http") => {
                let page = at!(main, BROWSER, 14, fn() -> *mut c_void);
                if !page.is_null() { at!(page, FRAMES, 13, fn(*const Text), &utf16(url)); done(page); }
            }
            Act::Size(area) => fit(area),
            Act::Moved if !host.is_null() => at!(host, HOST, 44, fn()),
            Act::Focus if !host.is_null() => at!(host, HOST, 4, fn(i32), 1),
            _ => {}
        }
    }
    false
}

/// Reads the requests of the main app until it is gone.
fn listen() {
    for line in std::io::stdin().lines().map_while(Result::ok) {
        if !line.contains("\"helper.") { lock(&REQUESTS).push_back(line); post(WORK); continue; }

        let request: Value = serde_json::from_str(&line).unwrap_or_default();
        match request["method"].as_str() {
            Some("helper.close") => { say(json!({ "id": request["id"], "result": {} }).to_string().as_bytes()); post(WM_CLOSE); }
            Some("helper.end") => break,
            _ => { lock(&REQUESTS).push_back(line); post(WORK); }
        }
    }

    // The app wants everything closed, or it has ended itself.
    ENDING.store(true, SeqCst);
    post(WORK);
    std::thread::sleep(Duration::from_secs(4));
    std::process::exit(1);
}

fn main_arguments() -> HMODULE { unsafe { GetModuleHandleW(None) }.unwrap_or_default() }

/// One of the engine's own processes: drawing, network and so on.
fn part(folder: &Path) -> Out<i32> {
    load(folder)?;
    let arguments = main_arguments();
    Ok(cef!("cef_execute_process", fn(*const HMODULE, *mut c_void, *mut c_void) -> i32, &arguments, std::ptr::null_mut(), std::ptr::null_mut()))
}

fn show() -> Out {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).map_err(fail)?;
    let start: Value = serde_json::from_str(&line).map_err(fail)?;
    let (text, number) = (|name: &str| start[name].as_str().unwrap_or_default().to_string(), |name: &str| start[name].as_i64().unwrap_or(0) as i32);
    let folder = text("folder");

    unsafe {
        std::env::set_var(FOLDER, &folder); // nothing else runs yet
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    load(Path::new(&folder))?;

    let settings = Settings {
        size: size_of::<Settings>(), no_sandbox: 1, subprocess: utf16(std::env::current_exe().map_err(fail)?), ignore_arguments: 1, root_cache: utf16(text("cache")), log_level: 99,
        resources: utf16(&folder), locales: utf16(Path::new(&folder).join("locales")), background: BACKGROUND, ..Default::default()
    };
    let (program, app) = (main_arguments(), thing::<APP>(&[(0, arguments as *const c_void)]));
    if cef!("cef_initialize", fn(*const HMODULE, *const Settings, *mut c_void, *mut c_void) -> i32, &program, &settings, app, std::ptr::null_mut()) == 0 { return broken("the engine did not start"); }

    let frame = Frame::create(Area { x: number("x"), y: number("y"), width: number("width"), height: number("height") }, act)?;
    FRAME.set(Some(frame));
    WINDOW.store(frame.window.0 as isize, SeqCst);

    LIFE_SPAN.store(thing::<LIFE>(&[(3, created as *const c_void), (4, closing as *const c_void), (5, closed as *const c_void)]), SeqCst);
    SCREEN.store(thing::<DISPLAY>(&[(0, address_changed as *const c_void), (1, title_changed as *const c_void)]), SeqCst);
    let client = thing::<CLIENT>(&[(4, get_display as *const c_void), (13, get_life_span as *const c_void)]);

    let inside = frame.inside();
    let place = WindowInfo { size: size_of::<WindowInfo>(), style: (WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS | WS_TABSTOP).0, bounds: [inside.left, inside.top, inside.right - inside.left, inside.bottom - inside.top], parent: frame.window, look: 2, ..Default::default() };
    let page = PageSettings { size: size_of::<PageSettings>(), background: BACKGROUND, ..Default::default() };
    // Without a cache folder everything of the page stays in memory.
    let made = cef!("cef_browser_host_create_browser", fn(*const WindowInfo, *mut c_void, *const Text, *const PageSettings, *mut c_void, *mut c_void) -> i32, &place, client, &utf16("about:blank"), &page, std::ptr::null_mut(), std::ptr::null_mut());
    if made == 0 { return broken("the engine made no page"); }

    std::thread::spawn(listen);
    cef!("cef_run_message_loop", fn(),);
    cef!("cef_shutdown", fn(),);
    Ok(())
}

/// True when this process was a part of CefSharp and is done.
pub fn run(arguments: &[String]) -> bool {
    if let Some(folder) = std::env::var_os(FOLDER) && arguments.iter().any(|argument| argument.starts_with("--type=")) {
        std::process::exit(part(Path::new(&folder)).unwrap_or(1));
    }
    if !arguments.iter().any(|argument| argument == SWITCH) { return false; }
    if let Err(error) = show() { tell("failed", json!({ "text": reason(&error) })); }
    true
}

#[cfg(test)]
mod checks {
    use super::*;

    /// The sizes in the headers of CEF 158.0.7.
    #[test]
    fn layouts() {
        assert_eq!([size_of::<Settings>(), size_of::<PageSettings>(), size_of::<WindowInfo>(), size_of::<Text>()], [496, 264, 112, 24]);
        assert_eq!([size_of::<Thing<APP>>(), size_of::<Thing<COMMAND>>()], [80, 208]);
        assert_eq!([size_of::<Thing<CLIENT>>(), size_of::<Thing<LIFE>>(), size_of::<Thing<DISPLAY>>(), size_of::<Thing<OBSERVER>>(), size_of::<Thing<BROWSER>>(), size_of::<Thing<HOST>>(), size_of::<Thing<FRAMES>>()], [200, 88, 144, 80, 208, 624, 248]);
    }
}
