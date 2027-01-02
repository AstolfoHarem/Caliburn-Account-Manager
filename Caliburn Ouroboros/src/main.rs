#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(deprecated)]
// The pretend Roblox and the checks use more than the finished program does.
#![cfg_attr(not(any(debug_assertions, feature = "checks")), allow(dead_code))]
mod browsers;
mod core;
mod cover;
mod ui;

use crate::core::{Fail, Out, log, packs, paths, pictures, program, settings, setup, shell, updater};
use std::sync::Arc;
use ui::run::Start;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    // CefSharp starts this program again for its own parts.
    if browsers::helper(&words) { return }
    #[cfg(any(debug_assertions, feature = "checks"))]
    if checks::run(&words) { return }

    if let Err(error) = start(&words, |_| {}) {
        log::error("The app stopped", &error);
        match error {
            Fail::Cancelled => {}
            Fail::Problem(text) => { say(&text, MB_OK | MB_ICONERROR); }
            Fail::Error(text) => { say(&format!("The app stopped because of an error.\n\n{text}\n\nDetails are in {}", paths::log().display()), MB_OK | MB_ICONERROR); }
        }
    }
}

/// A plain message, for the time without a window.
fn say(text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT { unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(program::TITLE), style | MB_SETFOREGROUND) } }

pub fn say_problem(text: &str) { say(text, MB_OK | MB_ICONERROR); }

/// Installing and removing. Returns false when this is the app itself.
fn set_up(words: &[String]) -> Out<bool> {
    use ui::setup::Job;
    let job = match words {
        [one] if one == "--uninstall" => { setup::start_removal(false)?; return Ok(true) }
        [one, folder, process, back @ ..] if one == "--uninstall" => { setup::wait_for(process.parse().unwrap_or(0)); Job::Remove(folder.into(), !back.is_empty()) }
        _ => match std::env::current_exe().ok().and_then(|own| setup::package(&own)) { Some(package) => Job::Install(package), None => return Ok(false) },
    };
    // Nothing is written next to the installer.
    paths::choose(Some(&std::env::temp_dir().to_string_lossy()))?;
    ui::setup::open(job)?;
    Ok(true)
}

fn start(words: &[String], change: impl FnOnce(&mut Start)) -> Out {
    if set_up(words)? { return Ok(()) }
    let arguments = program::Arguments::read(words);
    if let Some((target, process, data)) = &arguments.replace { return updater::replace(target, *process, data) }
    if program::needs_unpacking(&arguments) {
        say("Extract the whole zip into its own folder first, then start the app from there.", MB_OK | MB_ICONINFORMATION);
        return Ok(())
    }

    paths::choose(arguments.data.as_deref())?;
    let Some(_single) = program::only(arguments.updated) else { return Ok(()) };
    if !program::in_own_folder() && say("This folder holds other files too. A folder of its own is recommended, because the app saves its files next to it.\n\nUse this folder anyway?", MB_YESNO | MB_ICONQUESTION) != IDYES { return Ok(()) }
    program::begin(None)?;

    ui::MEMORY.set(paths::inside("Interface.json")).ok();
    ui::PICTURES.set(|url| match url.strip_prefix("theme:") { Some(stamp) => packs::sample(stamp), None => pictures::load(url).ok() }).ok();
    let mut start = Start {
        backend: Arc::new(crate::core::call),
        news: Box::new(|news| crate::core::connect(move |event, data| news.send(event, data))),
        scale: settings::number("General", "WindowScale", 0.5, 3.0) as f32,
        pack: packs::chosen(),
        show: program::show_message(),
        away: None,
        shots: vec![],
        steps: vec![],
        ready: Box::new(|window| shell::set_owner(window.0 as isize)),
    };
    change(&mut start);
    let shown = ui::run::run(start);

    // Whatever happened to the window, everything is saved and given back.
    program::finish();
    browsers::shutdown();
    shown.map_err(|error| Fail::Error(error.to_string()))
}

