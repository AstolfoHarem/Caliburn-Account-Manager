//! Lets several Roblox windows run at once by holding the lock Roblox uses to stop that.
//! One thread keeps the lock for as long as the app runs. When something else has it, the thread tries again every second.
use super::tools::lock;
use super::{Fail, log, paths, players, settings, ui};
use serde_json::{Value, json};
use std::fs::File;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, SetLastError, WAIT_ABANDONED, WAIT_OBJECT_0, WIN32_ERROR};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::core::HSTRING;

struct State { keeper: Option<JoinHandle<()>>, asked: u64, answered: u64, ended: bool, active: bool, blocker: &'static str }

static STATE: Mutex<State> = Mutex::new(State { keeper: None, asked: 0, answered: 0, ended: false, active: false, blocker: "" });
static WAKE: Condvar = Condvar::new();
/// The names of the lock and of the original account manager, which holds the same one. Tests use others.
static NAMES: Mutex<Option<(String, String)>> = Mutex::new(None);
/// The lock itself, so a test can take it away.
pub static HELD: AtomicIsize = AtomicIsize::new(0);
static COOKIES: Mutex<(Option<File>, Option<Instant>)> = Mutex::new((None, None));
static NEXT_WARNING: Mutex<Option<Instant>> = Mutex::new(None);

pub fn use_names(name: &str, old_manager: &str) { *lock(&NAMES) = Some((name.into(), old_manager.into())) }

fn names() -> (String, String) {
    let own = || if cfg!(test) { (format!("CaliburnTest{}", std::process::id()), "CaliburnNoManager".into()) } else { ("ROBLOX_singletonMutex".into(), "Roblox Account Manager".into()) };
    lock(&NAMES).clone().unwrap_or_else(own)
}

fn wanted() -> bool { settings::on("General", "EnableMultiRbx") }
#[cfg(test)]
pub fn active() -> bool { lock(&STATE).active }
/// What has the lock instead: roblox, manager, other, or nothing.
pub fn blocker() -> &'static str { lock(&STATE).blocker }
/// The old manager keeps it on for everyone while it is open.
pub fn works() -> bool { let state = lock(&STATE); state.active || state.blocker == "manager" }
pub fn view() -> Value { let state = lock(&STATE); json!({ "active": state.active, "blocker": state.blocker }) }
pub fn reason() -> &'static str { if blocker() == "roblox" { "It turns on when Roblox is closed" } else { "Another program is blocking it" } }

/// Follows the setting right away. Returns false when several windows can't be used.
pub fn update() -> bool {
    {
        let mut state = lock(&STATE);

        // A lock belongs to the thread that took it, so it can't be taken from here.
        if state.keeper.is_none() {
            state.ended = false;
            state.keeper = Some(std::thread::spawn(keep));
        }

        state.asked += 1;
        let mine = state.asked;
        WAKE.notify_all();
        while state.answered < mine { state = WAKE.wait(state).unwrap_or_else(PoisonError::into_inner) }
    }

    works() || !wanted()
}

pub fn stop() {
    let keeper = { let mut state = lock(&STATE); state.ended = true; WAKE.notify_all(); state.keeper.take() };
    if let Some(keeper) = keeper { let _ = keeper.join(); }
}

fn keep() {
    let mut mine: Option<Lock> = None;

    loop {
        let (asked, ended) = { let state = lock(&STATE); (state.asked, state.ended) };
        let wanted = !ended && wanted();

        let step = super::ui::guarded(|| {
            if mine.as_ref().is_some_and(|mine| !wanted || !mine.held()) {
                if wanted {
                    log::warn("Multi Roblox lost its lock, taking it again");
                    std::mem::forget(mine.take()); // its number may belong to something else by now
                }
                mine = None;
            }

            let mut blocker = "";

            if wanted && mine.is_none() {
                mine = Lock::take();
                if mine.is_none() && close_tray() { mine = Lock::take() }
                if mine.is_none() { blocker = find_blocker() }
            }

            if !ended { hold_cookies() }
            Ok(blocker)
        });

        let blocker = step.unwrap_or_else(|error: Fail| { log::error("Multi Roblox", &error); if wanted && mine.is_none() { "other" } else { "" } });

        let (changed, waited) = {
            let mut state = lock(&STATE);
            let result = (state.active != mine.is_some() || state.blocker != blocker, !state.blocker.is_empty());
            state.active = mine.is_some();
            state.blocker = blocker;
            state.answered = asked;
            WAKE.notify_all();
            result
        };

        if changed && !ended {
            log::info(&if mine.is_some() { "Multi Roblox is on".into() } else if blocker.is_empty() { "Multi Roblox is off".into() } else { format!("Multi Roblox is waiting: {blocker}") });
            ui::push("multi", view());
            if mine.is_some() && waited { ui::good("Multi Roblox is on") }
        }

        if ended { return }
        let state = lock(&STATE);
        if state.asked == asked && !state.ended { drop(WAKE.wait_timeout(state, Duration::from_secs(1)).unwrap_or_else(PoisonError::into_inner)) }
    }
}

/// The lock, held by the thread that made this.
struct Lock(HANDLE);

impl Lock {
    fn take() -> Option<Self> {
        unsafe {
            SetLastError(WIN32_ERROR(0));
            let handle = CreateMutexW(None, true, &HSTRING::from(names().0)).ok()?;

            // It can exist without belonging to anyone, or belong to a program that crashed.
            if GetLastError() == ERROR_ALREADY_EXISTS && !Self::enter(handle) { let _ = CloseHandle(handle); return None }

            HELD.store(handle.0 as isize, Ordering::Relaxed);
            Some(Lock(handle))
        }
    }

