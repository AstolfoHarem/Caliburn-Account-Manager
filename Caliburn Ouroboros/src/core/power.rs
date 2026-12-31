//! What a Roblox may use while its window is not in use: sound, power and processor time. Also writes the names on the windows.
use super::account::Account;
use super::players::{self, Handle, NAMED, Player};
use super::tools::lock;
use super::{Out, afk, log, settings};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::*;
use windows::core::Interface;

/// The most processor time an account may use, in percent of the whole PC like in the Task Manager.
pub const LIMIT: &str = "CpuLimit";

#[derive(Default)]
struct Applied { opened: bool, saving: bool, limit: f64, job: Option<Handle> }

#[derive(Default)]
struct State { windows: HashMap<u32, Applied>, quiet: Vec<u32>, next_sound: Option<Instant> }

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn on(name: &str) -> bool { settings::on("Performance", name) }

pub fn limit_of(account: &Account) -> f64 { account.field(LIMIT).trim().parse::<f64>().ok().filter(|limit| limit.is_finite() && *limit > 0.0).map_or(0.0, |limit| limit.clamp(0.5, 100.0)) }

/// Called every second.
pub fn tick(players: &[Arc<Player>]) {
    // A window that only gets a key press for a moment stays as it is.
    if afk::pressing() || super::stage::peeking() { return }
    let front = players::in_front();
    let mut state = lock(&STATE);
    // Some may still be slowed down by a copy of the app that was ended before it could undo that. Nobody knows which, so all are set once.
    let first = state.is_none();
    let left = first && on("Saving");
    let State { windows, quiet, next_sound } = state.get_or_insert_default();
    windows.retain(|id, _| players.iter().any(|player| player.id == *id));

    for player in players {
        // The settings do not count for every window. One they stopped to count for goes back to normal here.
        let obeys = player.obeys();
        let account = player.account().filter(|_| obeys);
        let applied = windows.entry(player.id).or_default();

        player.name(account.as_deref().and_then(name_of).as_deref());

        // Without a window yet it is still loading, and would only take longer.
        applied.opened = applied.opened || player.has_window();
        let saving = applied.opened && obeys && player.id != front && (on("SavePower") || player.is_minimized() && super::account_control::minimizes(player));
        if saving != applied.saving || left {
            applied.saving = saving;
            if let Err(error) = save_power(player.id, saving) { log::warn(&format!("Efficiency mode of Roblox {}: {error}", player.id)) }
        }

        let limit = account.as_deref().map_or(0.0, limit_of);
        if limit != applied.limit {
            applied.limit = limit;
            if let Err(error) = hold_back(player.id, limit, &mut applied.job) { log::warn(&format!("Processor limit of Roblox {}: {error}", player.id)) }
        }
    }

    // Noted once until the last Roblox is closed, not at every change.
    let saving = windows.values().any(|applied| applied.saving) || on("Saving") && !left && !players.is_empty();
    if saving != on("Saving") { settings::set("Performance", "Saving", if saving { "true" } else { "false" }) }

    // Sounds. A game can open a new one at any time, so they are looked at again now and then.
    let ours = on("Muted");
    if !on("MuteBackground") && !ours { return }
    let wanted: Vec<u32> = if on("MuteBackground") { players.iter().filter(|player| player.id != front && player.obeys()).map(|player| player.id).collect() } else { vec![] };
    // One that was closed while it was muted keeps its place in the volume mixer for a moment. Windows gives the next Roblox the same sound, so it is turned on there too.
    let closed: Vec<u32> = quiet.iter().copied().filter(|id| players.iter().all(|player| player.id != *id)).collect();
    if players.is_empty() && closed.is_empty() { return }
    if wanted == *quiet && next_sound.is_some_and(|next| Instant::now() < next) { return }
    *next_sound = Some(Instant::now() + Duration::from_secs(4));
    let before = std::mem::replace(quiet, wanted.clone());

    if !wanted.is_empty() { settings::set("Performance", "Muted", "true") }
    // Whoever turned the sound of another one off in Windows wants it that way.
    let all: Vec<u32> = players.iter().filter(|player| first || player.obeys() || before.contains(&player.id)).map(|player| player.id).chain(closed).collect();
    let found = match mute(&all, &wanted) { Ok(found) => found, Err(error) => return log::warn(&format!("Muting: {error}")) };
    // Only when a sound was really turned on again. Without any it waits for the next Roblox.
    if found > 0 && wanted.is_empty() && !on("MuteBackground") { settings::set("Performance", "Muted", "false") }
}

