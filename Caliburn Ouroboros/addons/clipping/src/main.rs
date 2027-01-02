//! The recorder behind Caliburn Clipping. It keeps the last moments of the Roblox windows in memory and saves them as a clip.
//! The account manager starts it and talks to it with one line of JSON at a time. It never touches Roblox itself: Windows gives it the picture and the sound.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod capture;
mod card;
mod clip;
mod edit;
mod encoder;
mod keys;
mod recorder;
mod sound;
mod sounds;
mod tape;

use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{atomic::{AtomicU32, Ordering}, mpsc::{Sender, channel}};
use std::time::Duration;

/// Without the switch for the other graphics chip this one can't be used.
pub const OTHER_CHIP: i32 = 3;
/// The graphics driver was restarted or the chip is gone. Starting again helps.
pub const CHIP_LOST: i32 = 4;
/// Windows or the driver didn't answer anymore.
const STUCK: i32 = 5;

/// Goes up while the recorder works. Nothing = it is not supposed to right now.
pub static BEAT: AtomicU32 = AtomicU32::new(0);
/// The same for the clip that is being saved.
pub static SAVING: AtomicU32 = AtomicU32::new(0);
/// How often nothing may have moved, in steps of two seconds. Writing a long clip to a slow drive can take a while.
const PATIENCE: [(&AtomicU32, u32); 2] = [(&BEAT, 5), (&SAVING, if cfg!(debug_assertions) { 6 } else { 45 })];
/// Ends a recorder that is stuck, so that none is ever left behind. The account manager starts a new one when it still needs one.
fn guard() {
    let mut same = [(0, 0); 2];
    loop {
        // Counted in short steps, because the PC may have slept in between.
        std::thread::sleep(Duration::from_secs(2));
        for ((beat, most), same) in PATIENCE.iter().zip(&mut same) {
            let beat = beat.load(Ordering::Relaxed);
            *same = if beat != 0 && same.0 == beat { (beat, same.1 + 1) } else { (beat, 0) };
            if same.1 >= *most { end(STUCK) }
        }
    }
}
/// Ends right now. The usual way waits for parts of Windows, and one of them may be what is stuck.
pub fn end(code: i32) -> ! { unsafe { use windows::Win32::System::Threading::*; _ = TerminateProcess(GetCurrentProcess(), code as u32) } std::process::exit(code) }
/// The recorder goes on.
pub fn beat() { BEAT.store(BEAT.load(Ordering::Relaxed).wrapping_add(1).max(1), Ordering::Relaxed) }
/// The clip goes on.
pub fn saving() { SAVING.store(SAVING.load(Ordering::Relaxed).wrapping_add(1).max(1), Ordering::Relaxed) }

/// What the person chose.
#[derive(Clone, Debug, PartialEq)]
pub struct Wishes { pub seconds: u32, pub high: u32, pub fps: u32, pub keys: Vec<u16>, pub game: bool, pub system: bool, pub microphone: bool, pub folder: PathBuf, pub auto: Option<(u32, u32)> }

/// An open Roblox window. `auto` = clips may be made of it without anyone asking.
#[derive(Clone, Debug, PartialEq)]
pub struct Window { pub id: u32, pub window: isize, pub game: String, pub auto: bool }

/// Everything the recorder reacts to.
pub enum Event {
    Wishes(Wishes),
    Windows(Vec<Window>),
    /// Something happened in this window that should be kept
    Auto { id: u32, reason: String },
    /// Other keys are being chosen right now
    Picking(bool),
    /// The hotkey was pressed while this window was in front
    Pressed(isize),
    /// This window shows a new picture
    Picture(u32),
    End,
}

/// Nobody listens anymore when the account manager was closed. The clips that are left are saved anyway, and `listen` ends the recorder.
pub fn say(line: Value) {
    let mut out = std::io::stdout().lock();
    _ = writeln!(out, "{line}").and_then(|_| out.flush());
}
pub fn trouble(text: impl std::fmt::Display) { say(json!({ "say": "trouble", "text": text.to_string() })) }