    unsafe fn enter(handle: HANDLE) -> bool { matches!(unsafe { WaitForSingleObject(handle, 0) }, WAIT_OBJECT_0 | WAIT_ABANDONED) }

    /// False when another tool closed the lock behind our back.
    fn held(&self) -> bool { unsafe { Self::enter(self.0) && ReleaseMutex(self.0).is_ok() } }
}

impl Drop for Lock {
    fn drop(&mut self) {
        HELD.store(0, Ordering::Relaxed);
        unsafe { let _ = ReleaseMutex(self.0); let _ = CloseHandle(self.0); }
    }
}

fn find_blocker() -> &'static str {
    if !players::processes(&names().1).is_empty() { "manager" } else if !players::every().is_empty() { "roblox" } else { "other" }
}

/// Roblox starts with Windows and stays in the tray after its window is closed. There it has the lock without playing anything.
/// Returns true when something was closed.
pub fn close_tray() -> bool {
    if !settings::on("General", "CloseTrayRoblox") { return false }
    let mut idle = players::every();
    idle.retain(|player| player.idle());

    for player in &idle {
        player.kill("it was only in the tray");
        player.wait(2000);
    }

    !idle.is_empty()
}

/// Before an account starts: nothing in the tray that could catch the start, and the lock in place.
pub fn prepare() {
    if !wanted() { return }
    close_tray();
    if update() || blocker() == "roblox" && players::all().is_empty() { return }

    {
        let mut next = lock(&NEXT_WARNING);
        if next.is_some_and(|next| Instant::now() < next) { return }
        *next = Some(Instant::now() + Duration::from_secs(60));
    }

    ui::toast("warn", reason(), Some("Multi Roblox is not on"));
}

/// Roblox error 773 comes from several windows sharing one cookie file. Holding it open keeps them from doing so.
fn hold_cookies() {
    use std::os::windows::fs::OpenOptionsExt;

    let mut cookies = lock(&COOKIES);
    if cookies.0.is_some() || cookies.1.is_some_and(|next| Instant::now() < next) { return }
    let first = cookies.1.is_none();
    cookies.1 = Some(Instant::now() + Duration::from_secs(5));

    let file = paths::roblox_data().join("LocalStorage").join("RobloxCookies.dat");
    if !file.exists() || paths::no_773_fix().exists() { if first { log::info("The 773 fix is off") } return }

    match File::options().read(true).write(true).share_mode(0).open(file) {
        Ok(open) => { cookies.0 = Some(open); log::info("The 773 fix is on") }
        Err(_) => if first { log::info("The 773 fix waits, the file is in use") },
    }
}

#[cfg(test)]
pub fn holds_cookies() -> bool { lock(&COOKIES).0.is_some() }
pub fn release_cookies() { *lock(&COOKIES) = (None, None) }
