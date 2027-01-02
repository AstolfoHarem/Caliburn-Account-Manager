//! Talks to the app while somebody edits: one line of JSON at a time, like the recorder does.
use super::board::Board;
use super::make::make;
use super::movie::look;
use super::paper::Text;
use super::plan::{Plan, time};
use super::stage::{Shared, lock, name, start, strip};
use crate::card::Card;
use crate::tape::SECOND;
use crate::{SAVING, say, trouble};
use serde_json::{Value, json};
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc::channel};
use std::thread::JoinHandle;
use windows::Win32::System::{Com::*, Threading::*};

/// The dots of the texts come right behind the line that tells about them.
fn texts(v: &Value, from: &mut impl Read) -> std::io::Result<Vec<Text>> {
    let mut all = vec![];
    for text in v.as_array().into_iter().flatten() {
        let number = |name: &str| text[name].as_i64().unwrap_or(0);
        let size = (number("wide").clamp(1, 8192) as u32, number("high").clamp(1, 8192) as u32);
        let mut dots = vec![0; size.0 as usize * size.1 as usize * 4];
        from.read_exact(&mut dots)?;
        all.push(Text { at: (number("x") as i32, number("y") as i32), size, from: time(text["from"].as_f64().unwrap_or(0.0)), until: time(text["until"].as_f64().unwrap_or(1e6)), dots })
    }
    Ok(all)
}

fn wish(v: &Value, before: u64) -> u64 { v["wish"].as_u64().unwrap_or(before) }