/// Everything goes back to normal when the app closes.
pub fn end(players: &[Arc<Player>]) {
    let Some(State { mut windows, quiet, .. }) = lock(&STATE).take() else { return };

    for player in players {
        player.name(None);
        let Some(applied) = windows.get_mut(&player.id) else { continue };
        if applied.saving { let _ = save_power(player.id, false); }
        if applied.limit > 0.0 { let _ = hold_back(player.id, 0.0, &mut applied.job); }
    }

    settings::set("Performance", "Saving", "false");
    if on("Muted") && mute(&players.iter().filter(|player| player.obeys()).map(|player| player.id).chain(quiet).collect::<Vec<_>>(), &[]).is_ok_and(|found| found > 0) { settings::set("Performance", "Muted", "false") }
}

/// What is written on the window of an account.
pub fn name_of(account: &Account) -> Option<String> {
    if !settings::on("General", "WindowNames") { return None }
    let (user, alias) = account.read(|data| (data.username.clone(), data.alias.trim().to_string()));

    Some(NAMED.to_string() + &match (settings::on("General", "HideUsernames"), alias.is_empty()) {
        (true, true) => return None,
        (true, false) => alias,
        (false, true) => user,
        (false, false) => format!("{alias} ({user})"),
    })
}

/// The efficiency mode of Windows: slower, cooler cores, behind everything else, and its memory is the first to be put aside.
fn save_power(id: u32, on: bool) -> Out {
    let process = Handle::open(id, PROCESS_SET_INFORMATION)?;
    let speed = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;
    // Without a mask Windows decides again by itself.
    let power = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: if on { speed } else { 0 }, StateMask: if on { speed } else { 0 } };
    let memory = MEMORY_PRIORITY_INFORMATION { MemoryPriority: if on { MEMORY_PRIORITY_LOW } else { MEMORY_PRIORITY_NORMAL } };

    unsafe {
        SetProcessInformation(process.0, ProcessPowerThrottling, &power as *const _ as _, size_of_val(&power) as u32)?;
        SetProcessInformation(process.0, ProcessMemoryPriority, &memory as *const _ as _, size_of_val(&memory) as u32)?;
        SetPriorityClass(process.0, if on { BELOW_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS })?;
    }
    Ok(())
}

/// Windows keeps the process under this limit. 0 takes it off again.
fn hold_back(id: u32, percent: f64, job: &mut Option<Handle>) -> Out {
    unsafe {
        if job.is_none() {
            if percent <= 0.0 { return Ok(()) }
            let process = Handle::open(id, PROCESS_SET_QUOTA | PROCESS_TERMINATE)?;
            let new = Handle(CreateJobObjectW(None, None)?);
            AssignProcessToJobObject(new.0, process.0)?;
            *job = Some(new);
        }

        let Some(job) = job else { return Ok(()) };
        let mut rate = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION::default();
        if percent > 0.0 {
            rate.ControlFlags = JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP;
            rate.Anonymous.CpuRate = (percent * 100.0).round().clamp(1.0, 10_000.0) as u32;
        }
        Ok(SetInformationJobObject(job.0, JobObjectCpuRateControlInformation, &rate as *const _ as _, size_of_val(&rate) as u32)?)
    }
}

/// Mutes these processes and turns the sound of the others on again, on every device that plays sound. Returns how many sounds there were.
fn mute(all: &[u32], quiet: &[u32]) -> Out<usize> {
    struct Com;
    impl Drop for Com { fn drop(&mut self) { unsafe { CoUninitialize() } } }

    unsafe {
        let mut found = 0;
        let _com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok().then_some(Com);
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;

        for device in 0..devices.GetCount()? {
            let Ok(manager) = devices.Item(device).and_then(|device| device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)) else { continue };
            let sessions = manager.GetSessionEnumerator()?;

            for index in 0..sessions.GetCount()? {
                let Ok(session) = sessions.GetSession(index) else { continue };
                let Ok(id) = session.cast::<IAudioSessionControl2>().and_then(|session| session.GetProcessId()) else { continue };
                if !all.contains(&id) { continue }
                let volume: ISimpleAudioVolume = session.cast()?;
                let wanted = quiet.contains(&id);
                if volume.GetMute()?.as_bool() != wanted { volume.SetMute(wanted, std::ptr::null())? }
                found += 1;
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
pub fn is_muted(id: u32) -> Option<bool> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let manager: IAudioSessionManager2 = devices.GetDefaultAudioEndpoint(eRender, eConsole).ok()?.Activate(CLSCTX_ALL, None).ok()?;
        let sessions = manager.GetSessionEnumerator().ok()?;
        (0..sessions.GetCount().ok()?).find_map(|index| {
            let session = sessions.GetSession(index).ok()?;
            if session.cast::<IAudioSessionControl2>().ok()?.GetProcessId().ok()? != id { return None }
            Some(session.cast::<ISimpleAudioVolume>().ok()?.GetMute().ok()?.as_bool())
        })
    }
}

/// As if the app had been ended without a chance to clean up.
#[cfg(test)]
pub fn forget() { *lock(&STATE) = None }
