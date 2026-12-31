//! What a Roblox may use while its window is not in use: sound, power and processor time. Also writes the names on the windows.
use super::account::Account;
use super::players::{self, Handle, NAMED, Player};
use super::tools::lock;
use super::{Out, afk, log, settings};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoIncrementMTAUsage, CoTaskMemFree};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::*;
use windows::core::Interface;

/// The most processor time an account may use, in percent of the whole PC like in the Task Manager.
pub const LIMIT: &str = "CpuLimit";

#[derive(Default)]
struct Applied { opened: bool, saving: bool, limit: f64, job: Option<Handle> }

#[derive(Default)]
struct State { windows: HashMap<u32, Applied>, quiet: Vec<u32>, heard: Vec<u32>, kept: Vec<Quiet>, next_sound: Option<Instant> }

/// A sound this app turned off. Windows remembers that for the next Roblox, also when this one is gone, and can only be told otherwise through the same sound. So the last one of each kind is kept.
struct Quiet { kind: String, volume: ISimpleAudioVolume }
// Only used by threads without a window. They share everything of this kind.
unsafe impl Send for Quiet {}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The app is closing. A round that was still going on must not mute or slow down anything again.
static ENDED: AtomicBool = AtomicBool::new(false);

fn on(name: &str) -> bool { settings::on("Performance", name) }

pub fn limit_of(account: &Account) -> f64 { account.field(LIMIT).trim().parse::<f64>().ok().filter(|limit| limit.is_finite() && *limit > 0.0).map_or(0.0, |limit| limit.clamp(0.5, 100.0)) }

/// Called every second.
pub fn tick(players: &[Arc<Player>]) {
    // A window that only gets a key press for a moment stays as it is.
    if afk::pressing() || super::stage::peeking() { return }
    let front = players::in_front();
    let mut state = lock(&STATE);
    if ENDED.load(Ordering::Acquire) { return }
    // Some may still be slowed down by a copy of the app that was ended before it could undo that. Nobody knows which, so all are set once.
    let first = state.is_none();
    let left = first && on("Saving");
    let State { windows, quiet, heard, kept, next_sound } = state.get_or_insert_default();
    windows.retain(|id, _| players.iter().any(|player| player.id == *id));
    heard.retain(|id| players.iter().any(|player| player.id == *id));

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
    if players.is_empty() && (on("MuteBackground") || kept.is_empty()) { return }
    if wanted == *quiet && next_sound.is_some_and(|next| Instant::now() < next) { return }
    *next_sound = Some(Instant::now() + Duration::from_secs(4));
    let before = std::mem::replace(quiet, wanted.clone());

    if !wanted.is_empty() { settings::set("Performance", "Muted", "true") }
    // Whoever turned the sound of another one off in Windows wants it that way. Only a new one gets its sound once, because it starts muted when this app muted the one before.
    let all: Vec<u32> = players.iter().filter(|player| player.obeys() || before.contains(&player.id) || ours && !heard.contains(&player.id)).map(|player| player.id).collect();
    let mut found = vec![];
    let done = mute(&all, &wanted, kept, &mut found);
    for id in &found { if !heard.contains(id) { heard.push(*id) } }
    if let Err(error) = done { return log::warn(&format!("Muting: {error}")) }
    if !wanted.is_empty() || on("MuteBackground") { return }
    turn_on(kept);
    // Only when one that runs has its sound again. Without any it waits for the next Roblox.
    if !found.is_empty() { settings::set("Performance", "Muted", "false") }
}

/// Everything goes back to normal when the app closes.
pub fn end(players: &[Arc<Player>]) {
    let mut state = lock(&STATE);
    ENDED.store(true, Ordering::Release);
    let Some(State { mut windows, quiet, heard, mut kept, .. }) = state.take() else { return };

    for player in players {
        player.name(None);
        let Some(applied) = windows.get_mut(&player.id) else { continue };
        if applied.saving { let _ = save_power(player.id, false); }
        if applied.limit > 0.0 { let _ = hold_back(player.id, 0.0, &mut applied.job); }
    }

    settings::set("Performance", "Saving", "false");
    if !on("Muted") { return }
    let all: Vec<u32> = players.iter().filter(|player| player.obeys() || !heard.contains(&player.id)).map(|player| player.id).chain(quiet).collect();
    let done = std::thread::scope(|scope| scope.spawn(|| {
        let mut found = vec![];
        let done = mute(&all, &[], &mut kept, &mut found);
        if let Err(error) = &done { log::warn(&format!("Turning the sound on again: {error}")) }
        turn_on(&mut kept);
        !found.is_empty() && done.is_ok()
    }).join());
    if done.unwrap_or(false) { settings::set("Performance", "Muted", "false") }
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

/// Mutes the quiet ones of these processes and turns the sound of the others on again, on every device that plays sound. Notes which ones had a sound. One that does not work does not stop the others.
fn mute(all: &[u32], quiet: &[u32], kept: &mut Vec<Quiet>, found: &mut Vec<u32>) -> Out {
    // What is kept has to stay usable between two rounds.
    static SHARED: OnceLock<bool> = OnceLock::new();
    let mut result = Ok(());

    unsafe {
        SHARED.get_or_init(|| CoIncrementMTAUsage().is_ok());
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;

        for device in 0..devices.GetCount()? {
            let Ok(sessions) = devices.Item(device).and_then(|device| device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)).and_then(|manager| manager.GetSessionEnumerator()) else { continue };

            for index in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(session) = sessions.GetSession(index).and_then(|session| session.cast::<IAudioSessionControl2>()) else { continue };
                let Ok(id) = session.GetProcessId() else { continue };
                if !all.contains(&id) { continue }
                let wanted = quiet.contains(&id);
                match switch(&session, wanted) { Ok(volume) => { if wanted { keep(&session, volume, kept) } found.push(id) } Err(error) => result = Err(error.into()) }
            }
        }
    }
    result
}

unsafe fn switch(session: &IAudioSessionControl2, quiet: bool) -> windows::core::Result<ISimpleAudioVolume> {
    unsafe {
        let volume: ISimpleAudioVolume = session.cast()?;
        if volume.GetMute()?.as_bool() != quiet { volume.SetMute(quiet, std::ptr::null())? }
        Ok(volume)
    }
}

unsafe fn keep(session: &IAudioSessionControl2, volume: ISimpleAudioVolume, kept: &mut Vec<Quiet>) {
    unsafe {
        // The same for every Roblox of this version on this device
        let Ok(name) = session.GetSessionIdentifier() else { return };
        let kind = name.to_string().unwrap_or_default();
        CoTaskMemFree(Some(name.0 as _));
        match kept.iter_mut().find(|one| one.kind == kind) { Some(one) => one.volume = volume, None => kept.push(Quiet { kind, volume }) }
    }
}

/// Turns on what was muted, also of a Roblox that is gone. Windows needs a few seconds to write that down.
fn turn_on(kept: &mut Vec<Quiet>) { for one in kept.drain(..) { let _ = unsafe { one.volume.SetMute(false, std::ptr::null()) }; } }

#[cfg(test)]
pub fn is_muted(id: u32) -> Option<bool> {
    unsafe {
        let _ = CoIncrementMTAUsage();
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

/// Somebody mutes it in the volume mixer of Windows.
#[cfg(test)]
pub fn mute_by_hand(id: u32) { mute(&[id], &[id], &mut vec![], &mut vec![]).unwrap() }

/// As if the app had been ended without a chance to clean up.
#[cfg(test)]
pub fn forget() { *lock(&STATE) = None; ENDED.store(false, Ordering::Release) }
