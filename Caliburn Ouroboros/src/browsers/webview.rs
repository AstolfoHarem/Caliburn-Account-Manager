//! The browser engine that comes with Windows. Every window gets a private profile that is gone when it closes, and a thread of its own.
use super::devtools::{cookie, cookie_in, cookies, evaluate, result};
use super::process::unique;
use super::window::{Act, END, Frame, WORK};
use super::wire::{broken, fail, lock, reason};
use super::{Area, Session};
use crate::core::{Fail, Out, log, paths};
use serde_json::Value;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, MSG, PostMessageW, PostQuitMessage, TranslateMessage};
use windows::core::{BOOL, HRESULT, HSTRING, Interface, PCWSTR, PWSTR, s};

// Starting the engine. Microsoft's WebView2Loader.dll does the same; without it there is no extra file next to the app.

fn engine() -> Option<PathBuf> {
    let file = |folder: PathBuf| Some(folder.join(r"EBWebView\x64\EmbeddedBrowserWebView.dll")).filter(|file| file.is_file());
    if let Some(own) = std::env::var_os("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER") { return file(own.into()); }

    const ID: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    [(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft"), (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft"), (HKEY_CURRENT_USER, r"Software\Microsoft")].into_iter()
        .find_map(|(hive, path)| super::registry_text(hive, &format!(r"{path}\EdgeUpdate\ClientState\{ID}"), "EBWebView", 0).and_then(|folder| file(folder.into())))
}

/// Same arguments as the official loader: check for a running one, installed runtime, data folder, options, answer.
type Create = unsafe extern "system" fn(bool, i32, PCWSTR, *mut core::ffi::c_void, *mut core::ffi::c_void) -> HRESULT;

fn create_environment(handler: &ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler) -> Out {
    let Some(file) = engine() else { return crate::core::problem("The Microsoft Edge WebView2 Runtime is missing. Install it or pick another browser") };

    let options = CoreWebView2EnvironmentOptions::default();
    unsafe {
        options.set_additional_browser_arguments("--autoplay-policy=no-user-gesture-required --disable-features=msSmartScreenProtection".into());
        let options: ICoreWebView2EnvironmentOptions = options.into();
        let library = LoadLibraryExW(&HSTRING::from(file.as_os_str()), None, LOAD_WITH_ALTERED_SEARCH_PATH).map_err(fail)?;
        let Some(create) = GetProcAddress(library, s!("CreateWebViewEnvironmentWithOptionsInternal")) else { return broken("this WebView2 runtime is unknown") };
        let create: Create = std::mem::transmute(create);
        create(true, 0, PCWSTR(HSTRING::from(paths::webview().as_os_str()).as_ptr()), options.as_raw(), handler.as_raw()).ok().map_err(fail)
    }
}

// The thread of a window

type Job = Box<dyn FnOnce(&Inside) + Send>;
type Queue = Arc<Mutex<VecDeque<Job>>>;

/// Everything that only the thread of the window may touch.
struct Inside { controller: OnceCell<ICoreWebView2Controller>, core: OnceCell<ICoreWebView2>, frame: Cell<Option<Frame>>, loading: RefCell<Vec<Sender<()>>> }