fn read(line: &str) -> Option<Event> {
    let v: Value = serde_json::from_str(line).ok()?;
    let number = |v: &Value, least: u64, most: u64| v.as_u64().unwrap_or(least).clamp(least, most) as u32;
    Some(match v["do"].as_str()? {
        "wishes" => Event::Wishes(Wishes {
            seconds: number(&v["seconds"], 5, 300), high: number(&v["high"], 240, 2160), fps: number(&v["fps"], 15, 60),
            keys: v["keys"].as_array()?.iter().filter_map(|key| key.as_u64()?.try_into().ok()).collect(),
            game: v["game"] == true, system: v["system"] == true, microphone: v["microphone"] == true, folder: v["folder"].as_str()?.into(),
            auto: v["auto"].is_object().then(|| (number(&v["auto"]["seconds"], 5, 30), number(&v["auto"]["high"], 240, 720))),
        }),
        "windows" => Event::Windows(v["list"].as_array()?.iter().filter_map(|w| Some(Window { id: w["id"].as_u64()? as u32, window: w["window"].as_i64()? as isize, game: w["game"].as_str()?.into(), auto: w["auto"] == true })).collect()),
        "picking" => Event::Picking(v["on"] == true),
        "auto" => Event::Auto { id: v["id"].as_u64()? as u32, reason: v["reason"].as_str()?.into() },
        #[cfg(debug_assertions)]
        "press" => Event::Pressed(v["window"].as_i64()? as isize),
        #[cfg(debug_assertions)]
        "down" => { keys::DOWN.store(v["on"] == true, Ordering::Relaxed); return None }
        #[cfg(debug_assertions)]
        "hang" => { std::thread::spawn(|| { BEAT.store(1, Ordering::Relaxed); loop { std::thread::sleep(Duration::from_millis(1)); BEAT.store(1, Ordering::Relaxed) } }); return None }
        // The next clip never gets finished.
        #[cfg(debug_assertions)]
        "jam" => { clip::JAM.store(true, Ordering::Relaxed); return None }
        #[cfg(debug_assertions)]
        "front" => { keys::PRETEND.store(v["window"].as_i64()? as isize, std::sync::atomic::Ordering::Relaxed); return None }
        _ => return None,
    })
}

/// The account manager closes the line when it closes, also when it crashes.
fn listen(to: Sender<Event>) {
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if let Some(event) = read(&line) && to.send(event).is_err() { break }
    }
    _ = to.send(Event::End);
}

fn main() {
    std::panic::set_hook(Box::new(|panic| trouble(panic)));
    unsafe {
        use windows::Win32::{Media::MediaFoundation::*, System::{Com::*, Threading::SetProcessShutdownParameters}, UI::HiDpi::*};
        // When Windows shuts down, the account manager goes first. It waits until the clips are saved.
        _ = SetProcessShutdownParameters(0x180, 0);
        _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Err(error) = MFStartup(MF_VERSION, MFSTARTUP_FULL) { say(json!({ "say": "none", "text": error.message() })); return }
    }
    std::thread::spawn(guard);
    // Trying out the chip can get stuck too.
    saving();
    let card = match card::pick() {
        Ok(card) => card,
        Err(card::Missing::OtherChip) => std::process::exit(OTHER_CHIP),
        Err(card::Missing::Any(text)) => { say(json!({ "say": "none", "text": text })); return }
    };
    say(json!({ "say": "ready", "version": env!("CARGO_PKG_VERSION"), "chip": card.name }));
    SAVING.store(0, Ordering::Relaxed);
    // The same program is also the editor. It gets the name of the memory for its pictures.
    let mut words = std::env::args().skip(1);
    if let (Some(word), Some(board)) = (words.next(), words.next()) && word == "edit" {
        if let Err(error) = edit::desk::run(card, &board) { say(json!({ "say": "none", "text": error.message() })) }
        std::process::exit(0)
    }

    let (to, events) = channel();
    { let to = to.clone(); std::thread::spawn(move || listen(to)); }
    let worked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| recorder::Recorder::new(card, to).run(events)));
    std::process::exit(if worked.is_ok() { 0 } else { CHIP_LOST })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_what_the_app_says() {
        let Some(Event::Wishes(w)) = read(r#"{"do":"wishes","seconds":900,"high":1080,"fps":60,"keys":[17,70],"game":true,"system":false,"microphone":false,"folder":"C:\\Clips","auto":{"seconds":90,"high":1080}}"#) else { panic!() };
        assert_eq!((w.seconds, w.high, w.fps, w.keys.as_slice(), w.game, w.system), (300, 1080, 60, [17, 70].as_slice(), true, false));
        assert_eq!(w.auto, Some((30, 720)), "clips that are made by themselves stay small");
        let Some(Event::Windows(list)) = read(r#"{"do":"windows","list":[{"id":5,"window":77,"game":"Obby","auto":true},{"id":"x"}]}"#) else { panic!() };
        assert_eq!(list, [Window { id: 5, window: 77, game: "Obby".into(), auto: true }]);
        assert!(read("nonsense").is_none() && read(r#"{"do":"else"}"#).is_none());
    }
}