pub fn run(card: Card, board: &str) -> windows::core::Result<()> {
    let (shared, board, luid) = (Shared::new()?, Board::open(board)?, card.luid);
    // Each thread gets the chip for itself.
    drop(card);
    let threads = start(luid, board, &shared);
    let (stop, quit) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));

    // The small pictures are made on the side, a clip at a time. `resting` = it holds no file.
    let (small, wanted) = channel::<PathBuf>();
    let resting = Arc::new(AtomicBool::new(true));
    {
        let (shared, quit, resting) = (shared.clone(), quit.clone(), resting.clone());
        std::thread::spawn(move || {
            unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED); _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); }
            for file in wanted {
                // While a video is made it holds no file, and after that it begins once more.
                while !shared.over() {
                    resting.store(false, Ordering::Release);
                    let movie = lock(&shared.movies).get(&file).cloned();
                    let done = if shared.rests() || quit.load(Ordering::Acquire) { Ok(false) } else if let Some(movie) = movie { Card::again(luid).and_then(|card| strip(&card, &movie, &quit)) } else { Ok(true) };
                    resting.store(true, Ordering::Release);
                    match done { Ok(true) => break, Ok(false) => std::thread::sleep(std::time::Duration::from_millis(50)), Err(error) => { trouble(error); break } }
                }
            }
        });
    }

    let mut making: Option<JoinHandle<()>> = None;
    // Somebody always listens, so that it is noticed when the app is gone, even while something hangs.
    let (to, lines) = channel();
    std::thread::spawn(move || {
        let (mut from, mut line) = (std::io::stdin().lock(), String::new());
        loop {
            line.clear();
            if from.read_line(&mut line).unwrap_or(0) == 0 { break }
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            let Ok(texts) = texts(&v["texts"], &mut from) else { break };
            if to.send((v, texts)).is_err() { break }
        }
        drop(to);
        // What isn't finished is no use to anyone then.
        std::thread::sleep(std::time::Duration::from_secs(4));
        crate::end(1)
    });
    for (v, texts) in lines {
        match v["do"].as_str().unwrap_or_default() {
            "look" => {
                let file = PathBuf::from(v["file"].as_str().unwrap_or_default());
                match look(&file) {
                    Ok(movie) => {
                        say(json!({ "say": "clip", "file": name(&file), "wide": movie.size.0, "high": movie.size.1, "fps": movie.fps, "seconds": movie.long as f64 / SECOND as f64, "voices": movie.voices.iter().map(|voice| super::plan::VOICES[voice.0]).collect::<Vec<_>>() }));
                        lock(&shared.movies).insert(file.clone(), movie);
                        _ = small.send(file)
                    }
                    Err(error) => say(json!({ "say": "bad", "file": name(&file), "text": error.message() })),
                }
            }
            // A new plan, and where to go on. Only other volumes or another look don't interrupt anything.
            "plan" => if let Some(plan) = Plan::read(&v["plan"]) {
                shared.change(|want, at| {
                    want.wish = wish(&v, want.wish);
                    if !plan.same_cuts(&want.plan) { want.turn += 1 }
                    want.plan = Arc::new(plan);
                    if let Some(seconds) = v["at"].as_f64() { *at = time(seconds); want.turn += 1 }
                })
            },
            "play" => shared.change(|want, at| { want.wish = wish(&v, want.wish); want.play = v["on"] == true; if want.play && *at >= want.plan.long() - SECOND / 50 { *at = 0 } want.turn += 1 }),
            "seek" => shared.change(|want, at| { want.wish = wish(&v, want.wish); *at = time(v["time"].as_f64().unwrap_or(0.0)); want.turn += 1 }),
            "view" => shared.change(|want, _| { want.high = v["high"].as_u64().unwrap_or(480) as u32; want.volume = v["volume"].as_f64().unwrap_or(1.0).clamp(0.0, 1.0) as f32 }),
            "make" => {
                let to = PathBuf::from(v["to"].as_str().unwrap_or_default());
                if making.take_if(|making| making.is_finished()).is_none() && making.is_some() { continue }
                stop.store(false, Ordering::Release);
                let (shared, stop, quit, resting) = (shared.clone(), stop.clone(), quit.clone(), resting.clone());
                making = Some(std::thread::spawn(move || {
                    unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED); _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL); }
                    // Nobody may hold a file, because one of them may be replaced right after this.
                    quit.store(true, Ordering::Release);
                    shared.let_go();
                    for _ in 0..500 { if resting.load(Ordering::Acquire) { break } std::thread::sleep(std::time::Duration::from_millis(10)) }
                    quit.store(false, Ordering::Release);
                    finish(&shared, luid, &texts, &to, &stop)
                }))
            }
            "stop" => stop.store(true, Ordering::Release),
            // The preview again, after a video was made or not.
            "go" => shared.change(|want, _| { want.rest = false; want.turn += 1 }),
            #[cfg(debug_assertions)]
            "hang" => { crate::saving(); std::thread::sleep(std::time::Duration::from_secs(600)) }
            _ => {}
        }
    }
    // The app is gone.
    stop.store(true, Ordering::Release);
    quit.store(true, Ordering::Release);
    shared.change(|want, _| want.over = true);
    if let Some(making) = making { _ = making.join() }
    for thread in threads { _ = thread.join() }
    Ok(())
}

fn finish(shared: &Shared, luid: windows::Win32::Foundation::LUID, texts: &[Text], to: &Path, stop: &AtomicBool) {
    let started = std::time::Instant::now();
    crate::saving();
    let movies = lock(&shared.movies).clone();
    let (mut told, plan) = (std::time::Instant::now(), shared.plan());
    let done = Card::again(luid).and_then(|card| {
        if to.parent().and_then(crate::clip::room).is_some_and(|room| room < 300 << 20) { return Err(windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "The drive is almost full")) }
        make(&card, &plan, &movies, texts, to, stop, &mut |share| if told.elapsed().as_millis() > 60 { told = std::time::Instant::now(); say(json!({ "say": "making", "share": share })) })
    });
    SAVING.store(0, Ordering::Relaxed);
    if done.is_err() { crate::clip::remove(to) }
    match done {
        Ok(made) => say(json!({ "say": "made", "file": name(to), "seconds": made.seconds, "copied": made.copied, "took": started.elapsed().as_millis() as u64 })),
        Err(error) if error.code() == windows::Win32::Foundation::E_ABORT => say(json!({ "say": "stopped" })),
        Err(error) => say(json!({ "say": "failed", "text": error.message() })),
    }
}