fn text(get: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> String {
    let mut value = PWSTR::null();
    if get(&mut value).is_err() || value.is_null() { return String::new(); }
    unsafe { let text = value.to_string().unwrap_or_default(); CoTaskMemFree(Some(value.0 as _)); text }
}

impl Inside {
    fn act(&self, act: Act, queue: &Queue) -> bool {
        unsafe {
            match act {
                Act::Work => loop { let job = lock(queue).pop_front(); match job { Some(job) => job(self), None => break } },
                Act::Gone => { if let Some(controller) = self.controller.get() { let _ = controller.Close(); } PostQuitMessage(0); }
                Act::Close => return true,
                _ => {
                    let (Some(controller), Some(core)) = (self.controller.get(), self.core.get()) else { return false };
                    let _ = match act {
                        Act::Back => { let mut can = BOOL(0); core.CanGoBack(&mut can).and_then(|_| if can.as_bool() { core.GoBack() } else { Ok(()) }) }
                        Act::Reload => core.Reload(),
                        Act::Go(url) if url.starts_with("http") => core.Navigate(&HSTRING::from(url)),
                        Act::Size(area) => controller.SetBounds(area),
                        Act::Moved => controller.NotifyParentWindowPositionChanged(),
                        Act::Focus => controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC),
                        _ => Ok(()),
                    };
                }
            }
        }
        false
    }

    /// The engine is ready: puts the page into the window.
    fn ready(self: &Rc<Self>, controller: ICoreWebView2Controller) -> windows::core::Result<()> {
        let Some(frame) = self.frame.get() else { return Ok(()) };
        unsafe {
            let core = controller.CoreWebView2()?;
            let settings: ICoreWebView2Settings4 = core.Settings()?.cast()?;
            settings.SetIsPasswordAutosaveEnabled(false)?;
            settings.SetIsGeneralAutofillEnabled(false)?;
            if let Ok(controller) = controller.cast::<ICoreWebView2Controller2>() { let _ = controller.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: 24, G: 16, B: 25 }); }

            let mut token = 0;
            core.add_SourceChanged(&SourceChangedEventHandler::create(Box::new(move |core, _| { if let Some(core) = core { frame.show_address(&text(|value| core.Source(value))); } Ok(()) })), &mut token)?;
            core.add_DocumentTitleChanged(&DocumentTitleChangedEventHandler::create(Box::new(move |core, _| { if let Some(core) = core { frame.show_title(&text(|value| core.DocumentTitle(value))); } Ok(()) })), &mut token)?;
            let inside = Rc::downgrade(self);
            core.add_NavigationCompleted(&NavigationCompletedEventHandler::create(Box::new(move |_, _| {
                if let Some(inside) = inside.upgrade() { for waiting in inside.loading.take() { let _ = waiting.send(()); } }
                Ok(())
            })), &mut token)?;

            controller.SetBounds(frame.inside())?;
            controller.SetIsVisible(true)?;
            let _ = self.controller.set(controller);
            let _ = self.core.set(core);
        }
        Ok(())
    }

    /// Asks for the engine and then for a private profile. The answer comes through `opened`.
    fn start(self: &Rc<Self>, window: HWND, opened: Sender<Out>) -> Out {
        let inside = self.clone();
        create_environment(&CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |status, environment| {
            let failed = opened.clone();
            let work = move || -> windows::core::Result<()> {
                status?;
                let environment: ICoreWebView2Environment10 = environment.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_POINTER))?.cast()?;
                unsafe {
                    let options = environment.CreateCoreWebView2ControllerOptions()?;
                    options.SetProfileName(&HSTRING::from(format!("b{}", &unique()[..19])))?;
                    options.SetIsInPrivateModeEnabled(true)?;
                    environment.CreateCoreWebView2ControllerWithOptions(window, &options, &CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |status, controller| {
                        let done = status.and_then(|_| match controller { Some(controller) => inside.ready(controller), None => Err(windows::Win32::Foundation::E_POINTER.into()) });
                        let _ = opened.send(done.map_err(fail));
                        Ok(())
                    })))
                }
            };
            if let Err(error) = work() { let _ = failed.send(Err(fail(error))); }
            Ok(())
        })))
    }
}

fn run_window(area: Area, queue: Queue, closed: Arc<AtomicBool>, window: Sender<isize>, opened: Sender<Out>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let inside = Rc::new(Inside { controller: OnceCell::new(), core: OnceCell::new(), frame: Cell::new(None), loading: RefCell::default() });
        let (hearing, jobs, gone) = (inside.clone(), queue.clone(), closed.clone());

        match Frame::create(area, move |act| { if matches!(act, Act::Gone) { gone.store(true, Ordering::SeqCst); } hearing.act(act, &jobs) }) {
            Ok(frame) => {
                inside.frame.set(Some(frame));
                let _ = window.send(frame.window.0 as isize);
                if let Err(error) = inside.start(frame.window, opened.clone()) { let _ = opened.send(Err(error)); }
                drop(opened);

                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).as_bool() { let _ = TranslateMessage(&message); DispatchMessageW(&message); }
            }
            Err(error) => { let _ = opened.send(Err(error)); }
        }

        // Whoever still waits for an answer stops waiting, because the senders go with this.
        closed.store(true, Ordering::SeqCst);
        inside.loading.take();
        lock(&queue).clear();
        drop(inside);
        CoUninitialize();
    }
}