/// Tools for checking the app without touching anything real.
#[cfg(any(debug_assertions, feature = "checks"))]
mod checks {
    use super::*;

    pub fn run(words: &[String]) -> bool {
        if crate::core::pretend::played() { return true }
        let rest = words.get(1..).unwrap_or_default();
        match words.first().map(String::as_str) {
            Some("--gallery") => gallery(rest[0].clone()),
            Some("--demo") => demo(rest),
            Some("--real") => real(rest),
            Some("--pretend") => pretend(rest),
            Some("--setup") => set_up(rest),
            Some("--pack") => std::fs::write(&rest[2], crate::core::setup::pack(&std::fs::read(&rest[0]).expect("the program"), &std::fs::read(&rest[1]).expect("the zip"))).expect("written"),
            _ => return false,
        }
        true
    }

    /// Shows single parts.
    fn gallery(out: String) {
        let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_transparent(true).with_decorations(false).with_inner_size([900.0, 600.0]).with_position([-3000.0, 100.0]).with_taskbar(false).with_active(false), ..Default::default() };
        let shown = eframe::run_native("gallery", options, Box::new(|cc| {
            ui::paint::install(&cc.egui_ctx);
            for (name, bytes) in packs::ART { if let Some(i) = ui::paint::decode(bytes, 1400) { let texture = ui::paint::upload(&cc.egui_ctx, name, i); ui::paint::look(|l| l.art.insert(name, Some(ui::paint::Art { texture, place: [None; 3], inside: true, source: String::new() }))); } }
            Ok(Box::new(ui::gallery::Gallery { out, frames: 0 }))
        }));
        if let Err(error) = shown { eprintln!("{error}") }
    }

    /// `[seconds=picture.png | seconds:step]…`
    fn plan(args: &[String], start: &mut Start) {
        start.shots = args.iter().filter(|a| !a.starts_with('+')).filter_map(|a| a.split_once('=')).filter_map(|(t, f)| Some((t.parse().ok()?, f.to_owned()))).collect();
        start.steps = args.iter().filter(|a| !a.starts_with('+')).filter_map(|a| a.split_once(':')).filter_map(|(t, f)| Some((t.parse().ok()?, f.to_owned()))).collect();
        // Times that begin with + count from the moment the main window opens.
        for word in args {
            let Some((time, rest)) = word.strip_prefix('+').and_then(|word| word.split_once(['=', ':'])) else { continue };
            let Ok(time) = time.parse::<f64>() else { continue };
            if word.contains('=') && !word.contains(':') { start.shots.push((time + 10_000.0, rest.into())) } else { start.steps.push((time + 10_000.0, rest.into())) }
        }
        start.away = Some((if std::env::var("CALIBURN_SEEN").is_ok() { 200 } else { -4000 }, 60));
    }

    /// The window with made-up data, outside the screen. `--demo [plan]…`
    fn demo(args: &[String]) {
        // CALIBURN_THEMES = a folder with a folder Themes in it
        if let Ok(folder) = std::env::var("CALIBURN_THEMES") { paths::choose(Some(&folder)).ok(); }
        // CALIBURN_CLIPS = a folder "Clips" with sample clips, CALIBURN_RECORDER = the add-on, for the editor
        if let Some(folder) = std::env::var_os("CALIBURN_CLIPS").map(std::path::PathBuf::from).and_then(|clips| clips.parent().map(|folder| folder.to_path_buf())) {
            if std::env::var_os("CALIBURN_THEMES").is_none() { paths::choose(folder.to_str()).ok(); }
            paths::choose_roblox(&folder)
        }
        if std::env::var_os("CALIBURN_RECORDER").is_some() { *crate::core::tools::lock(&crate::core::clipping::INSTEAD) = Some(|| std::process::Command::new(std::env::var_os("CALIBURN_RECORDER").unwrap_or_default())) }
        ui::PICTURES.set(|url| {
            if let Some(name) = url.strip_prefix("clip:") { return shell::picture(&std::path::Path::new(&std::env::var_os("CALIBURN_CLIPS")?).join(name), 480, 270, false).ok() }
            if let Some(file) = url.strip_prefix("program:") { return pictures::icon(file).ok() }
            packs::sample(url.strip_prefix("theme:")?)
        }).ok();
        let mut start = Start { backend: ui::demo::backend(), news: Box::new(ui::demo::connect), scale: 1.0, pack: ui::demo::pack(), show: 0, away: None, shots: vec![], steps: vec![], ready: Box::new(|_| {}) };
        plan(args, &mut start);
        if let Err(error) = ui::run::run(start) { eprintln!("{error}") }
    }

    /// The installer outside the screen, with other places than the real ones. `--setup install <installer> <folder for tests> [plan]…` or `--setup remove <the same folder> [plan]…`
    fn set_up(args: &[String]) {
        use ui::setup::{Job, Start as Open};
        let install = args[0] == "install";
        let package = install.then(|| crate::core::setup::package(std::path::Path::new(&args[1])).expect("an installer"));
        let rest = &args[if install { 2 } else { 1 }..];
        let base = std::path::absolute(&rest[0]).expect("a folder");
        let places = crate::core::setup::Places { key: format!(r"Software\CaliburnCheck\{}", base.file_name().unwrap_or_default().to_string_lossy()), menu: base.join("Menu"), desktop: base.join("Desktop"), clips: base.join("Clips") };
        let folder = base.join("Caliburn Account Manager");
        shell::start_with(|program| { println!("started: {} {}", program.file, program.arguments); Ok(()) });
        let mut plans = Start { backend: ui::demo::backend(), news: Box::new(ui::demo::connect), scale: 1.0, pack: ui::demo::pack(), show: 0, away: None, shots: vec![], steps: vec![], ready: Box::new(|_| {}) };
        plan(&rest[1..], &mut plans);
        let job = package.map_or_else(|| Job::Remove(folder.clone(), rest.get(1).is_some_and(|word| word == "back")), Job::Install);
        if let Err(error) = ui::setup::run(Open { job, places, folder: Some(folder), away: plans.away, shots: plans.shots, steps: plans.steps, sounds: false }) { eprintln!("{error}") }
        println!("ended");
    }

    /// The whole app on a folder of its own, outside the screen, next to an open copy. `--real <data folder> [plan]…`
    fn real(args: &[String]) {
        program::use_lock(&format!("CaliburnCheck{}", std::process::id()));
        let words = ["--data".to_owned(), args[0].clone()];
        if let Err(error) = start(&words, |start| plan(&args[1..], start)) { eprintln!("{error:?}") }
        println!("ended");
    }

    /// The whole app with a pretend Roblox and made-up accounts. `--pretend <folder> [plan]…`
    fn pretend(args: &[String]) {
        let folder = std::path::Path::new(&args[0]);
        let ready = crate::core::pretend::app(folder, args.iter().any(|word| word == "real"), args.iter().any(|word| word == "empty"));
        let Ok(data) = ready.inspect_err(|error| eprintln!("{error:?}")) else { return };
        // Without sounds, somebody may be working on this computer.
        let settings = data.join("RAMSettings.ini");
        let text = std::fs::read_to_string(&settings).unwrap_or_default();
        if !text.contains("[Interface]") { std::fs::write(&settings, format!("{text}\r\n[Interface]\r\nSounds=0\r\n")).ok(); }
        // The games it starts stay outside the screen too.
        if let Err(error) = crate::core::pretend::install(folder, true) { eprintln!("{error:?}"); return }
        let words = ["--data".to_owned(), data.display().to_string()];
        if let Err(error) = start(&words, |start| plan(&args[1..], start)) { eprintln!("{error:?}") }
        // The stand-ins it left open. The name belongs to this run only.
        std::process::Command::new("taskkill").args(["/F", "/IM", &format!("{}.exe", crate::core::pretend::player())]).output().ok();
        println!("started: {:?}\nended", crate::core::pretend::STARTED.lock());
    }
}