pub struct WebView { window: isize, queue: Queue, closed: Arc<AtomicBool> }

impl WebView {
    pub fn open(area: Area) -> Out<WebView> {
        let (queue, closed) = (Queue::default(), Arc::new(AtomicBool::new(false)));
        let ((found, window), (opened, open)) = (channel(), channel());
        let (jobs, gone) = (queue.clone(), closed.clone());
        std::thread::spawn(move || run_window(area, jobs, gone, found, opened));

        let view = WebView { window: window.recv_timeout(Duration::from_secs(30)).unwrap_or(0), queue, closed };
        match view.wait(&open, 90) {
            Ok(Ok(())) => Ok(view),
            Ok(Err(_)) | Err(_) if view.window != 0 && view.closed() => Err(Fail::Cancelled), // the user closed it while it was loading
            Ok(Err(error)) | Err(error) => { view.end(); Err(error) }
        }
    }

    fn post(&self, message: u32) { if self.window != 0 { unsafe { let _ = PostMessageW(Some(HWND(self.window as _)), message, WPARAM(0), LPARAM(0)); } } }
    fn end(&self) { self.post(END); }

    fn wait<T>(&self, answer: &std::sync::mpsc::Receiver<T>, seconds: u64) -> Out<T> {
        let until = Instant::now() + Duration::from_secs(seconds);
        loop {
            match answer.recv_timeout(Duration::from_millis(200)) {
                Ok(answer) => return Ok(answer),
                Err(RecvTimeoutError::Disconnected) => return broken("the browser is closed"),
                Err(_) if self.closed() => return broken("the browser is closed"),
                Err(_) if Instant::now() > until => return broken("the browser does not answer"),
                Err(_) => {}
            }
        }
    }

    /// Runs something on the thread of the window.
    fn on_window(&self, job: impl FnOnce(&Inside) + Send + 'static) { lock(&self.queue).push_back(Box::new(job)); self.post(WORK); }

    fn ask(&self, method: &'static str, params: Value, seconds: u64) -> Out<Value> {
        let (sender, answer) = channel::<Out<Value>>();
        self.on_window(move |inside| {
            let Some(core) = inside.core.get() else { return };
            let failed = sender.clone();
            let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, json| {
                let _ = sender.send(status.map_err(|error| fail(format!("{method}: {error}"))).and_then(|_| serde_json::from_str(&json).map_err(fail)));
                Ok(())
            }));
            if let Err(error) = unsafe { core.CallDevToolsProtocolMethod(&HSTRING::from(method), &HSTRING::from(params.to_string()), &done) } { let _ = failed.send(Err(fail(error))); }
        });
        self.wait(&answer, seconds)?
    }
}

impl Session for WebView {
    fn closed(&self) -> bool { self.closed.load(Ordering::SeqCst) }

    fn go(&self, url: &str) -> Out {
        let (sender, loaded) = channel();
        let url = HSTRING::from(url);
        self.on_window(move |inside| {
            let Some(core) = inside.core.get() else { return };
            inside.loading.borrow_mut().push(sender);
            if unsafe { core.Navigate(&url) }.is_err() { inside.loading.take(); }
        });
        match self.wait(&loaded, 60) {
            Err(error) if self.closed() => Err(error),
            Err(error) => { log::warn(&format!("The page did not finish loading: {}", reason(&error))); Ok(()) }
            Ok(()) => Ok(()),
        }
    }

    fn run(&self, script: &str) -> Out<String> {
        match self.ask("Runtime.evaluate", evaluate(script), 120) {
            Ok(answer) => Ok(result(&answer)),
            Err(error) if self.closed() => Err(error),
            Err(error) => { log::warn(&format!("Script: {}", reason(&error))); Ok(String::new()) }
        }
    }

    fn set_cookie(&self, value: &str) -> Out { self.ask("Network.setCookie", cookie(value), 30).map(|_| ()) }
    fn cookie(&self) -> Out<Option<String>> { Ok(cookie_in(&self.ask("Network.getCookies", cookies(), 30)?)) }
    fn close(&self) { self.end(); }

    fn finish(&self) {
        for _ in 0..60 { if self.closed() { return; } std::thread::sleep(Duration::from_millis(50)); }
    }
}

