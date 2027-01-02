//! Checks for everything below the window, against a pretend Roblox. Each group runs in a process and a folder of its own,
//! so all of them can run at once. The names are the ones of the checks the .NET version had.
use super::account::{Account, NO_REFRESH, SAVED_PLACE, Session, With};
use super::accounts::{self, Login, State};
use super::destination::Destination;
use super::players::Player;
use super::presence::Kind;
use super::pretend::{self, STARTED, WARNING, roblox, server, start};
use super::tools::{Json, Moment, Stop, lock, now, pause, together};
use super::*;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// Running

const GROUP: &str = "CALIBURN_GROUP";
static GOOD: AtomicUsize = AtomicUsize::new(0);
static BAD: AtomicUsize = AtomicUsize::new(0);
static EVENTS: Mutex<Vec<(String, Value)>> = Mutex::new(Vec::new());
/// Answers for the next questions the app asks.
static ANSWERS: Mutex<VecDeque<&str>> = Mutex::new(VecDeque::new());
static QUESTIONS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// This program also plays the pretend Roblox, under another name. That has to be decided before the test runner starts.
#[used]
#[unsafe(link_section = ".CRT$XCU")]
static BEFORE_ALL: extern "C" fn() = { extern "C" fn before() { if pretend::played() || recorder::played() { std::process::exit(0) } } before };

macro_rules! groups { ($($name:ident)*) => { $(#[test] fn $name() { run(stringify!($name), checks::$name) })* } }
groups! { add_ons clips edited_clips full_screen_games sound_after_closing joined_outside left_alone left_in_menu own_again no_freeze_outside same_second own_joins asked_windows synced_windows play_time closing_time staying_closed themes keeping_minimized small_windows trying_forever frozen_windows outage long_logs minimizing files logins listing groups_and_tags looking_back friends_and_items backups destinations launching frame_rates games_and_servers saved storage people watching several_windows one_copy control relaunching relaunching_windows no_freeze sound_after_muting fewer_requests names_and_limits coming_back stopping_to_come_back messages undoing own_desktop updates installing requests pictures_and_photos network formats at_once }

// These need more than this program: the .NET version, a hidden desktop, or the internet. Started by hand with --ignored.
macro_rules! by_hand { ($($name:ident)*) => { $(#[test] #[ignore] fn $name() { run(stringify!($name), by_hand::$name) })* } }
by_hand! { real_recorder real_setup with_dotnet hidden_desktop real_update_check anti_afk real_places }

fn run(name: &str, checks: fn()) {
    if std::env::var(GROUP).is_ok_and(|group| group == name) { return run_here(name, checks) }

    let run = Command::new(std::env::current_exe().unwrap()).args([&format!("core::tests::{name}"), "--exact", "--nocapture", "--include-ignored"]).env(GROUP, name).output().unwrap();
    let text = String::from_utf8_lossy(&run.stdout).into_owned();
    let lines: Vec<_> = text.lines().filter(|line| line.starts_with("  ") || line.starts_with('=')).collect();
    println!("{name}\n{}", lines.join("\n"));
    assert!(run.status.success(), "{name} failed\n{text}\n{}", String::from_utf8_lossy(&run.stderr));
}

/// Its own for every run, because several run at once.
fn startup_key() -> &'static str { static KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new(); KEY.get_or_init(|| format!(r"Software\CaliburnTestsNothingHere\{}", std::process::id())) }

fn run_here(name: &str, checks: fn()) {
    let folder = std::env::current_exe().unwrap().parent().unwrap().join("checks").join(format!("{name}-{}", std::process::id()));
    let start = Instant::now();
    fs::create_dir_all(&folder).unwrap();
    paths::choose(Some(&folder.join("data").to_string_lossy())).unwrap();
    pretend::install(&folder, true).unwrap();
    engine::use_startup_key(startup_key());
    *lock(&shell::PRETEND_CLIPBOARD) = Some(String::new());

    connect(|name, data| {
        lock(&EVENTS).push((name.into(), data.clone()));
        if name != "prompt" { return }
        lock(&QUESTIONS).push(data["data"]["text"].words());
        let answer = lock(&ANSWERS).pop_front().unwrap_or("no");
        ui::answer(&data["key"].words(), Some(answer.into()));
    });

    settings::load().unwrap();
    accounts::load();
    if let Err(error) = ui::guarded(|| { checks(); Ok(()) }) { check_with("ran to the end", false, error) }

    end_players();
    let _ = shell::delete_user_key(startup_key());
    multi_roblox::stop();
    multi_roblox::release_cookies();
    pause(300);
    let log = fs::read_to_string(paths::log()).unwrap_or_default();
    if BAD.load(Ordering::Relaxed) > 0 { println!("       end of the log:\n       {}", log.lines().rev().take(15).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n       ")) }
    if let Err(error) = fs::remove_dir_all(&folder) { println!("       the folder stays: {error}") }

    let (good, bad) = (GOOD.load(Ordering::Relaxed), BAD.load(Ordering::Relaxed));
    println!("= {name}: {good} passed, {bad} failed, {:.1} s", start.elapsed().as_secs_f64());
    std::process::exit(if bad == 0 { 0 } else { 1 });
}

fn check(what: &str, good: bool) { check_with(what, good, "") }

fn check_with(what: &str, good: bool, detail: impl std::fmt::Display) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let time = lock(&LAST).replace(Instant::now()).map_or(0.0, |last| last.elapsed().as_secs_f64());
    if time > 3.0 { println!("       {time:.1} s for the next one") }
    if good { &GOOD } else { &BAD }.fetch_add(1, Ordering::Relaxed);
    println!("  {} {what}{}", if good { "ok  " } else { "FAIL" }, if good { String::new() } else { format!("\n       {detail}") });
}

/// Expects a message for the user.
fn refused<T>(what: &str, message: &str, result: Out<T>) {
    match result {
        Ok(_) => check_with(what, false, "nothing was refused"),
        Err(Fail::Problem(text)) => check_with(what, text.to_lowercase().contains(&message.to_lowercase()), text),
        Err(error) => check_with(what, false, format!("another error: {error}")),
    }
}

fn until_for(seconds: f64, done: impl Fn() -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs_f64(seconds);
    while Instant::now() < until { if done() { return true } pause(50) }
    done()
}
fn until(done: impl Fn() -> bool) -> bool { until_for(8.0, done) }

fn set(section: &str, name: &str, value: &str) { settings::change(section, name, value).unwrap() }
fn strings(ids: &[&str]) -> Vec<String> { ids.iter().map(|id| id.to_string()).collect() }
fn started() -> Vec<String> { lock(&STARTED).clone() }
fn events(name: &str) -> Vec<Value> { lock(&EVENTS).iter().filter(|event| event.0 == name).map(|event| event.1.clone()).collect() }
fn unescape(text: &str) -> String { regex!("%([0-9A-F]{2})").replace_all(text, |code: &regex::Captures| char::from(u8::from_str_radix(&code[1], 16).unwrap()).to_string()).into_owned() }
fn one(id: &str) -> Login { accounts::find(id).expect("the account is there") }
fn token(id: &str) -> String { one(id).read(|data| data.token.clone()) }
fn group(id: &str) -> String { one(id).read(|data| data.group.clone()) }
fn to(place: i64) -> Destination { Destination::to_place(place) }
fn parse(place: &str, job: &str) -> Out<Destination> { Destination::parse(place, job, None) }
fn windows(players: &[Arc<Player>]) -> bool { players.iter().all(|player| player.window().is_some()) }
/// Windows lets nobody read the file in the moment it is replaced. It must never be missing.
fn saved_text() -> String {
    let read = || (0..40).find_map(|_| match fs::read(paths::accounts()) { Err(error) if error.raw_os_error() == Some(32) => { pause(25); None } read => Some(read) });
    cryptography::read(&read().expect("the file is free again").unwrap()).unwrap()
}

/// Only ends the stand-ins of this run. Their name has its number in it.
fn end_players() {
    for name in [pretend::player(), format!("{}Helper", pretend::player()), format!("{}Manager", pretend::player())] {
        for id in players::processes(&name) { let _ = Command::new("taskkill").args(["/F", "/PID", &id.to_string()]).output(); players::wait_for_end(id, 2000); }
    }
}

fn forget_events() { lock(&EVENTS).clear(); }
fn answer_next(answer: &'static str) { lock(&ANSWERS).push_back(answer) }

fn fresh(names: &[&str]) -> Vec<Login> {
    end_players();
    accounts::remove(&accounts::all().iter().map(|account| account.id()).collect::<Vec<_>>());
    { let mut roblox = roblox(); roblox.people.clear(); roblox.seen.clear(); roblox.offline = false; roblox.limit_next = 0; }
    forget_events();
    lock(&ANSWERS).clear();
    lock(&QUESTIONS).clear();
    lock(&STARTED).clear();

    set("General", "AccountJoinDelay", "0");
    set("General", "EnableMultiRbx", "false");

    for (index, name) in names.iter().enumerate() {
        let cookie = roblox().add(100 + index as i64, name).cookie.clone();
        accounts::add(&cookie, Some("Password1"), None).unwrap();
    }
    accounts::all()
}

/// Plays the clip recorder: writes down what it is told, and says what stands in the file next to it.
mod recorder {
    use super::*;
    use std::io::{BufRead, Write};

    const FOLDER: &str = "CALIBURN_PRETEND_RECORDER";
    pub fn folder() -> PathBuf { let folder = pretend::folder().join("recorder"); fs::create_dir_all(&folder).unwrap(); folder }
    pub fn command() -> Command { let mut command = Command::new(std::env::current_exe().unwrap()); command.env(FOLDER, folder()); command }
    /// Everything it was told so far
    pub fn heard() -> Vec<String> { fs::read_to_string(folder().join("heard.txt")).unwrap_or_default().lines().map(str::to_owned).collect() }
    pub fn count(what: &str) -> usize { heard().iter().filter(|line| line.contains(what)).count() }
    pub fn last(what: &str) -> Value { heard().iter().rev().find(|line| line.contains(what)).map_or(Value::Null, |line| serde_json::from_str(line).unwrap()) }
    pub fn say(what: Value) { order(&what.to_string()) }
    pub fn order(what: &str) { writeln!(fs::File::options().create(true).append(true).open(folder().join("say.txt")).unwrap(), "{what}").unwrap() }

    pub fn played() -> bool {
        let Ok(folder) = std::env::var(FOLDER).map(PathBuf::from) else { return false };
        let note = { let folder = folder.clone(); move |text: &str| writeln!(fs::File::options().create(true).append(true).open(folder.join("heard.txt")).unwrap(), "{text}").unwrap() };
        let orders = move || fs::read_to_string(folder.join("say.txt")).unwrap_or_default();
        let slow = Arc::new(AtomicU64::new(300));
        let takes = slow.clone();
        let mut done = orders().lines().count();
        note(&format!("start {}", std::env::var("SHIM_MCCOMPAT").unwrap_or_default()));
        println!("{}", json!({ "say": "ready", "version": "1", "chip": "none" }));
        std::thread::spawn(move || loop {
            let text = orders();
            // Only whole lines
            for line in text[..text.rfind('\n').map_or(0, |end| end + 1)].lines().skip(done) {
                done += 1;
                if let Some(code) = line.strip_prefix("exit ") { std::process::exit(code.parse().unwrap()) }
                if let Some(time) = line.strip_prefix("slow ") { slow.store(time.parse().unwrap(), Ordering::SeqCst); continue }
                println!("{line}");
            }
            pause(20)
        });
        for line in std::io::stdin().lock().lines() { note(&line.unwrap()) }
        // It still saves something.
        pause(takes.load(Ordering::SeqCst));
        note("end");
        true
    }
}

mod checks {
    use super::*;

    pub fn add_ons() {
        const PROGRAM: &str = "Caliburn-Clipping.exe";
        let (folder, file) = (paths::inside(addons::FOLDER), paths::inside(addons::FOLDER).join(addons::PLACES[0]).join(addons::FILES[0]));
        let there = || (addons::clipping(), file.is_file(), folder.is_dir());
        check("nothing is installed at first", there() == (false, false, false));
        refused("without internet it is not installed", "did not work", addons::install());
        check("and leaves nothing behind", there() == (false, false, false));

        let digest = |data: &[u8]| { let file = pretend::folder().join("digest"); fs::write(&file, data).unwrap(); updater::hash(&file).unwrap() };
        let data = vec![9u8; 400_000];
        let (signed, links) = (Arc::new(Mutex::new(String::from("nonsense"))), Arc::new(Mutex::new(vec![])));
        { let (data, signed, links) = (data.clone(), signed.clone(), links.clone()); http::download_with(move |link| { lock(&links).push(link.to_owned()); Some(if link.ends_with(".sig") { lock(&signed).clone().into_bytes() } else { data.clone() }) }) }
        refused("one without a signature is not installed", "not signed", addons::install());
        *lock(&signed) = signature::sign_for_test(updater::version(), &digest(&data));
        refused("the signature of an update does not count for it", "not signed", addons::install());
        *lock(&signed) = signature::sign_as("Caliburn Clipping", "1.0.0", &digest(&data));
        refused("nor the one of an older version", "not signed", addons::install());
        check("and nothing of them stays", there() == (false, false, false));

        *lock(&signed) = signature::sign_as("Caliburn Clipping", updater::version(), &digest(&data));
        forget_events();
        call("addons.install", &json!({})).unwrap();
        check("a signed one is installed", there() == (true, true, true) && fs::read(&file).unwrap() == data && addons::program().is_ok_and(|program| program == file));
        let loaded = lock(&links).clone();
        check_with("it comes from the release of this version", loaded.iter().rev().take(2).all(|link| link.contains(&format!("/releases/download/v{}/{PROGRAM}", updater::version())) && link.starts_with("https://github.com/")), loaded.join(" "));
        check("the page is told, with its progress", events("addons").last().is_some_and(|view| view["clipping"] == true && view["trouble"] == "") && events("progress").iter().any(|step| step["name"] == "clipping"));
        check("only its own files are there", fs::read_dir(&folder).unwrap().count() == 1 && fs::read_dir(file.parent().unwrap()).unwrap().count() == addons::FILES.len());

        // Somebody changed it afterwards.
        fs::write(&file, "something else").unwrap();
        refused("a changed one does not start", "install", addons::program());
        call("addons.install", &json!({})).unwrap();
        check("installing it again helps", addons::program().is_ok());

        // After an update of the app
        let count = || lock(&links).len();
        let before = count();
        addons::refresh();
        check("nothing is loaded while the versions are the same", count() == before);
        fs::write(file.with_file_name("version.txt"), "1.0.0").unwrap();
        addons::refresh();
        check("it is renewed with the app", count() > before && addons::program().is_ok() && fs::read_to_string(file.with_file_name("version.txt")).unwrap() == updater::version());
        fs::write(file.with_file_name("version.txt"), "1.0.0").unwrap();
        http::download_with(|_| None);
        addons::refresh();
        check("without internet the old one stays", there() == (true, true, true) && fs::read(&file).unwrap() == data);

        // Something holds the new one, so it can't be put into its place.
        { let data = data.clone(); let signed = lock(&signed).clone(); http::download_with(move |link| Some(if link.ends_with(".sig") { signed.clone().into_bytes() } else { data.clone() })); }
        let (new, free) = (folder.join("New").join(PROGRAM), Arc::new(AtomicBool::new(false)));
        let holder = { let free = free.clone(); std::thread::spawn(move || { use std::os::windows::fs::OpenOptionsExt; let _held = loop { match fs::File::options().read(true).share_mode(3).open(&new) { Ok(file) => break file, Err(_) => pause(1) } }; while !free.load(Ordering::SeqCst) { pause(5) } }) };
        addons::refresh();
        check("when the new one is held, the old one stays", there() == (true, true, true) && addons::clipping() && fs::read_to_string(file.with_file_name("version.txt")).unwrap() == "1.0.0" && !folder.join("Old").exists());
        free.store(true, Ordering::SeqCst);
        holder.join().unwrap();
        addons::refresh();
        check("and the next time it works", addons::program().is_ok() && fs::read_dir(&folder).unwrap().count() == 1);

        let clip = paths::clips().join("Game 2027-01-01 10-00-00.mp4");
        fs::create_dir_all(paths::clips()).unwrap();
        fs::write(&clip, "clip").unwrap();
        set("Clipping", "Seconds", "60");
        call("addons.uninstall", &json!({})).unwrap();
        check("uninstalling removes all of it", there() == (false, false, false) && events("addons").last().unwrap()["clipping"] == false);
        check("the clips and the settings stay", clip.is_file() && settings::get("Clipping", "Seconds") == "60");
        check("uninstalling twice is fine", call("addons.uninstall", &json!({})).is_ok());
        addons::refresh();
        check("it does not come back by itself", there() == (false, false, false));
    }

    pub fn clips() {
        use recorder::{count, heard, last, order, say};
        let accounts = fresh(&["One", "Two"]);
        *lock(&clipping::INSTEAD) = Some(recorder::command);
        settings::on_change(|section, name| if section == "Clipping" { clipping::changed(name) });
        let tick = || { let players = players::all(); live::tick(&players); clipping::tick(&players) };
        let soon = |done: &dyn Fn() -> bool| until_for(10.0, || { tick(); done() });
        let quiet = || { for _ in 0..8 { tick(); pause(60) } heard().len() };

        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        let first = playing(&accounts[0], 1);
        check("without the add-on nothing starts", quiet() == 0);
        // What a look costs every second, with and without the add-on
        let looks = |times: u32| { let players = players::all(); let start = Instant::now(); for _ in 0..times { clipping::tick(&players) } start.elapsed().as_secs_f64() * 1e6 / times as f64 };
        let without = looks(20_000);
        let data = b"recorder".to_vec();
        let file = pretend::folder().join("digest");
        fs::write(&file, &data).unwrap();
        let signed = signature::sign_as("Caliburn Clipping", updater::version(), &updater::hash(&file).unwrap());
        http::download_with(move |link| Some(if link.ends_with(".sig") { signed.clone().into_bytes() } else { data.clone() }));
        addons::install().unwrap();

        // What it is told
        check("it starts while a game is open", soon(&|| count("\"windows\"") > 0) && count("start") == 1);
        let wishes = last("wishes");
        check_with("the recorder gets the settings", wishes["seconds"] == 30 && wishes["high"] == 1080 && wishes["fps"] == 60 && wishes["keys"] == json!([119]) && wishes["game"] == true && wishes["system"] == false && wishes["microphone"] == false && wishes["auto"].is_null() && wishes["folder"] == json!(paths::clips()), &wishes);
        let named = |index: usize| last("\"windows\"")["list"][index].clone();
        check_with("and the window with the name of the game", soon(&|| named(0)["game"] != "Roblox") && named(0)["id"] == first.id && named(0)["window"] == first.window().unwrap().0 as i64 && named(0)["auto"] == false, named(0));
        let before = quiet();
        check("nothing is said twice", quiet() == before);
        let with = looks(2_000);
        check_with("a look costs next to nothing", without < 5.0 && with < 2000.0, format!("{without:.2} µs without the add-on, {with:.1} µs with it and a game"));
        println!("       a look: {without:.2} µs without the add-on, {with:.1} µs with it and a game");
        for on in [true, false] { call("clips.picking", &json!({ "on": on })).unwrap(); check("it knows when other keys are chosen", until(|| last("picking")["on"] == on)) }
        set("Clipping", "Seconds", "9999");
        set("Clipping", "Hotkey", "17 70 80");
        check_with("changes arrive at once, within their limits", soon(&|| last("wishes")["seconds"] == 300 && last("wishes")["keys"] == json!([17, 70])), last("wishes"));
        check("without a new start", count("start") == 1);

        // What it says
        forget_events();
        say(json!({ "say": "on", "id": first.id }));
        check("the card says that clipping is on, with the game", until(|| events("clip").last().is_some_and(|card| card["kind"] == "on" && card["game"] == named(0)["game"] && card["at"] == first.window().unwrap().0 as i64)));
        fs::create_dir_all(paths::clips()).unwrap();
        let clip = |name: &str| { let file = paths::clips().join(name); fs::write(&file, "a clip").unwrap(); file };
        let own = clip("Game 1.mp4");
        say(json!({ "say": "saved", "id": first.id, "auto": null, "file": own, "seconds": 30, "size": 6 }));
        check("a saved clip gets a card", until(|| events("clip").last().is_some_and(|card| card["kind"] == "saved" && card["file"] == json!(own))));
        lock(&STARTED).clear();
        check("Open plays it", call("clips.open", &json!({ "file": own })).is_ok() && started() == [own.to_string_lossy()]);
        let other = pretend::folder().join("other.mp4");
        fs::write(&other, "x").unwrap();
        check("nothing else can be opened that way", [other, paths::clips().join("gone.mp4"), paths::clips().join(r"..\other.mp4")].iter().all(|file| call("clips.open", &json!({ "file": file })).is_err()) && started().len() == 1);
        for (what, kind) in [("empty", "empty"), ("lost", "lost")] {
            say(json!({ "say": what, "id": first.id, "auto": null, "text": "x" }));
            check(&format!("{what} gets a card"), until(|| events("clip").last().is_some_and(|card| card["kind"] == kind)));
        }

        // Automatic clips
        check("nothing by itself while that is off", { write_log(&first, &["[FLog::Network] Sending disconnect with reason: 288"]); quiet(); count("\"auto\",\"id\"") + heard().iter().filter(|line| line.contains("reason")).count() == 0 });
        set("Clipping", "Auto", "true");
        check_with("the recorder is told when they are on", soon(&|| last("wishes")["auto"] == json!({ "seconds": 30, "high": 720 }) && named(0)["auto"] == true), last("wishes"));
        let reasons = || heard().iter().filter_map(|line| Some(serde_json::from_str::<Value>(line).ok()?["reason"].as_str()?.to_owned())).collect::<Vec<_>>();
        joins(&first, &accounts[0], 2);
        check("back in a game", soon(&|| live::phase_of(first.id) == Some(live::Phase::Playing)));
        let before = reasons().len();
        joins(&first, &accounts[0], 3);
        check_with("a rejoin by hand is clipped", soon(&|| reasons().len() == before + 1) && reasons().last().unwrap() == "Rejoined", reasons().join(", "));
        soon(&|| live::phase_of(first.id) == Some(live::Phase::Playing));
        let before = reasons().len();
        write_log(&first, &["[FLog::Network] Client has been disconnected with reason: Teleporting to another server"]);
        joins(&first, &accounts[0], 4);
        quiet();
        check_with("another server the game sent it to is none", reasons().len() == before && live::phase_of(first.id) == Some(live::Phase::Playing), reasons().join(", "));
        let before = reasons().len();
        write_log(&first, &["[FLog::Network] Sending disconnect with reason: 267"]);
        check_with("a kick is clipped", soon(&|| reasons().len() == before + 1), reasons().join(", "));

        // Every event has its own switch
        let mut place = 20;
        let mut loses = |code: u32| {
            place += 1;
            joins(&first, &accounts[0], place);
            soon(&|| live::phase_of(first.id) == Some(live::Phase::Playing));
            let before = reasons().len();
            write_log(&first, &[&format!("[FLog::Network] Sending disconnect with reason: {code}")]);
            soon(&|| live::phase_of(first.id) == Some(live::Phase::Lost));
            quiet();
            reasons().len() - before
        };
        check("all of them are on at first", clipping::EVENTS.iter().all(|event| settings::on("Clipping", event)));
        for event in clipping::EVENTS { set("Clipping", event, "false") }
        check_with("with all of them off nothing is recorded for it", soon(&|| last("wishes")["auto"].is_null() && named(0)["auto"] == false), last("wishes"));
        check("nor clipped", loses(267) == 0);
        set("Clipping", "Disconnect", "true");
        check("one of them is enough to record", soon(&|| last("wishes")["auto"] == json!({ "seconds": 30, "high": 720 }) && named(0)["auto"] == true));
        check_with("only that one is clipped", [loses(277), loses(267), loses(278), loses(288)] == [1, 0, 0, 0], reasons().join(", "));
        for event in clipping::EVENTS { set("Clipping", event, "true") }
        let kind = |code| live::Loss { code, text: String::new() }.event();
        check("every loss has its switch", [1, 267, 278, 277, 264, 288, 999, 285].map(kind) == [Some("Crash"), Some("Kick"), Some("Idle"), Some("Disconnect"), Some("Disconnect"), Some("Shutdown"), Some("Disconnect"), None]);
        check("a kick with its own text is a kick", live::Loss::read("[FLog::Network] Client has been disconnected with reason: You are too slow").and_then(|loss| loss.event()) == Some("Kick"));
        joins(&first, &accounts[0], 4);
        soon(&|| live::phase_of(first.id) == Some(live::Phase::Playing));
        quiet();
        let before = reasons().len();
        write_log(&first, &["[FLog::Network] Sending disconnect with reason: 285", "[FLog::SingleSurfaceApp] returnToLuaApp: ... App has been initialized, returning from game."]);
        quiet();
        check_with("leaving is not", reasons().len() == before, reasons().join(", "));

        // A window that was opened by hand
        pause(1500);
        let hand = from_website(557);
        joins_now(&hand, &accounts[1], 5);
        check("a window opened by hand is known for the hotkey", soon(&|| last("\"windows\"")["list"].items().iter().any(|window| window["id"] == hand.id)));
        check("but not for automatic clips", last("\"windows\"")["list"].items().iter().all(|window| window["id"] != hand.id || window["auto"] == false));
        let before = reasons().len();
        write_log(&hand, &["[FLog::Network] Sending disconnect with reason: 267"]);
        quiet();
        check_with("nothing of it is clipped by itself", reasons().len() == before, reasons().join(", "));

        // Accounts that are left out
        let known = |id: u32| last("\"windows\"")["list"].items().iter().any(|window| window["id"] == id);
        let leave_out = |account: &Account, out: bool| { call("accounts.window", &json!({ "ids": [account.user_id.to_string()], "values": { "noClips": out } })).unwrap(); };
        leave_out(&accounts[1], true);
        check("an account that is left out is not recorded", soon(&|| !known(hand.id)));
        check("that changes nothing else about its window", !accounts::has_own(&accounts[1]));
        joins(&first, &accounts[0], 6);
        check("the others still are", soon(&|| known(first.id)) && !known(hand.id));
        leave_out(&accounts[0], true);
        soon(&|| !known(first.id));
        let before = reasons().len();
        write_log(&first, &["[FLog::Network] Sending disconnect with reason: 267"]);
        quiet();
        check_with("nor clipped when it is kicked", reasons().len() == before && !known(first.id), reasons().join(", "));
        for account in &accounts { leave_out(account, false) }
        check("turned on again, both are recorded", soon(&|| known(first.id) && known(hand.id)));

        // Discord
        let posts = || roblox().posts.clone();
        let auto = |name: &str| { let file = clip(name); say(json!({ "say": "saved", "id": first.id, "auto": "You were kicked", "file": file, "seconds": 30, "size": 6 })); file };
        let silent = events("clip").len();
        let kept = auto("Auto 1.mp4");
        pause(500);
        check("an automatic clip makes no card and is not sent by itself", events("clip").len() == silent && posts().is_empty() && kept.is_file());
        call("discord.set", &json!({ "link": format!("https://discord.com/api/webhooks/123456789012345678/{}", "t".repeat(60)) })).unwrap();
        set("Clipping", "Send", "true");
        let kept = auto("Auto 2.mp4");
        check_with("it is sent with the reason, the game and the account", until(|| posts().len() == 1) && ["Auto 2.mp4", "You were kicked", "video/mp4", "a clip", "\"One\""].iter().all(|part| posts()[0].contains(part)), posts().join("\n"));
        pause(300);
        check("it stays on the PC", kept.is_file());
        set("Clipping", "Delete", "true");
        roblox().busy_discord = 1;
        let gone = auto("Auto 3.mp4");
        check("with Auto Delete it is gone after it was sent", until(|| posts().len() == 2 && !gone.exists()));
        check("clips made by hand never are", own.is_file() && kept.is_file());
        say(json!({ "say": "saved", "id": first.id, "auto": null, "file": own, "seconds": 30, "size": 6 }));
        pause(500);
        check("nor are they sent", posts().len() == 2 && own.is_file());
        // While it waits for Discord it gets another name.
        roblox().busy_discord = 1;
        let old = auto("Auto 5a.mp4");
        until(|| roblox().busy_discord == 0);
        let renamed = call("clips.rename", &json!({ "file": old, "name": "Best moment", "tag": "" })).unwrap();
        let new = PathBuf::from(renamed["file"].as_str().unwrap());
        check_with("one that got another name while it waited is sent and deleted too", !old.exists() && until(|| posts().len() == 3 && !new.exists()) && posts()[2].contains("Best moment.mp4"), format!("{} {new:?}", posts().len()));
        settings::change("Discord", "Webhook", "").unwrap();
        let kept = auto("Auto 4.mp4");
        check("without a webhook nothing is deleted", until(|| events("toast").iter().any(|toast| toast.to_string().contains("Add a webhook first"))) && kept.is_file());

        // On and off
        let ends = || count("end");
        let before = ends();
        set("Clipping", "Enabled", "false");
        check("turned off, the recorder ends by itself", soon(&|| ends() == before + 1));
        let starts = || heard().iter().filter(|line| line.starts_with("start")).count();
        let before = starts();
        quiet();
        check("and stays away", starts() == before);
        let (half, mine) = (clip("Game 2027-01-01 18-13-00 (2).unfinished"), clip("mine.unfinished"));
        set("Clipping", "Enabled", "true");
        check("on again, it starts again", soon(&|| starts() == before + 1));
        check("what is left of a clip that never got finished is deleted", until(|| !half.exists()) && mine.is_file() && kept.is_file());
        check("with a key every window is recorded", soon(&|| known(first.id) && known(hand.id)));
        set("Clipping", "Hotkey", "");
        check("without one only those that can be clipped by themselves", soon(&|| known(first.id) && !known(hand.id)));
        let round = || { let (began, over) = (starts(), ends()); set("Clipping", "Enabled", "false"); let gone = soon(&|| ends() == over + 1); set("Clipping", "Enabled", "true"); gone && soon(&|| starts() == began + 1) };
        let holds = || { let mut count = 0; unsafe { windows::Win32::System::Threading::GetProcessHandleCount(windows::Win32::System::Threading::GetCurrentProcess(), &mut count) }.unwrap(); count };
        for _ in 0..3 { round(); }
        pause(300);
        let first_time = holds();
        let all = (0..15).all(|_| round());
        pause(300);
        check_with("turned off and on many times, nothing is left behind", all && holds() <= first_time + 5, format!("{first_time} handles, then {}", holds()));
        println!("       {first_time} handles, after 15 times {}", holds());
        set("Clipping", "Auto", "false");
        set("Clipping", "Hotkey", "");
        let before = ends();
        check("without a key and without automatic clips there is no recorder", soon(&|| ends() == before + 1));
        set("Clipping", "Hotkey", "119");
        let before = starts();
        check("with a key there is", soon(&|| starts() == before + 1));

        // Other games
        let elsewhere = pretend::folder().join("Other");
        fs::create_dir_all(&elsewhere).unwrap();
        let mut game = pretend::start_in(&elsewhere, &format!("{}Other", pretend::player()), "--hidden", false).unwrap();
        let file = elsewhere.join(format!("{}Other.exe", pretend::player()));
        let add = |on: bool, name: &str| set("Clipping", "Games", &json!([{ "file": file, "name": name, "on": on }]).to_string());
        let other = || last("\"windows\"")["list"].items().iter().find(|window| window["id"] == game.id()).cloned().unwrap_or_default();
        add(true, "Hollow Knight");
        pause(700);
        quiet();
        check("other games are off at first", !settings::on("Clipping", "Others") && other().is_null());
        set("Clipping", "Others", "true");
        check_with("turned on, a game that was added is recorded", soon(&|| other()["game"] == "Hollow Knight") && other()["window"].whole().is_some_and(|window| window != 0), last("\"windows\""));
        set("Clipping", "Auto", "true");
        check("but never by itself", soon(&|| last("\"windows\"")["list"].items().iter().any(|window| window["auto"] == true)) && other()["auto"] == false);
        add(false, "Hollow Knight");
        check("turned off in the list it is not", soon(&|| other().is_null()) && known(first.id));
        add(true, "Hollow Knight");
        soon(&|| !other().is_null());
        set("Clipping", "Hotkey", "");
        check("without a key nobody could clip it, so it is not recorded", soon(&|| other().is_null()) && known(first.id));
        set("Clipping", "Hotkey", "119");
        check("with one it is again", soon(&|| !other().is_null()));
        set("Clipping", "Auto", "false");

        // The gallery. Every file here has another size, like real clips.
        let made = |name: &str, size: usize| { let file = paths::clips().join(name); fs::write(&file, vec![7; size]).unwrap(); file };
        let gallery = || call("clips.list", &json!({})).unwrap().items().to_vec();
        let shown = |file: &Path| gallery().into_iter().find(|clip| clip["file"] == json!(file)).unwrap_or_default();
        let saves = |id: u32, file: &Path| { forget_events(); say(json!({ "say": "saved", "id": id, "auto": null, "file": file, "seconds": 30, "size": 6 })); until(|| events("clip").iter().any(|card| card["kind"] == "saved")) };
        let (theirs, ours, old) = (made("Hollow Knight 2027-01-01 20-00-00.mp4", 101), made("Some Game 2027-01-01 20-01-00.mp4", 102), made("Old Game 2026-01-01 20-01-00 (2).mp4", 103));
        check("clips are written down", saves(game.id(), &theirs) && saves(first.id, &ours));
        let about = |file: &Path| { let clip = shown(file); [clip["program"].words(), clip["game"].words(), clip["tag"].words()] };
        check_with("one of another game shows that game", about(&theirs) == [file.to_string_lossy().into_owned(), "Hollow Knight".into(), String::new()], shown(&theirs));
        check_with("one of Roblox shows Roblox, with the game as its tag", about(&ours)[..2] == ["roblox", "Roblox"] && !about(&ours)[2].is_empty() && about(&ours)[2] != "Some Game", shown(&ours));
        check_with("for an old one its name has to do", about(&old) == ["roblox", "Roblox", "Old Game"], shown(&old));
        add(true, "HK");
        check("a game with a new name has it on its clips too", about(&theirs)[1] == "HK");
        let rename = |file: &Path, name: &str, tag: &str| call("clips.rename", &json!({ "file": file, "name": name, "tag": tag })).map(|v| PathBuf::from(v["file"].words()));
        let (tag, renamed) = (about(&ours)[2].clone(), rename(&ours, " Best:  win? ", &about(&ours)[2]).unwrap());
        check_with("a clip gets another name", renamed == paths::clips().join("Best win.mp4") && !ours.exists() && about(&renamed) == ["roblox".into(), "Roblox".into(), tag], shown(&renamed));
        let old = rename(&old, "best win", " My   tag ").unwrap();
        check_with("a name that is taken gets a number, and the tag changes", old == paths::clips().join("best win (2).mp4") && about(&old) == ["roblox", "Roblox", "My tag"], shown(&old));
        check("only the tag", rename(&old, "best win (2)", "").unwrap() == old && about(&old)[2].is_empty());
        let capital = rename(&renamed, "BEST WIN", "x").unwrap();
        check("only other capital letters", capital == paths::clips().join("BEST WIN.mp4") && gallery().iter().any(|clip| clip["name"] == "BEST WIN"));
        check("names Windows has for itself", rename(&capital, "CON", "x").unwrap() == paths::clips().join("CON_.mp4"));
        let strange = pretend::folder().join("strange.mp4");
        fs::write(&strange, "x").unwrap();
        check("no name and other files are refused", rename(&old, " ?. ", "").is_err() && rename(&strange, "a", "").is_err() && rename(&old, r"..\out", "").unwrap().parent() == Some(&paths::clips()) && strange.is_file());
        let mine = made("holiday.mp4", 104);
        let sure: Vec<_> = clips::made(&paths::clips(), &paths::clip_facts()).into_iter().map(|clip| clip.0).collect();
        check("renamed clips still count as clips, other videos don't", sure.contains(&paths::clips().join("CON_.mp4")) && !sure.contains(&mine) && shown(&mine)["game"] == "");
        check("the newest one is first", { let all = gallery(); all[0]["file"] == json!(mine) && all.len() > 5 });
        let gone = call("clips.delete", &json!({ "files": [theirs, mine, strange, paths::clips().join("nothing.mp4")] })).unwrap();
        check("deleting takes only clips", gone == 0 && !theirs.exists() && !mine.exists() && strange.is_file());

        // Trouble
        let before = starts();
        soon(&|| heard().last().is_some_and(|line| line.contains("\"windows\"")));
        order("exit 3");
        check("with another graphics chip it starts again at once", soon(&|| starts() == before + 1) && heard().iter().any(|line| line == "start 0x800000001"));
        // Also one that could record for a moment each time
        for _ in 0..8 { let before = starts(); say(json!({ "say": "on", "id": first.id })); order("exit 4"); if !until_for(1.5, || { tick(); starts() > before }) { break } }
        check_with("after a few crashes it gives up", clipping::trouble() == "Clipping stopped working", clipping::trouble());
        check("the page and a message say so", until(|| events("addons").last().is_some_and(|view| view["trouble"] == "Clipping stopped working") && events("toast").iter().any(|toast| toast.to_string().contains("Clipping stopped working"))));
        let before = starts();
        quiet();
        check("it is not tried again and again", starts() == before);
        set("Clipping", "Enabled", "false");
        set("Clipping", "Enabled", "true");
        check("turning it off and on is a new try", soon(&|| starts() == before + 1) && clipping::trouble().is_empty());
        say(json!({ "say": "none", "text": "no encoder" }));
        check("a PC that can't record says so at once", until(|| clipping::trouble() == "This PC can't record clips"));
        set("Clipping", "Enabled", "false");
        set("Clipping", "Enabled", "true");
        let before = starts();
        soon(&|| starts() == before + 1);

        // The app closes
        soon(&|| known(first.id));
        call("discord.set", &json!({ "link": format!("https://discord.com/api/webhooks/123456789012345678/{}", "t".repeat(60)) })).unwrap();
        let steps = || events("closing").iter().map(|step| step.words()).collect::<Vec<_>>();
        // Closes while the recorder needs this long for its last clips. Returns how long that took, and whether everything was done by then.
        let close = |slow: u64, meanwhile: &dyn Fn()| {
            pause(400);
            soon(&|| clipping::working() && known(first.id));
            order(&format!("slow {slow}"));
            pause(150);
            forget_events();
            let (before, began) = (ends(), Instant::now());
            let closing = std::thread::spawn(clipping::finish);
            pause(60);
            meanwhile();
            let begun = starts();
            while !closing.is_finished() { tick(); pause(20) }
            closing.join().unwrap();
            (began.elapsed().as_millis() as u64, ends() == before + 1 && starts() == begun && !clipping::working())
        };
        let on_again = || { let before = starts(); clipping::go_on(); soon(&|| starts() == before + 1) };

        let (took, done) = close(0, &|| {});
        check_with("without a clip the app closes at once", done && took < 250 && steps().is_empty(), format!("{took} ms, {:?}", steps()));
        let before = starts();
        quiet();
        check("and no recorder starts anymore", starts() == before);
        check("when it stays open after all, one does", on_again() && steps().last().unwrap().is_empty());
        let (took, done) = close(1500, &|| say(json!({ "say": "saved", "id": first.id, "auto": null, "file": own, "seconds": 30, "size": 6 })));
        check_with("closing waits until the clip is saved, and says so", done && took >= 1500 && steps() == ["saving"] && events("clip").is_empty(), format!("{took} ms, {:?}", steps()));
        check("a second time there is nothing to wait for", { let now = Instant::now(); clipping::finish(); now.elapsed() < Duration::from_millis(50) });
        on_again();
        let (_, done) = close(600, &|| say(json!({ "say": "lost", "id": first.id, "auto": null, "text": "x" })));
        check_with("a clip that could not be saved is told", done && steps() == ["saving", "lost"], format!("{:?}", steps()));
        on_again();
        let (sent, last_one) = (posts().len(), clip("Auto 5.mp4"));
        roblox().busy_discord = 2;
        let (took, done) = close(500, &|| say(json!({ "say": "saved", "id": first.id, "auto": "You were kicked", "file": last_one, "seconds": 30, "size": 6 })));
        check_with("an automatic one is sent before the app closes", done && posts().len() == sent + 1 && !last_one.exists() && steps() == ["saving", "sending"], format!("{took} ms, {:?}, {} sent", steps(), posts().len() - sent));
        on_again();
        roblox().offline = true;
        let kept = clip("Auto 6.mp4");
        say(json!({ "say": "saved", "id": first.id, "auto": "You were kicked", "file": kept, "seconds": 30, "size": 6 }));
        pause(300);
        let (took, done) = close(0, &|| {});
        roblox().offline = false;
        check_with("without internet it doesn't wait for Discord, and the clip stays", done && took < 1500 && kept.is_file(), format!("{took} ms"));
        on_again();
        let (took, _) = close(60_000, &|| {});
        check_with("a stuck recorder is ended", (4000..9000).contains(&took) && !clipping::working(), format!("{took} ms"));
        on_again();
        pause(400);
        order("slow 900");
        pause(150);
        let (before, began) = (ends(), Instant::now());
        crate::ui::run::shut_down();
        check_with("Windows shutting down waits for the clip too", ends() == before + 1 && began.elapsed() >= Duration::from_millis(900), format!("{} ms", began.elapsed().as_millis()));
        on_again();
        settings::change("Discord", "Webhook", "").unwrap();
        soon(&|| known(first.id));

        // The end
        pause(500); // The one before is done too.
        check("stopping waits for the clip that is being saved", { let before = ends(); clipping::stop(); ends() == before + 1 });
        let before = starts();
        soon(&|| starts() == before + 1);
        let before = heard().len();
        let renewing = std::thread::spawn(addons::install);
        while !renewing.is_finished() { tick(); pause(10) }
        let steps = || heard()[before..].iter().filter_map(|line| line.split(' ').next().filter(|word| ["start", "end"].contains(word)).map(str::to_owned)).collect::<Vec<_>>().join(" ");
        check_with("while it is renewed the old one finishes before another one starts", renewing.join().unwrap().is_ok() && ["end", "end start"].contains(&steps().as_str()), steps());
        soon(&|| steps().ends_with("start"));
        let over = ends();
        end_players();
        set("Clipping", "Others", "false");
        let left = Instant::now();
        while left.elapsed() < Duration::from_millis(2800) { tick(); pause(60) }
        check("with a key it stays for the last game", ends() == over);
        check("it ends a while after that", soon(&|| ends() == over + 1));
        set("Clipping", "Others", "true");
        let before = starts();
        check("another game is enough to start it, without any Roblox", soon(&|| starts() == before + 1 && other()["game"] == "HK"));
        let over = ends();
        _ = game.kill();
        _ = game.wait();
        check("it ends after that one too", soon(&|| ends() == over + 1));
        let before = starts();
        quiet();
        check("and nothing starts without one", starts() == before);
        *lock(&clipping::INSTEAD) = None;
    }

    pub fn edited_clips() {
        use recorder::{count, last, order, say};
        use crate::core::editor::{self, Editor, Words};
        *lock(&clipping::INSTEAD) = Some(recorder::command);
        fs::create_dir_all(paths::clips()).unwrap();
        let clip = |name: &str, text: &str| { let file = paths::clips().join(name); fs::write(&file, text).unwrap(); file.to_string_lossy().into_owned() };
        let read = |file: &str| fs::read_to_string(file).unwrap_or_default();
        let left = || fs::read_dir(paths::clips()).unwrap().flatten().filter(|entry| entry.file_name().to_string_lossy().ends_with(".unfinished")).count();
        let woken = Arc::new(AtomicUsize::new(0));
        let open = || { let woken = woken.clone(); let before = count("start"); let editor = Editor::start(move || { woken.fetch_add(1, Ordering::SeqCst); }).unwrap(); until(|| count("start") == before + 1); order("slow 0"); editor };
        // Waits for this news, and returns it.
        let hears = |editor: &Editor, what: &str| { let found = Mutex::new(None); until(|| { for news in editor.news() { if news["say"] == what { *lock(&found) = Some(news) } } lock(&found).is_some() }); found.into_inner().unwrap().unwrap_or_default() };
        // The program says that the video is done, with this inside of it.
        let makes = |text: &str| { until(|| count("\"make\"") > 0 && last("\"make\"")["to"].is_string()); let to = last("\"make\"")["to"].words(); fs::write(&to, text).unwrap(); to };
        let forget = || fs::write(recorder::folder().join("heard.txt"), "").unwrap();

        let one = clip("Blox Fruits 2027-01-01 21-14-05.mp4", "the first");
        let mut editor = open();
        check("it is told what to do", { editor.tell(&json!({ "do": "look", "file": one })); until(|| last("look")["file"] == one) });
        check("what it says arrives, and wakes the window", { say(json!({ "say": "clip", "file": one, "seconds": 3 })); hears(&editor, "clip")["seconds"] == 3 && woken.load(Ordering::SeqCst) > 0 });
        check("without a picture there is none", editor.take().is_none());

        editor.make(&one, false, vec![Words { at: [10, -5], size: [1, 1], from: 1.0, until: 2.0, dots: b"abc\n".to_vec() }]).unwrap();
        let to = makes("a new one");
        check_with("the texts go with it", last("\"make\"")["texts"] == json!([{ "x": 10, "y": -5, "wide": 1, "high": 1, "from": 1.0, "until": 2.0 }]) && count("abc") == 1, last("\"make\""));
        clipping::tidy(&paths::clips());
        check("a video that is being made is not taken for a leftover", Path::new(&to).is_file());
        say(json!({ "say": "made", "file": to, "seconds": 3.0, "copied": false, "took": 1 }));
        let kept = hears(&editor, "kept");
        let second = paths::clips().join("Blox Fruits 2027-01-01 21-14-05 (2).mp4");
        check_with("saved as a new clip", kept["file"] == json!(second) && kept["instead"] == false && read(&one) == "the first" && fs::read_to_string(&second).unwrap() == "a new one" && left() == 0, &kept);
        forget();
        editor.make(&one, true, vec![]).unwrap();
        let to = makes("edited");
        say(json!({ "say": "made", "file": to, "seconds": 3.0, "copied": true, "took": 1 }));
        let kept = hears(&editor, "kept");
        check_with("saved instead of the old one", kept["file"] == one && kept["instead"] == true && read(&one) == "edited" && left() == 0, &kept);
        forget();
        refused("a clip that is gone can't be edited", "gone", editor.make(&second.with_file_name("gone.mp4").to_string_lossy(), true, vec![]));
        editor.make(&one, true, vec![]).unwrap();
        until(|| count("\"make\"") > 0);
        say(json!({ "say": "failed", "text": "The drive is almost full" }));
        check("when it did not work the clip stays", hears(&editor, "failed")["text"] == "The drive is almost full" && read(&one) == "edited");

        // Closing
        check("it is known that it runs", clipping::working());
        let began = Instant::now();
        clipping::stop();
        check_with("without a video it ends at once", began.elapsed() < Duration::from_millis(600) && !clipping::working(), format!("{} ms", began.elapsed().as_millis()));
        check("the window can start a new one then", hears(&editor, "gone")["say"] == "gone");
        refused("until then no video can be made", "not running", editor.make(&one, true, vec![]));
        drop(editor);
        forget();
        let editor = open();
        editor.make(&one, true, vec![]).unwrap();
        let to = makes("edited twice");
        let began = Instant::now();
        let closing = std::thread::spawn(clipping::finish);
        pause(700);
        let waits = !closing.is_finished();
        say(json!({ "say": "made", "file": to, "seconds": 3.0, "copied": true, "took": 1 }));
        closing.join().unwrap();
        check_with("closing waits for the video, and says so", waits && began.elapsed() < Duration::from_secs(3) && read(&one) == "edited twice" && left() == 0 && events("closing").iter().any(|step| step == "saving") && !events("closing").iter().any(|step| step == "lost"), format!("{} ms, {:?}", began.elapsed().as_millis(), events("closing")));
        drop(editor);
        clipping::go_on();

        // Broken
        forget();
        let editor = open();
        editor.make(&one, true, vec![]).unwrap();
        makes("half of it");
        order("exit 1");
        check("when it breaks the window is told", hears(&editor, "gone")["say"] == "gone" && !clipping::working());
        check("and half a video does not stay", left() == 0 && read(&one) == "edited twice");
        drop(editor);
        forget();
        let editor = open();
        editor.tell(&json!({ "do": "look", "file": one }));
        until(|| count("look") == 1);
        // It can't say that it is ready then, so what it was told is said again.
        check("nothing is said twice without a reason", count("start") == 1);
        drop(editor);
        check("closing the editor ends it", until(|| !clipping::working()) && count("end") == 1);
        check("nothing of it is used when it is closed", !editor::makes(Path::new(&one)));
        *lock(&clipping::INSTEAD) = None;
    }

    pub fn files() {
        // A file with a password, written by the .NET version with libsodium, the way the original manager does.
        const PASSWORD: &str = "Pässwort ✨ 1";
        let old = include_bytes!("test_data/password_file.bin").to_vec();
        let text = include_str!("test_data/password_file.json");
        let hash = cryptography::hash(PASSWORD);

        // While something is saved, the file before it must stay until the new one is there.
        let saved = paths::inside("always_there.json");
        let done = AtomicBool::new(false);
        paths::write_safely(&saved, &[b'x'; 4000]).unwrap();
        let (looks, gone, half, failed) = std::thread::scope(|scope| {
            let writer = scope.spawn(|| { let failed = (0..400).filter(|_| paths::write_safely(&saved, &[b'y'; 4000]).is_err()).count(); done.store(true, Ordering::Relaxed); failed });
            let (mut looks, mut gone, mut half) = (0, 0, 0);
            while !done.load(Ordering::Relaxed) {
                looks += 1;
                match fs::read(&saved) { Ok(data) => half += (data.len() != 4000) as i32, Err(error) => gone += (error.raw_os_error() == Some(2)) as i32 }
            }
            (looks, gone, half, writer.join().unwrap())
        });
        check_with("a file is never missing or half while it is saved", looks > 400 && gone == 0 && half == 0 && failed == 0, format!("{looks} looks, {gone} missing, {half} half, {failed} not saved"));

        check("reads a password file of the original", cryptography::unlock(&old, &hash).unwrap().as_deref() == Some(text));
        check("reads its own password file", cryptography::unlock(&cryptography::lock("ünïcode ✨", &hash).unwrap(), &hash).unwrap().as_deref() == Some("ünïcode ✨"));
        check("reads its own Windows file", cryptography::read(&cryptography::protect("[]").unwrap()).unwrap() == "[]");
        check("reads a Windows file of the original", cryptography::read(&cryptography::protect_like_others(text).unwrap()).unwrap() == text);
        check("knows both kinds of password files", cryptography::has_password(&old) && cryptography::has_password(&cryptography::lock("[]", &hash).unwrap()) && !cryptography::has_password(&cryptography::protect("[]").unwrap()));
        check("saves with its own name", cryptography::lock("[]", &hash).unwrap().starts_with(b"Caliburn Account Manager | GiselleGewelle | AstolfoRiderOfBlack."));

        // The same account as in the checks of the .NET version.
        let hash = cryptography::hash("test1234");
        let old = cryptography::lock(r#"[{"Valid":true,"SecurityToken":"old","Username":"OldUser","LastUse":"2026-01-02T03:04:05","Group":"2 Farm","UserID":77,"Fields":{"SavedPlaceId":"1818"},"LastAttemptedRefresh":"0001-01-01T00:00:00","BrowserTrackerID":"123","Alias":"Alt","Description":"Text","Password":"secret"}]"#, &hash).unwrap();
        let folder = pretend::folder().join("other");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("AccountData.json"), &old).unwrap();
        fs::write(folder.join("FavoriteGames.json"), r#"[{"Details":{"placeId":1818,"name":"Old favorite"},"PrivateServer":""}]"#).unwrap();
        fs::write(folder.join("RecentGames.json"), r#"[{"Details":{"placeId":1819,"name":"Old recent"},"ImageUrl":""}]"#).unwrap();
        let from = folder.to_string_lossy().into_owned();

        fresh(&[]);
        check("asks for the password of another manager", accounts::import(&from, "").unwrap()["locked"] == true);
        refused("refuses a wrong password", "Wrong password", accounts::import(&from, "wrong"));
        let result = accounts::import(&from, "test1234").unwrap();
        check_with("imports accounts and favorites", result["added"] == 1 && result["games"] == 1, &result);
        let account = one("77");
        check("keeps every value", account.field("SavedPlaceId") == "1818" && account.read(|data| data.username == "OldUser" && data.alias == "Alt" && data.password == "secret" && data.group == "2 Farm" && data.tracker == "123" && data.description == "Text" && data.last_use.write() == "2026-01-02T03:04:05"));
        check("leaves the other folder alone", fs::read(folder.join("AccountData.json")).unwrap() == old && fs::read_dir(&folder).unwrap().count() == 3);
        check("imports twice without copies", accounts::import(&from, "test1234").unwrap()["added"] == 0 && accounts::count() == 1);

        let locked = || cryptography::has_password(&fs::read(paths::accounts()).unwrap());
        accounts::protect("abcd", "").unwrap();
        check("locks with a password", locked());
        refused("asks for the current password", "Wrong password", accounts::protect("", "nope"));
        accounts::load();
        check("starts locked", accounts::status() == State::Locked);
        accounts::save_now();
        check("never overwrites a locked file", locked());
        refused("does not open with a wrong password", "Wrong password", accounts::unlock("wrong"));
        accounts::unlock("abcd").unwrap();
        check("opens again", accounts::status() == State::Ready && one("77").read(|data| data.password == "secret"));
        accounts::protect("", "abcd").unwrap();
        check("goes back to Windows protection", saved_text().contains("OldUser"));
        let beside = |ending| paths::with(&paths::accounts(), ending);
        check("the backup follows", cryptography::read(&fs::read(beside(".backup")).unwrap()).unwrap().contains("OldUser"));

        fs::write(paths::accounts(), "broken").unwrap();
        accounts::load();
        check("a broken file is kept aside", accounts::status() == State::Broken && fs::read_to_string(beside(".bak")).unwrap() == "broken");
        accounts::use_backup().unwrap();
        check("the backup opens", accounts::status() == State::Ready && accounts::find("77").is_some());

        set("General", "SavedJobId", "x=1; # \"quoted\"");
        set("General", "SavedPlaceId", "");
        set("Watcher", "ExpectedWindowTitle", " Roblox ");
        settings::load().unwrap();
        check_with("settings survive a restart", settings::get("General", "SavedJobId") == "x=1; # \"quoted\"" && settings::get("General", "SavedPlaceId").is_empty(), settings::get("General", "SavedJobId"));
        set("General", "SavedJobId", "");

        theme::save(&json!({ "FormsBG": "#123456", "ButtonsBG": "red", "Nope": "#111111" })).unwrap();
        let theme = theme::load(None).unwrap();
        check("theme keeps valid colors only", theme["FormsBG"] == "#123456" && theme["ButtonsBG"] != "red" && !fs::read_to_string(paths::theme()).unwrap().contains("Nope"));
        theme::reset().unwrap();
    }

    pub fn logins() {
        fresh(&[]);
        let (first, second, unknown) = { let mut roblox = roblox(); (roblox.add(1, "First").cookie.clone(), roblox.add(2, "Second").cookie.clone(), roblox.new_cookie()) };

        let result = accounts::add_cookies(&format!("text {first}\r\n{second}\n{first}\n{unknown}")).unwrap();
        check_with("adds every cookie once", accounts::count() == 2 && result["failed"] == 1 && result["added"].items().len() == 2, &result);
        refused("explains a text without cookies", "no Roblox cookie", accounts::add_cookies("hello"));

        let view = Value::Array(accounts::views()).to_string();
        accounts::all()[0].edit(|data| data.password = "HiddenPassword".into());
        check("the page never gets cookies or passwords", !view.contains("WARNING") && !accounts::view(&accounts::all()[0]).to_string().contains("HiddenPassword"));

        check("saves to disk", saved_text().contains("First") && saved_text().contains(&second));

        let second = { let mut roblox = roblox(); let new = roblox.new_cookie(); roblox.people[1].cookie = new.clone(); new };
        accounts::check_sessions(&accounts::all(), &Stop::default()).unwrap();
        check("notices a signed out account", one("2").session() == Session::Expired && one("1").session() == Session::Good);
        accounts::add(&second, None, None).unwrap();
        check("logging in again replaces the cookie", accounts::count() == 2 && token("2") == second && one("2").session() == Session::Good);

        roblox().offline = true;
        accounts::check_sessions(&accounts::all(), &Stop::default()).unwrap();
        check("being offline is not signed out", accounts::all().iter().all(|account| account.session() == Session::Good));
        check("explains being offline", accounts::add_cookies(&first).unwrap()["problem"].words().contains("No connection"));
        roblox().offline = false;

        one("1").edit(|data| data.last_use = Moment::days_before_now(30));
        one("2").set_field(NO_REFRESH, "true");
        one("2").edit(|data| data.last_use = Moment::days_before_now(30));
        accounts::refresh_cookies().unwrap();
        let now = roblox().people[0].cookie.clone();
        check("renews old cookies", roblox().asked("logoutfromallsessions") > 0 && now != first && token("1") == now);
        check("skips accounts that keep theirs", token("2") == second);

        log::warn(&format!("test {now} gameinfo:SECRET+ accessCode=abc-def"));
        let log = fs::read_to_string(paths::log()).unwrap();
        check("the log has no cookies or tickets", !log.contains(&now) && !log.contains("SECRET") && !log.contains("abc-def") && !log.contains("TICKET"));

        let outside = http::Ask::get("https://example.com/").by(&one("1")).send();
        let plain = http::Ask::get("http://www.roblox.com/").by(&one("1")).send();
        check("cookies only go to roblox.com", matches!(outside, Err(Fail::Error(_))) && matches!(plain, Err(Fail::Error(_))) && !http::is_roblox("notroblox.com") && !http::is_roblox("roblox.com.example.com"));
    }

    pub fn listing() {
        fresh(&["bravo", "Alpha", "123", "delta"]);
        accounts::edit(&strings(&["100", "101"]), &json!({ "group": "1 Mains", "alias": "A", "fav": true })).unwrap();
        check("edits several at once", accounts::all().iter().filter(|account| account.field("Favorite") == "true" && account.read(|data| data.group == "1 Mains" && data.alias == "A")).count() == 2);
        refused("limits the alias", "too long", accounts::edit(&strings(&["100"]), &json!({ "alias": "x".repeat(51) })));

        let order = || accounts::all().iter().map(|account| account.id()).collect::<Vec<_>>().join(",");
        accounts::move_to(&strings(&["103"]), "100", false, None).unwrap();
        check("moves into the group of another", accounts::all()[0].id() == "103" && group("103") == "1 Mains");
        accounts::move_to(&strings(&["100", "103"]), "102", true, None).unwrap();
        check_with("moves several behind another", order() == "101,102,103,100", order());
        accounts::sort_by_name();
        let names = accounts::all().iter().map(|account| account.username()).collect::<Vec<_>>().join(",");
        check_with("sorts by name", names == "123,Alpha,bravo,delta", names);
        accounts::rename_group("1 Mains", "");
        check("a removed group moves to Default", group("101") == "Default");

        accounts::edit(&strings(&["100"]), &json!({ "savedPlace": "1818", "savedJob": "" })).unwrap();
        check("forgets saved games", accounts::clear_saved_games() == 1 && one("100").field(SAVED_PLACE).is_empty());

        accounts::remove(&strings(&["100"]));
        check("removes", accounts::count() == 3);
        check("the change is on disk", until(|| !saved_text().contains("bravo")));

        // 300 changes in a burst become a few messages and a few writes.
        forget_events();
        let begun = Instant::now();
        for _ in 0..300 { accounts::changed(101) }
        until(|| !events("accounts").is_empty());
        println!("       the first one after {} ms", begun.elapsed().as_millis());
        pause(300);
        check_with("bundles changes for the window", (1..=3).contains(&events("accounts").len()), events("accounts").len());
    }

    pub fn groups_and_tags() {
        fresh(&["One", "Two", "Three"]);
        let names = || { let groups: Vec<String> = serde_json::from_str(&settings::get("General", "Groups")).unwrap_or_default(); groups.join(",") };

        accounts::add_group(" Farm ").unwrap();
        accounts::add_group("Main").unwrap();
        check_with("makes groups without accounts", names() == "Farm,Main", names());
        refused("a group is made once", "already", accounts::add_group("Farm"));
        refused("it needs a name", "Enter", accounts::add_group("  "));
        accounts::edit(&strings(&["100"]), &json!({ "group": "Farm" })).unwrap();
        accounts::rename_group("Farm", "Farming");
        check_with("a new name goes to the accounts and the empty groups stay", group("100") == "Farming" && names().contains("Farming") && names().contains("Main") && !names().split(',').any(|name| name == "Farm"), names());
        accounts::edit(&strings(&["100"]), &json!({ "group": "Default" })).unwrap();
        check_with("a group stays when its last account leaves", names().contains("Farming"), names());
        accounts::edit(&strings(&["101"]), &json!({ "group": "Farming" })).unwrap();
        accounts::rename_group("Farming", "");
        check_with("deleting one moves its accounts to Default", group("101") == "Default" && names() == "Main", names());

        // Tags
        let tags = |id: &str| one(id).read(|data| data.tags()).join(",");
        accounts::save_tag("", "Trade", "#FFB65C").unwrap();
        accounts::save_tag("", "Level 100", "#66C2FF").unwrap();
        refused("a tag is made once", "already", accounts::save_tag("", "Trade", "#FFB65C"));
        refused("a tag needs a real color", "color", accounts::save_tag("", "Other", "red"));
        for id in ["100", "101"] { accounts::tag(&strings(&[id]), "Trade", true).unwrap() }
        accounts::tag(&strings(&["100"]), "Level 100", true).unwrap();
        check_with("accounts can have several tags", tags("100") == "Trade,Level 100" && tags("101") == "Trade" && tags("102").is_empty(), tags("100"));
        accounts::save_tag("Trade", "Trading", "#FF0000").unwrap();
        check_with("a new name goes to the accounts", tags("100") == "Trading,Level 100" && tags("101") == "Trading", tags("100"));
        accounts::tag(&strings(&["101"]), "Trading", false).unwrap();
        check("a tag can be taken off", tags("101").is_empty());
        accounts::delete_tag("Trading");
        check_with("a deleted tag is gone everywhere", tags("100") == "Level 100" && !settings::get("General", "Tags").contains("Trading"), tags("100"));
        accounts::save_now();
        check("tags are saved with the account", saved_text().contains("Level 100"));
    }

    pub fn looking_back() {
        let accounts = fresh(&["One", "Two"]);
        let kinds = || history::view().items().iter().map(|entry| entry["kind"].words()).collect::<Vec<_>>().join(",");
        let count = |wanted: usize| until(|| history::view().items().len() == wanted);
        let before = tools::now();

        history::enter(7, Instant::now());
        history::joined(&accounts[0], before - 60_000, 1818, "Thing 1818", false);
        history::ended(7, &accounts[0], 1818, Some("Lost the connection".into()));
        count(2);
        history::joined(&accounts[0], tools::now(), 1818, "Thing 1818", true);
        history::failed(&accounts[1], "The game did not load");
        check_with("the newest is on top", kinds() == "failed,back,lost,joined", kinds());
        let lost = history::view()[2].clone();
        check_with("it knows who, where, why and how long", lost["id"] == "100" && lost["name"] == "One" && lost["place"] == 1818 && lost["text"] == "Lost the connection" && lost["seconds"].whole().is_some(), &lost);
        history::ended(9, &accounts[1], 1818, None);
        pause(200);
        check("a window that was never in a game leaves nothing", history::view().items().len() == 4);

        history::finish();
        let saved = fs::read_to_string(paths::history()).unwrap();
        check("it is saved", serde_json::from_str::<Value>(&saved).unwrap().items().len() == 4);
        set("General", "History", "false");
        history::failed(&accounts[1], "x");
        check("nothing is written down when it is off", history::view().items().len() == 4);
        set("General", "History", "true");
        for _ in 0..1005 { history::failed(&accounts[1], "x") }
        check("only the newest 1000 stay", history::view().items().len() == 1000);
        history::clear().unwrap();
        history::finish();
        check_with("clearing empties it", history::view().items().is_empty(), kinds());
    }

    pub fn friends_and_items() {
        fresh(&["One", "Two", "Three"]);
        { let mut roblox = roblox(); let me = &mut roblox.people[0]; me.friends = vec![101, 900, 102]; me.wanted = vec![801, 802, 803]; }
        let ok = |op: &str, args: Value| call(op, &args).unwrap_or_else(|error| { check_with(op, false, error); Value::Null });
        let ids = |list: &Value| list.items().iter().map(|friend| friend["id"].words()).collect::<Vec<_>>().join(",");

        let list = ok("friends.list", json!({ "id": "100" }));
        check_with("lists the friends with their names", list["friends"].items().len() == 3 && list["friends"].items().iter().any(|friend| friend["id"] == "900" && friend["name"] == "User900" && friend["display"] == "User900 D"), &list);
        check("and tells how many requests wait", list["requests"] == 3);
        check_with("requests have a time", ok("friends.requests", json!({ "id": "100" }))[0]["sent"].whole().is_some_and(|sent| sent > 1_700_000_000_000), ok("friends.requests", json!({ "id": "100" })));

        let done = ok("friends.accept", json!({ "id": "100", "users": ["801", "555", "802"] }));
        check_with("accepting stops at the first that fails and says so", done["done"] == json!(["801"]) && done["problem"].is_string(), &done);
        ok("friends.accept", json!({ "id": "100", "users": ["802"] }));
        check_with("accepted ones are friends", { let now = ok("friends.list", json!({ "id": "100" })); ids(&now["friends"]).contains("801") && ids(&now["friends"]).contains("802") && now["requests"] == 1 }, "");
        ok("friends.decline", json!({ "id": "100", "users": ["803"] }));
        ok("friends.remove", json!({ "id": "100", "users": ["900"] }));
        let now = ok("friends.list", json!({ "id": "100" }));
        check_with("declining and unfriending work", now["requests"] == 0 && !ids(&now["friends"]).contains("900"), &now);
        roblox().people[0].wanted = vec![1, 2];
        ok("friends.decline", json!({ "id": "100", "users": [], "all": true }));
        check("declines all at once", roblox().people[0].wanted.is_empty());
        let names = roblox().asked("users.roblox.com/v1/users");
        ok("friends.list", json!({ "id": "100" }));
        check("a name is asked for once", roblox().asked("users.roblox.com/v1/users") == names);

        // Items
        let all = ok("inventory", json!({ "ids": ["100", "101"], "kind": "accessories" }));
        let item = |id: &str| all["items"].items().iter().find(|item| item["id"] == id).cloned().unwrap_or_default();
        check_with("everyone's items are in one list", all["items"].items().len() == 4 && item("1")["have"] == json!({ "100": 1, "101": 1 }) && item("100")["have"] == json!({ "100": 1 }) && item("2")["have"]["101"] == 1, &all);
        check_with("with how many each has", all["accounts"].items().iter().all(|account| account["count"] == 3 && account["problem"].is_null()), &all["accounts"]);
        let all = ok("inventory", json!({ "ids": ["100"], "kind": "limiteds" }));
        check_with("two copies of a limited count twice", all["items"][0]["have"]["100"] == 2 && all["accounts"][0]["worth"] == 1800, &all);
        check_with("game passes too", ok("inventory", json!({ "ids": ["100"], "kind": "passes" }))["items"][0]["picture"] == "78", "");
        check("another kind is refused", call("inventory", &json!({ "ids": ["100"], "kind": "x" })).is_err());
        let limited = { roblox().limit_next = 1; ok("inventory", json!({ "ids": ["100", "101"], "kind": "accessories" })) };
        check_with("one that fails does not hide the other", limited["accounts"].items().len() == 2 && !limited["items"].items().is_empty(), &limited);
    }

    pub fn backups() {
        fresh(&["One", "Two"]);
        forget_favorites();
        game_store::load().unwrap();
        let photo = [b"\x89PNG\r\n\x1a\n".as_slice(), &[1; 50]].concat();
        let name = game_store::add_photo(&photo).unwrap();
        accounts::add_group("Farm").unwrap();
        accounts::save_tag("", "Trade", "#FFB65C").unwrap();
        accounts::edit(&strings(&["100"]), &json!({ "group": "Farm", "alias": "Boss" })).unwrap();
        accounts::tag(&strings(&["100"]), "Trade", true).unwrap();
        game_store::set("100", &json!([{ "id": "g1", "name": "Game", "slots": [{ "id": "s1", "name": "Slot", "photos": [name] }] }])).unwrap();
        places::add_favorite(1818, None, Some("Mine"), None).unwrap();
        history::failed(&one("100"), "The game did not load");
        set("AntiAfk", "Minutes", "9");
        set("Interface", "Bounds", "1,2,3,4");
        theme::save(&json!({ "FormsBG": "#123456" })).unwrap();
        let old_token = token("101");

        let file = pretend::folder().join("test.caliburn");
        backup::write(&file, "secret").unwrap();
        let bytes = fs::read(&file).unwrap();
        let holds = |text: &str| bytes.windows(text.len()).any(|part| part == text.as_bytes());
        check("nothing can be read without the password", !holds("One") && !holds(&token("100")[..40]) && !holds("games.json") && bytes.starts_with(b"Caliburn Account Manager backup1"));

        refused("the wrong password opens nothing", "Wrong password", backup::restore(&file, "other", true));
        refused("other files are refused", "not a Caliburn backup", { fs::write(pretend::folder().join("x"), "hello").unwrap(); backup::restore(&pretend::folder().join("x"), "secret", true) });
        let mut broken = bytes.clone();
        broken[200] ^= 1;
        fs::write(pretend::folder().join("y"), broken).unwrap();
        refused("a damaged one too", "damaged", backup::restore(&pretend::folder().join("y"), "secret", true));
        check("and nothing was changed", accounts::count() == 2);

        // Another PC: nothing is there.
        game_store::take(&strings(&["100"]));
        game_store::save();
        fs::remove_file(paths::photos().join(&name)).unwrap();
        accounts::remove(&strings(&["100"]));
        accounts::rename_group("Farm", "");
        accounts::delete_tag("Trade");
        forget_favorites();
        history::clear().unwrap();
        theme::reset().unwrap();
        set("AntiAfk", "Minutes", "17");
        set("Interface", "Bounds", "5,6,7,8");
        // This login is newer than the one in the backup.
        one("101").edit(|data| { data.token = "NEWER".into(); data.last_use = Moment::now(); });

        let result = backup::restore(&file, "secret", true).unwrap();
        check_with("brings the account back", result["added"] == 1 && result["games"] == 1 && one("100").read(|data| data.alias == "Boss" && data.group == "Farm" && data.tags() == ["Trade"]), format!("{} {}", result["added"], result["games"]));
        check("a newer login stays", token("101") == "NEWER" && old_token != "NEWER");
        check_with("with groups and the colors of tags", settings::get("General", "Groups").contains("Farm") && settings::get("General", "Tags").contains("#FFB65C"), settings::get("General", "Tags"));
        check("with the games and their pictures", game_store::view()["100"][0]["name"] == "Game" && fs::read(paths::photos().join(&name)).unwrap() == photo);
        check("with favorites and history", favorites().iter().any(|entry| entry["name"] == "Mine") && history::view().items().len() == 1);
        check("with settings and colors", settings::get("AntiAfk", "Minutes") == "9" && theme::load(None).unwrap()["FormsBG"] == "#123456");
        check("but not the place of the window", settings::get("Interface", "Bounds") == "5,6,7,8");

        set("AntiAfk", "Minutes", "17");
        let again = backup::restore(&file, "secret", false).unwrap();
        check_with("a second time nothing is doubled", again["added"] == 0 && again["games"] == 0 && accounts::count() == 2 && game_store::view()["100"].items().len() == 1 && history::view().items().len() == 1, format!("{} {}", again["added"], again["games"]));
        check("settings can stay as they are", settings::get("AntiAfk", "Minutes") == "17");
        refused("a short password is refused", "4 or more", call("backup.save", &json!({ "password": "abc" })).map_err(Fail::Problem));
    }

    pub fn destinations() {
        fresh(&["One"]);
        const JOB: &str = "11111111-2222-3333-4444-555555555555";
        const PRIVATE: &str = "https://www.roblox.com/games/1818/Name?privateServerLinkCode=1234567";
        let place = |place: &str, job: &str| parse(place, job).unwrap().place;

        check("place number", place(" 1818 ", "") == 1818);
        check("game link", place("https://www.roblox.com/games/1818/Some-Name?x=1", "") == 1818);
        check("link in another language", place("https://www.roblox.com/de/games/1818/Name", "") == 1818);
        check("start link", place("https://www.roblox.com/games/start?placeId=1818&launchData=x", JOB) == 1818);
        check("job id", parse("1818", JOB).unwrap().url("9").contains(&format!("RequestGameJob&browserTrackerId=9&placeId=1818&gameId={JOB}")));
        let private = parse("1818", PRIVATE).unwrap();
        check("private server link", private.link_code == "1234567" && private.private());
        check("private server link as the place", parse(PRIVATE, "").unwrap().link_code == "1234567");
        check("VIP access code", parse("1818", "VIP:abc-def").unwrap().access_code == "abc-def");
        let share = parse("https://www.roblox.com/share?code=new&type=Server", "").unwrap();
        check("share link", share.place == 1818 && share.link_code == "LINK77");
        refused("an expired share link", "expired", parse("https://www.roblox.com/share?code=old&type=Server", ""));
        refused("nonsense as a place", "Enter a Place ID", parse("hello", ""));
        refused("nonsense as a job", "not a Job ID", parse("1818", "hello"));

        set("General", "IsTeleport", "true");
        check("teleport", to(5).url("9").ends_with("&isTeleport=true"));
        set("General", "IsTeleport", "false");

        let link = launcher::link("TICKET", Some(&to(5).url("9")), "9");
        check_with("the launch link", link.starts_with("roblox-player:1+launchmode:play+gameinfo:TICKET+launchtime:") && link.contains("+placelauncherurl:https%3A%2F%2Fassetgame.roblox.com%2Fgame%2FPlaceLauncher.ashx%3Frequest%3DRequestGame%26browserTrackerId%3D9%26placeId%3D5") && link.ends_with("+browsertrackerid:9+robloxLocale:en_us+gameLocale:en_us+channel:+LaunchExp:InApp"), &link);
        check("finds the tracker again", players::tracker_of(&format!("\"C:\\x.exe\" {link}")) == "9" && players::tracker_of("--app -t x -b 175 --launchtime=1") == "175");
    }

    pub fn launching() {
        let accounts = fresh(&["One", "Two", "Three"]);
        let target = to(1818);
        let everywhere = |_: &Account| to(1818);
        { let mut roblox = roblox(); let new = roblox.new_cookie(); roblox.people[1].cookie = new; } // Two is signed out

        let result = launcher::launch_all(&accounts, everywhere).unwrap();
        check_with("starts the good ones", result["started"] == 2 && started().len() == 2 && started()[0].contains("TICKET100"), &result);
        check("names the one that failed", result["failed"][0]["user"] == "Two" && result["failed"][0]["problem"].words().contains("signed out") && one("101").expired());

        until(|| players::all().len() == 2 && windows(&players::all()));
        let players = players::all();
        launcher::watch(&players);
        check("ties windows to accounts", players.len() == 2 && players.iter().all(|player| player.account().is_some()) && launcher::running(&one("100")) && !launcher::running(&one("101")));
        check("shows them as running", accounts::view(&one("100"))["state"] == "running");

        check("minimizes", players.iter().all(|player| player.minimize()) && until(|| players.iter().all(|player| !player.minimize())));
        players[0].show();

        let before = players::of(&one("100"))[0].id;
        launcher::launch(&one("100"), &target, true).unwrap();
        until(|| players::of(&one("100")).len() == 1);
        check_with("starting again closes the last window", players::of(&one("100")).iter().all(|player| player.id != before) && players::all().len() == 2, players::all().len());

        players::close(&players::all());
        check("closes", players::all().is_empty());
        launcher::watch(&players::all());
        check("no longer running", !launcher::running(&one("100")));

        // Private server
        lock(&STARTED).clear();
        answer_next("yes");
        launcher::launch(&one("100"), &parse("https://www.roblox.com/games/1818/x?privateServerLinkCode=LINK77", "").unwrap(), true).unwrap();
        let url = unescape(&started()[0]);
        check_with("private server with its access code", url.contains("RequestPrivateGame") && url.contains("accessCode=aaaaaaaa-1111-2222-3333-bbbbbbbbbbbb&linkCode=LINK77"), url);
        check("offers to change the privacy setting", lock(&QUESTIONS).iter().any(|question| question.contains("privacy settings of One")) && roblox().people[0].privacy == "All");

        // Following
        roblox().add(500, "Friend").presence = 1;
        lock(&QUESTIONS).clear();
        lock(&ANSWERS).clear();
        answer_next("no");
        check("asks before following someone who is not in a game", matches!(launcher::follow_user("Friend", None), Err(Fail::Cancelled)));
        { let mut roblox = roblox(); let friend = roblox.people.last_mut().unwrap(); (friend.presence, friend.place) = (2, 1818); }
        check("follows a user", launcher::follow_user("friend", None).unwrap().url("9").contains("RequestFollowUser&browserTrackerId=9&userId=500"));
        refused("an unknown user", "No user is called", launcher::follow_user("nobody", None));

        // Old way of joining
        lock(&STARTED).clear();
        set("General", "UseOldJoin", "true");
        launcher::launch(&one("100"), &target, true).unwrap();
        set("General", "UseOldJoin", "false");
        check_with("old join starts the program itself", started()[0].contains("version-test") && started()[0].contains("RobloxPlayerBeta.exe --app -t TICKET100 -j \"https://assetgame"), &started()[0]);

        // One account never waits, whatever the delay between accounts is.
        set("General", "AccountJoinDelay", "20");
        lock(&STARTED).clear();
        let watch = Instant::now();
        launcher::launch_all(&[one("100")], |_| to(1818)).unwrap();
        check_with("a single account starts without the delay", started().len() == 1 && watch.elapsed().as_secs() < 8, format!("{:.1} s", watch.elapsed().as_secs_f64()));

        // Stopping
        lock(&STARTED).clear();
        let cookie = roblox().people[1].cookie.clone();
        accounts::add(&cookie, None, None).unwrap();
        let run = std::thread::spawn(|| launcher::launch_all(&accounts::all(), |_| to(1818)).unwrap());
        until(|| started().len() == 1);
        pause(200);
        check("shows who is waiting", accounts::all().iter().filter(|account| account.read(|data| data.launching == Some("waiting"))).count() == 2);
        launcher::cancel();
        check("stops a running batch", run.join().unwrap()["stopped"] == true && started().len() == 1 && accounts::all().iter().all(|account| account.read(|data| data.launching.is_none())));

        // Next one as soon as the window is there
        set("General", "AsyncJoin", "true");
        let watch = Instant::now();
        launcher::launch_all(&accounts::all(), everywhere).unwrap();
        until_for(3.0, || players::all().len() == 3);
        check_with("does not wait longer than needed", watch.elapsed().as_secs() < 15 && players::all().len() == 3, format!("{:?}, {} windows", watch.elapsed(), players::all().len()));
        set("General", "AsyncJoin", "false");

        // Frame rate
        set("General", "UnlockFPS", "true");
        set("General", "MaxFPSValue", "165");
        client_settings::apply().unwrap();
        check("a Roblox without settings is no problem", client_settings::roblox_settings().is_none());
        let named = |name: &str| paths::roblox_data().join(name);
        let settings_with = |rate: &str| format!("<roblox version=\"4\">\r\n\t<Item class=\"UserGameSettings\">\r\n\t\t<Properties>\r\n\t\t\t<int name=\"FramerateCap\">{rate}</int>\r\n\t\t\t<float name=\"MasterVolume\">0.5</float>\r\n\t\t</Properties>\r\n\t</Item>\r\n</roblox>");
        for name in ["GlobalBasicSettings_9.xml", "GlobalBasicSettings_13.xml", "GlobalBasicSettings_14_Studio.xml"] { fs::write(named(name), settings_with("-1")).unwrap() }
        let now = |name: &str| fs::read_to_string(named(name)).unwrap();
        client_settings::apply().unwrap();
        check("writes the frame rate where Roblox keeps it", now("GlobalBasicSettings_13.xml") == settings_with("165"));
        check("leaves Studio and old versions alone", now("GlobalBasicSettings_14_Studio.xml") == settings_with("-1") && now("GlobalBasicSettings_9.xml") == settings_with("-1"));
        set("General", "MaxFPSValue", "30");
        client_settings::apply().unwrap();
        check("changes it again", now("GlobalBasicSettings_13.xml") == settings_with("30"));
        set("General", "UnlockFPS", "false");
        client_settings::apply().unwrap();
        check("turned off, the old value is back", now("GlobalBasicSettings_13.xml") == settings_with("-1") && settings::get("General", "FpsBefore").is_empty());

        // The file for people who have one of their own
        let file = paths::roblox_data().join("Versions").join("version-test").join("ClientSettings").join("ClientAppSettings.json");
        let own = pretend::folder().join("own.json");
        fs::write(&own, r#"{"Other":"kept"}"#).unwrap();
        client_settings::use_file(Some(&own)).unwrap();
        client_settings::apply().unwrap();
        check("copies a client settings file", fs::read_to_string(&file).unwrap().contains("kept"));
        client_settings::use_file(None).unwrap();

        accounts::edit_window(&strings(&["100"]), &json!({ "random": true })).unwrap();
        set("General", "ShuffleChoosesLowestServer", "true");
        lock(&STARTED).clear();
        launcher::launch(&one("100"), &target, true).unwrap();
        check_with("shuffle picks a server", unescape(&started()[0]).contains(&format!("gameId={}", server(0))), &started()[0]);
        lock(&STARTED).clear();
        launcher::launch(&one("101"), &target, true).unwrap();
        check_with("only for the picked account", !unescape(&started()[0]).contains("gameId="), &started()[0]);
        set("General", "ShufflePicked", "false");
        lock(&STARTED).clear();
        launcher::launch(&one("100"), &target, true).unwrap();
        check_with("the main switch is for everyone", !unescape(&started()[0]).contains("gameId="), &started()[0]);
    }

    /// A limit for one account, although all Roblox windows read the same file.
    pub fn frame_rates() {
        use std::sync::atomic::Ordering;
        let accounts = fresh(&["Slow", "Usual", "Fast", "Slower"]);
        let file = paths::roblox_data().join("GlobalBasicSettings_13.xml");
        let text = |rate: &str| format!("<roblox version=\"4\">\r\n\t<int name=\"FramerateCap\">{rate}</int>\r\n\t<float name=\"MasterVolume\">0.5</float>\r\n</roblox>");
        let now = || { let text = fs::read_to_string(&file).unwrap(); regex!(r#"FramerateCap">(-?\d+)<"#).captures(&text).map(|found| found[1].to_string()).unwrap_or_default() };
        let limit = |id: &str, fps: &str| accounts::edit_window(&strings(&[id]), &json!({ "fps": fps })).unwrap();
        // What each one read when it started, by account
        let read = || { let mut all: Vec<(String, String)> = players::all().iter().filter_map(|player| Some((player.account()?.id(), fs::read_to_string(pretend::folder().join(format!("rate-{}.txt", player.id))).ok()?))).collect(); all.sort(); all.into_iter().map(|(id, rate)| format!("{id}={rate}")).collect::<Vec<_>>().join(" ") };
        let all_read = |count: usize| until_for(25.0, || players::all().len() == count && read().split_whitespace().count() == count);
        fs::write(&file, text("-1")).unwrap();
        pretend::RATES.store(true, Ordering::Relaxed);
        set("General", "AsyncJoin", "false");
        set("General", "AccountJoinDelay", "0");

        // Nobody has a limit: nobody waits, nothing is touched.
        launcher::launch_all(&accounts, |_| to(1818)).unwrap();
        check_with("without a limit nobody waits for a turn", client_settings::turn().is_none() && now() == "-1", now());
        end_players();

        // Words
        for (typed, kept) in [("15 FPS", "15"), ("0", ""), ("", ""), ("240", "240")] { limit("100", typed); check(&format!("takes {typed:?} as a limit"), accounts::view(&one("100"))["fps"] == kept) }
        for typed in ["-5", "abc", "10000", "1.5"] { refused(&format!("{typed} is no limit"), "whole number", accounts::edit_window(&strings(&["100"]), &json!({ "fps": typed }))) }

        limit("100", "10");
        limit("102", "60");
        limit("103", "5");
        launcher::launch_all(&accounts, |_| to(1818)).unwrap();
        check_with("every account starts with its own limit", all_read(4) && read() == "100=10 101=-1 102=60 103=5", read());
        check_with("then the file is like before", until(|| now() == "-1"), now());

        // One of them saves its settings later on.
        client_settings::tick();
        fs::write(&file, text("10")).unwrap();
        client_settings::tick();
        check_with("the limit of one account does not stay for everyone", now() == "-1", now());
        pause(20);
        fs::write(&file, text("144")).unwrap();
        client_settings::tick();
        check_with("what a person picks in Roblox stays", now() == "144" && settings::get("General", "FpsBefore") == "144", now());
        end_players();

        // All at the same time, like Server sync and Auto Rejoin do
        super::super::tools::together(&accounts, |account| launcher::again(account, &to(1818))).into_iter().collect::<Out<Vec<_>>>().unwrap();
        check_with("also when they start at once", all_read(4) && read() == "100=10 101=144 102=60 103=5", read());
        check_with("and the picked one is back", until(|| now() == "144"), now());
        end_players();

        // With the limit from the settings
        set("General", "UnlockFPS", "true");
        set("General", "MaxFPSValue", "200");
        launcher::launch_all(&accounts[..2], |_| to(1818)).unwrap();
        check_with("the others get the limit from the settings", all_read(2) && read() == "100=10 101=200" && until(|| now() == "200"), format!("{}, then {}", read(), now()));
        end_players();
        set("General", "UnlockFPS", "false");
        launcher::launch(&accounts[1], &to(1818), true).unwrap();
        check_with("turned off, the picked one counts again", all_read(1) && read() == "101=144" && until(|| now() == "144"), format!("{}, then {}", read(), now()));
        end_players();

        // Closed right after its start
        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        until(|| !players::all().is_empty());
        end_players();
        let watch = Instant::now();
        launcher::launch(&accounts[1], &to(1818), true).unwrap();
        check_with("one that closes at once does not hold up the next", watch.elapsed().as_secs() < 6 && all_read(1) && read() == "101=144", format!("{:?}, {}", watch.elapsed(), read()));
        end_players();

        // Some people lock their settings that way.
        let lock_file = |on: bool| { let mut rights = fs::metadata(&file).unwrap().permissions(); rights.set_readonly(on); fs::set_permissions(&file, rights).unwrap() };
        lock_file(true);
        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        check_with("leaves a locked file alone and starts anyway", until(|| players::all().len() == 1) && now() == "144" && !file.with_extension("caliburn").exists(), now());
        end_players();
        lock_file(false);

        // A start that fails gives the turn back.
        { let mut roblox = roblox(); let new = roblox.new_cookie(); roblox.people[0].cookie = new; }
        check("a failed start does not block the others", launcher::launch(&accounts[0], &to(1818), true).is_err() && now() == "144" && client_settings::turn().is_some());

        for id in ["100", "102", "103"] { limit(id, "0") }
        client_settings::apply().unwrap();
        check_with("without limits everything is as it was", now() == "144" && settings::get("General", "FpsBefore").is_empty() && client_settings::turn().is_none(), now());
        pretend::RATES.store(false, Ordering::Relaxed);
    }

    fn favorites() -> Vec<Value> { places::view()["favorites"].items().to_vec() }
    fn forget_favorites() { for favorite in favorites() { places::remove_favorite(&favorite["id"].words()).unwrap() } }

    pub fn saved() {
        fresh(&["One", "Two"]);
        forget_favorites();

        let link = |code: &str| format!("https://www.roblox.com/games/1818/x?privateServerLinkCode={code}");
        let share = |code: &str| format!("https://www.roblox.com/share?code={code}&type=Server");
        let entry = |name: &str| favorites().into_iter().find(|entry| entry["name"] == name).unwrap_or_default();
        let state = |name: &str| entry(name)["state"].words();
        let add = |server: &str, name: &str| places::add_favorite(1818, Some(server), Some(name), None);

        add(&link("GOOD"), "Raid night").unwrap();
        until(|| !state("Raid night").is_empty());
        check_with("a saved server has its own name and game", entry("Raid night")["game"] == "Thing 1818", entry("Raid night"));
        check_with("a working link is active", state("Raid night") == "active", entry("Raid night"));
        check("without a name it is called like the game", add(&link("GOOD2"), " ").unwrap().name.as_deref() == Some("Thing 1818 (VIP)"));

        refused("the same link is not saved twice", "Raid night", add("https://roblox.com/games/1818/Other-Name?privateServerLinkCode=good", "Again"));
        check("the same game with another link is fine", add(&link("OFF1"), "Trading").unwrap().twin.is_none());
        let shared = parse("", &share("new")).unwrap();
        places::add_favorite(shared.place, Some(&share("new")), Some("Shared"), Some(&shared.link_code)).unwrap();
        refused("a share link and its own link are the same server", "Shared", add(&link("LINK77"), "Again"));
        add("VIP:aaaaaaaa-1111-2222-3333-bbbbbbbbbbbb", "From the list").unwrap();
        add("VIP:cccccccc-1111-2222-3333-bbbbbbbbbbbb", "Gone from the list").unwrap();
        until(|| private_servers::checking().is_empty() && !state("Gone from the list").is_empty() && !state("From the list").is_empty());

        check_with("a link that was turned off is inactive", state("Trading") == "inactive", entry("Trading"));
        check_with("a share link is active", state("Shared") == "active", entry("Shared"));
        check_with("a listed server is active", state("From the list") == "active", entry("From the list"));
        check_with("one that left the list is inactive", state("Gone from the list") == "inactive", entry("Gone from the list"));

        refused("an inactive share link can't be used", "inactive", parse("", &share("ended")));
        refused("nor an invalid one", "invalid", parse("", &share("wrong")));
        let universe = parse("", &share("universe")).unwrap();
        check_with("a share link that only tells the universe", universe.place == 1820 && universe.link_code == "LINK20", universe.place);

        // A list from the old manager can hold anything.
        let old = |name: &str, place: i64, server: String| json!({ "Name": name, "Details": { "placeId": place, "name": "Game" }, "PrivateServer": server });
        fs::write(paths::favorites(), json!([
            old("Good", 1818, link("GOOD")), old("Good again", 1818, link("GOOD") + "&x=1"), old("Ended", 1818, share("ended")), old("Wrong", 1818, share("wrong")), old("Empty", 1818, share("old")),
            old("No game", 404, "https://www.roblox.com/games/404/x?privateServerLinkCode=GOOD9".into()), old("Nonsense", 1818, "hello".into()), old("Same as ended", 1818, link("OFF2")),
        ]).to_string()).unwrap();
        places::load().unwrap();
        check_with("doubles in an old list are marked", entry("Good again")["twin"] == "Good" && entry("Good")["twin"].is_null(), entry("Good again"));

        roblox().offline = true;
        let result = private_servers::check(None, false).unwrap();
        roblox().offline = false;
        check_with("offline says nothing about a server", result["failed"] == 7 && !result["problem"].is_null() && state("Good").is_empty() && state("Nonsense") == "invalid", &result);

        forget_events();
        private_servers::check(None, false).unwrap();
        check_with("states of an old list", state("Good") == "active" && state("Ended") == "inactive" && state("Wrong") == "invalid" && state("Empty") == "invalid" && state("No game") == "invalid", Value::Array(favorites()));
        check("the window sees what is being checked", events("places").iter().any(|places| !places["checking"].items().is_empty()));
        check_with("doubles behind a share link are found by the check", entry("Same as ended")["twin"] == "Ended", entry("Same as ended"));

        check("nothing is asked again right away", private_servers::check(None, false).unwrap()["looked"] == 0);
        check("unless wanted", private_servers::check(None, true).unwrap()["looked"] == 8);

        places::load().unwrap();
        check("states survive a restart", state("Ended") == "inactive" && entry("Ended")["looked"].whole() > Some(0));
        places::remove_favorite(&entry("Good")["id"].words()).unwrap();
        check("no double once the other is removed", entry("Good again")["twin"].is_null());

        accounts::remove(&strings(&["100", "101"]));
        let result = private_servers::check(None, true).unwrap();
        check_with("without an account it says so", result["failed"] == 6 && result["problem"].words().contains("signed in"), &result);
    }

    pub fn games_and_servers() {
        let accounts = fresh(&["One"]);
        forget_favorites();
        let recent = || places::view()["recent"].items().to_vec();

        let place = places::get(1818).unwrap().unwrap();
        check("game details", place.name.as_deref() == Some("Thing 1818") && place.universe_id == 2818);
        check("an unknown game", places::get(404).unwrap().is_none());

        roblox().seen.clear();
        std::thread::scope(|threads| for _ in 0..6 { threads.spawn(|| check("everyone gets the answer", places::get(3003).unwrap().is_some_and(|place| place.name.as_deref() == Some("Thing 3003")))); });
        check_with("several at once ask about a game once", asked("assets/3003/details") == 1 && asked("places/3003/universe") == 1 && asked("gameicons") == 1, seen());

        for place in 2001..=2010 { places::remember(place).unwrap() }
        places::remember(2005).unwrap();
        check_with("keeps the last 8 games, newest first", recent().len() == 8 && recent()[0]["placeId"] == 2005 && recent()[1]["placeId"] == 2010, Value::Array(recent()));
        check("finds a recent game by name", parse("thing 2005", "").unwrap().place == 2005);
        places::forget(2005).unwrap();
        check("forgets one", recent().len() == 7);

        // Names and pictures from the last 24 hours are not asked for again after a restart.
        let old = |place: i64, days: f64| json!({ "placeId": place, "universeId": 5, "name": format!("Saved {place}"), "icon": "https://tr.rbxcdn.com/saved", "looked": now() - (days * 86_400_000.0) as i64 });
        let mut bare = old(4004, 0.9);
        bare.as_object_mut().unwrap().remove("icon");
        fs::write(paths::recent(), json!([old(4001, 0.9), old(4002, 1.1), old(4003, -3.0), bare, { "placeId": 4005, "universeId": 5, "name": "From an older version", "icon": "https://tr.rbxcdn.com/saved" }]).to_string()).unwrap();
        places::load().unwrap();
        roblox().seen.clear();
        places::remember(4001).unwrap();
        check_with("a game joined lately asks nothing", asked("") == 0 && recent()[0]["name"] == "Saved 4001" && recent()[0]["icon"] == "https://tr.rbxcdn.com/saved", seen());
        let vip = places::add_favorite(4001, Some("https://www.roblox.com/games/4001/x?privateServerLinkCode=GOOD"), None, None).unwrap();
        check("a private server of it still counts as never checked", vip.looked == 0 && vip.name.as_deref() == Some("Saved 4001 (VIP)"));
        until(|| private_servers::checking().is_empty() && favorites().iter().any(|entry| entry["id"].as_str() == vip.id.as_deref() && entry["state"] == "active"));
        for place in 4002..=4005 {
            roblox().seen.clear();
            places::remember(place).unwrap();
            check_with("one that is old, not dated or without a picture is asked for", asked(&format!("assets/{place}/details")) == 1 && recent()[0]["name"].words() == format!("Thing {place}"), seen());
            check_with("and dated", recent()[0]["looked"].whole().is_some_and(|time| (now() - time).abs() < 60_000), &recent()[0]);
        }
        fs::remove_file(paths::recent()).unwrap();
        places::load().unwrap();
        for favorite in favorites().iter().filter(|favorite| favorite["placeId"] == 4001) { places::remove_favorite(&favorite["id"].words()).unwrap() }

        let added = places::add_favorite(1818, None, None, None).unwrap();
        places::add_favorite(1818, Some("https://www.roblox.com/games/1818/x?privateServerLinkCode=1"), None, None).unwrap();
        refused("no double favorites", "already", places::add_favorite(1818, None, None, None));
        let id = added.id.unwrap();
        places::rename_favorite(&id, "Renamed").unwrap();
        places::load().unwrap();
        let names: Vec<_> = favorites().iter().map(|entry| entry["name"].words()).collect();
        check_with("favorites survive a restart", names == ["Renamed", "Thing 1818 (VIP)"], names.join(", "));
        places::remove_favorite(&id).unwrap();

        let found = places::search("found", "").unwrap();
        check_with("search", found["games"][0]["name"] == "Found" && found["games"][0]["likes"] == 90 && found["next"] == "next", &found);
        check("places of a universe", places::in_universe(5).unwrap().len() == 2);

        forget_events();
        let list = servers::list(1818, Some(&accounts[0])).unwrap();
        check_with("lists private and public servers", list["count"] == 61 && list["stopped"] == false, &list);
        let first = events("servers")[0]["add"][0].clone();
        check_with("a private server can be joined", first["type"] == "Private" && first["job"] == "VIP:aaaaaaaa-1111-2222-3333-bbbbbbbbbbbb", &first);

        set("General", "ServerRegionFormat", "<city>, <countryCode> <address>");
        servers::regions(&[server(1), server(3)], 0).unwrap();
        let region = |id: String| events("servers").iter().flat_map(|event| event["update"].items().to_vec()).rfind(|server| server["id"] == id).unwrap_or_default();
        check_with("region of a server", region(server(1))["region"] == "Frankfurt, DE 127.0.0.1", region(server(1)));
        check("a full server says so", region(server(3))["region"] == "Server full");
        check_with("measures the way to a server", region(server(1))["ping"].whole().is_some_and(|ping| ping < 50), region(server(1)));

        roblox().add(300, "Wanted");
        check("finds a player", servers::find_player(1818, "wanted").unwrap().is_some_and(|found| found["id"] == server(33)));

        roblox().limit_next = 1;
        let slow = std::thread::spawn(|| servers::list(1818, None).unwrap());
        pause(500);
        servers::cancel();
        check("can be stopped while waiting", slow.join().unwrap()["stopped"] == true);

        // While the window shows something else
        roblox().seen.clear();
        servers::hold(true);
        let hidden = std::thread::spawn(|| servers::list(1818, None).unwrap());
        pause(400);
        check_with("loads nothing while nobody sees the list", asked("") == 0 && !hidden.is_finished(), seen());
        servers::hold(false);
        let list = hidden.join().unwrap();
        check_with("and goes on when it is shown again", list["count"] == 60 && list["stopped"] == false && asked("servers/Public") == 3, &list);
        servers::hold(true);
        let closed = std::thread::spawn(|| servers::list(1818, None).unwrap());
        pause(200);
        servers::cancel();
        check("closing the page ends it at once", until_for(2.0, || closed.is_finished()) && closed.join().unwrap()["stopped"] == true);
        servers::hold(false);
    }

    const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    fn pixel() -> Vec<u8> { base64::Engine::decode(&base64::engine::general_purpose::STANDARD, PIXEL).unwrap() }

    pub fn storage() {
        fresh(&["One"]);
        game_store::load().unwrap();
        let photo = game_store::add_photo(&pixel()).unwrap();
        refused("refuses other files as pictures", "PNG, JPG", game_store::add_photo(&[77, 90, 0, 0, 0]));

        game_store::set("100", &json!([{ "id": "g", "name": "Game", "slots": [{ "id": "s", "name": "Slot 1", "note": "Requiem", "photos": [photo, "..\\AccountData.json", "missing.png"] }] }])).unwrap();
        game_store::finish();
        game_store::load().unwrap();
        let slot = game_store::view()["100"][0]["slots"][0].clone();
        check_with("keeps slots and only real pictures", slot["note"] == "Requiem" && slot["photos"].items().len() == 1, &slot);
        refused("needs a name", "Enter a game name", game_store::set("100", &json!([{ "id": "g", "name": " " }])));
        game_store::set("100", &json!([])).unwrap();
        check("an account without games leaves the list", game_store::view() == json!({}));
    }

    pub fn people() {
        let accounts = fresh(&["One", "Two"]);
        let one = &accounts[0];
        let me = || roblox().people[0].clone();
        const JOINING: &str = "whoCanJoinMeInExperiences";

        check("robux", one.robux().unwrap() == Some(100));
        let details = one.details().unwrap();
        check_with("details", details.contains("Robux: 100") && details.contains("Account Age: 100.0"), &details);

        roblox().people[0].pin = Some("1234".into());
        refused("a PIN stops changes", "Unlock the PIN", one.set_privacy(JOINING, "All"));
        refused("a wrong PIN", "Incorrect PIN", one.unlock_pin("0000"));
        one.unlock_pin("1234").unwrap();
        one.set_privacy(JOINING, "All").unwrap();
        let (value, options) = one.privacy(JOINING).unwrap();
        check_with("changes who can follow", value == "All" && options.len() == 4, value);

        refused("a wrong password", "Incorrect password", one.change_password("nope", "Next1234"));
        one.change_password("Password1", "Next1234").unwrap();
        check("changes the password and keeps the login", me().password == "Next1234" && one.read(|data| data.password == "Next1234" && data.token == me().cookie));
        one.change_email("Next1234", "a@example.com").unwrap();
        one.set_display_name(" New name ").unwrap();
        check("changes the display name", me().display.as_deref() == Some("New name"));
        one.sign_out_others().unwrap();
        check("signs out others and keeps the login", token("100") == me().cookie && one.check_session().unwrap() == Session::Good);

        one.add_friend("Two").unwrap();
        refused("explains a refused friend request", "can't add yourself", one.add_friend("One"));
        check("blocks", one.toggle_block("Two").unwrap() && me().blocked.contains(&101));
        check("unblocks", !one.toggle_block("Two").unwrap() && me().blocked.is_empty());
        roblox().people[0].blocked.extend([5, 6, 7]);
        check("unblocks everyone", one.unblock_all().unwrap() == 3 && me().blocked.is_empty());

        check("quick login code", one.enter_code("ABC123").unwrap().0 == "Pretend PC");
        refused("a wrong code", "not valid", one.enter_code("XXXXXX"));
        one.confirm_code("ABC123").unwrap();

        let outfit = avatars::outfit("11").unwrap();
        let missing = avatars::wear(one, &outfit).unwrap();
        check_with("wears an outfit and lists what is missing", missing.len() == 1 && missing[0]["id"] == "901" && missing[0]["price"] == 25, Value::Array(missing.clone()));
        check("all outfits", avatars::outfits("Two").unwrap().items().len() == 3);
        refused("text that is no avatar", "not avatar JSON", avatars::wear(one, "hello"));

        answer_next("no");
        check("buys nothing without a yes", !avatars::buy(one, "901").unwrap() && roblox().purchased.is_none() && me().robux == 100);
        answer_next("yes");
        check("buys after a yes", avatars::buy(one, "901").unwrap() && roblox().purchased.as_deref() == Some("902") && me().robux == 75);

        { let mut roblox = roblox(); let two = &mut roblox.people[1]; (two.presence, two.place, two.job) = (2, 1818, Some(server(1))); }
        presence::update(&accounts, true).unwrap();
        let presence = |index: usize| accounts[index].read(|data| data.presence.clone()).unwrap();
        check("presence", presence(1).kind == Kind::InGame && presence(1).joinable() && presence(0).kind == Kind::Offline);
        refused("a wrong setting name", "no longer offers", one.privacy("nothing"));
        check("a refused change names the account", matches!(one.act("POST", "https://avatar.roblox.com/v9/nothing", With::Json(json!({}))), Err(Fail::Problem(text)) if text.starts_with("One: ")));
    }

    /// Logs that do not say who wrote them
    static NAMELESS: AtomicBool = AtomicBool::new(false);

    pub fn write_log(player: &Player, lines: &[&str]) -> PathBuf {
        use std::io::Write;
        let made = chrono::DateTime::<chrono::Utc>::from(player.started) + chrono::Duration::seconds(1);
        let file = paths::roblox_data().join("logs").join(format!("0.700.0.7000001_{}Z_Player_{:05X}_last.log", made.format("%Y%m%dT%H%M%S"), player.id));
        let mut log = fs::File::options().create(true).append(true).open(&file).unwrap();
        // Like Roblox: with the thread that wrote it
        let thread = if NAMELESS.load(Ordering::Relaxed) { 1 } else { player.window().map_or(1, |window| unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(window, None) }) };
        for line in lines { write!(log, "{},1.0,{thread:x},6 {line}\r\n", chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ")).unwrap() }
        file
    }

    /// Runs the watcher the way the app does until something happened.
    fn watching_for(seconds: f64, done: impl Fn() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        while Instant::now() < until {
            watcher::tick(&players::all());
            if done() { return true }
            pause(60);
        }
        done()
    }

    pub fn watching() {
        let accounts = fresh(&["One", "Two"]);

        // Handle is not in a release, so the button first has to lead to it.
        let (tools, begun) = (paths::app().join("Tools"), started().len());
        let _ = fs::remove_dir_all(&tools);
        let state = |open: bool| call("watcher.handle", &json!({ "open": open })).unwrap();
        check("without Handle nothing opens by itself", state(false) == "missing" && started().len() == begun);
        let open = (state(true), started()[begun..].to_vec());
        check_with("its button opens the page and the folder for it", open.0 == "missing" && open.1.len() == 2 && open.1[0].contains("learn.microsoft.com") && open.1[1].contains("Tools") && tools.is_dir(), format!("{open:?}"));
        fs::write(tools.join("handle64.exe"), "x").unwrap();
        let (begun, now) = (started().len(), state(true));
        check_with("with it the button opens its terms, once", now == "ready" && started().len() == begun || now == "terms" && started()[begun..].iter().all(|start| start.contains("handle64.exe")) && started().len() == begun + 1, format!("{now} {:?}", &started()[begun..]));
        fs::remove_dir_all(&tools).unwrap();

        set("Watcher", "Enabled", "true");
        set("Watcher", "ScanInterval", "1");
        set("Watcher", "ReadInterval", "50");
        set("Watcher", "ExitOnBeta", "true");
        set("Watcher", "IgnoreExistingProcesses", "false");
        watcher::tick(&players::all());

        for account in &accounts { launcher::launch(account, &to(1818), true).unwrap(); pause(1500) }
        until(|| players::all().len() == 2 && windows(&players::all()));

        let first = || players::of(&accounts[0]).into_iter().next();
        let second = || players::of(&accounts[1]).into_iter().next();

        let join = format!("[FLog::Output] ! Joining game '{}' place 1818 at 10.0.0.1", server(9));
        let joined = |id: &str| [join.clone(), "[FLog::UGCGameController] UGCGameController, initialized DataModel(00AA)".into(), format!("[FLog::Network] userid:{id},")];
        let write = |player: &Player, lines: &[String]| write_log(player, &lines.iter().map(String::as_str).collect::<Vec<_>>());
        let log = write(&first().unwrap(), &joined("100"));
        write(&second().unwrap(), &joined("101"));

        check("finds the log of a window", watcher::log_of(&first().unwrap()) == Some(log));
        let inside = account_control::from_logs(&[100]);
        check("reads the server from the log", inside[&100].job == Some(server(9)) && inside[&100].place == Some(1818));

        watching_for(3.0, || false);
        check("leaves playing windows alone", players::all().len() == 2);

        write_log(&first().unwrap(), &["[FLog::SingleSurfaceApp] returnToLuaApp: ... App has been initialized, returning from game."]);
        watching_for(1.5, || false);
        check("a teleport is not a return to the menu", first().is_some());

        write_log(&first().unwrap(), &["[FLog::UGCGameController] UGCGameController::leave (blocking:1) dataModel(00AA)", "[FLog::SingleSurfaceApp] returnToLuaApp: ... App has been initialized, returning from game."]);
        check("closes a window that is back in the menu", watching_for(8.0, || first().is_none()) && second().is_some());

        set("Watcher", "ExitIfNoConnection", "true");
        set("Watcher", "NoConnectionTimeout", "1");
        write_log(&second().unwrap(), &["[FLog::Network] Sending disconnect with reason: 277"]);
        check("closes a disconnected window", watching_for(8.0, || second().is_none()));
        set("Watcher", "ExitIfNoConnection", "false");

        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        until(|| first().is_some_and(|player| player.window().is_some()));
        let player = first().unwrap();
        check_with("tells memory and title of a window", player.memory().is_some_and(|memory| (1..2000).contains(&memory)) && player.title() == "Roblox", format!("{:?} {}", player.memory(), player.title()));
        set("Watcher", "Enabled", "false");
        watcher::tick(&players::all());
    }

    // Windows that are not in use

    /// Starts a stand-in the way Roblox starts for this account, with something it should do.
    fn open_with(account: &Login, what: &str) -> Arc<Player> {
        if !what.is_empty() { unsafe { std::env::set_var(what, "1") } }
        launcher::launch(account, &to(1818), true).unwrap();
        until(|| players::of(account).iter().any(|player| player.window().is_some()));
        if !what.is_empty() { unsafe { std::env::remove_var(what) } }
        players::of(account).pop().unwrap()
    }

    fn priority(player: &Player) -> (u32, u32) {
        use windows::Win32::System::Threading::*;
        let process = players::Handle::open(player.id, PROCESS_QUERY_INFORMATION).unwrap();
        let mut power = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ..Default::default() };
        unsafe { GetProcessInformation(process.0, ProcessPowerThrottling, &mut power as *mut _ as _, size_of_val(&power) as u32).unwrap(); (GetPriorityClass(process.0), power.StateMask) }
    }

    pub fn names_and_limits() {
        let accounts = fresh(&["One", "Two", "Late"]);
        accounts[0].edit(|data| data.alias = "Farm A".into());
        let (player, other) = (open_with(&accounts[0], "PRETEND_WORK"), open_with(&accounts[1], "PRETEND_SOUND"));
        let both = [player.clone(), other.clone()];

        power::tick(&both);
        check_with("writes the names on the windows", player.shown_title() == "Roblox - Farm A (One)" && other.shown_title() == "Roblox - Two", format!("{} / {}", player.shown_title(), other.shown_title()));
        check("the watcher still sees the title of Roblox", player.title() == "Roblox");
        set("General", "HideUsernames", "true");
        power::tick(&both);
        check("hidden usernames stay hidden", player.shown_title() == "Roblox - Farm A" && other.shown_title() == "Roblox");
        set("General", "HideUsernames", "false");
        set("General", "WindowNames", "false");
        power::tick(&both);
        check("takes the names off again", player.shown_title() == "Roblox" && other.shown_title() == "Roblox");
        set("General", "WindowNames", "true");

        // Efficiency mode
        const NORMAL: (u32, u32) = (0x20, 0);
        check_with("normal in the beginning", priority(&player) == NORMAL, format!("{:?}", priority(&player)));
        set("Performance", "SavePower", "true");
        power::tick(&both);
        check_with("efficiency mode for windows not in use", priority(&player) == (0x4000, 1), format!("{:?}, in front: {}", priority(&player), players::in_front() == player.id));
        set("Performance", "SavePower", "false");
        power::tick(&both);
        check("and back to normal", priority(&player) == NORMAL);

        // One that is still loading keeps its full speed
        set("Performance", "SavePower", "true");
        unsafe { std::env::set_var("PRETEND_LATE", "2500") }
        launcher::launch(&accounts[2], &to(1818), true).unwrap();
        unsafe { std::env::remove_var("PRETEND_LATE") }
        until(|| players::of(&accounts[2]).iter().any(|player| player.window().is_some()));
        let late = players::of(&accounts[2]).pop().unwrap();
        power::tick(&[late.clone()]);
        check_with("no efficiency mode while it is loading", !late.has_window() && priority(&late) == NORMAL, format!("{:?}, window: {}", priority(&late), late.has_window()));
        until(|| { power::tick(&players::all()); late.has_window() });
        power::tick(&players::all());
        check_with("but as soon as it has its window", priority(&late) == (0x4000, 1), format!("{:?}, in front: {}", priority(&late), players::in_front() == late.id));
        late.close();
        set("Performance", "SavePower", "false");
        power::tick(&both);

        // The limit counts the whole PC, like the Task Manager.
        let cores = std::thread::available_parallelism().unwrap().get() as f64;
        let share = || { let (before, start) = (player.processor_time().unwrap(), Instant::now()); pause(1500); (player.processor_time().unwrap() - before) as f64 / 1e7 / start.elapsed().as_secs_f64() / cores * 100.0 };
        let full = share();
        let limit = (full / 4.0 * 10.0).round().max(5.0) / 10.0;
        accounts::edit_window(&[accounts[0].id()], &json!({ "limit": format!("{limit}%") })).unwrap();
        power::tick(&both);
        pause(400);
        let held = share();
        check_with("keeps an account under its limit", held < limit * 1.35 && held < full * 0.6, format!("{full:.2} % before, {held:.2} % with a limit of {limit} %"));
        accounts::edit_window(&[accounts[0].id()], &json!({ "limit": "" })).unwrap();
        power::tick(&both);
        pause(400);
        let again = share();
        check_with("without the limit it runs freely again", again > full * 0.7, format!("{again:.2} of {full:.2} %"));
        refused("a limit has to make sense", "1 to 100", accounts::edit_window(&[accounts[0].id()], &json!({ "limit": "200" })));

        // Sound
        if !until_for(3.0, || power::is_muted(other.id).is_some()) { println!("       no sound device, muting was not checked") } else {
            set("Performance", "MuteBackground", "true");
            power::tick(&both);
            check("mutes windows not in use", power::is_muted(other.id) == Some(true) && settings::on("Performance", "Muted"));
            set("Performance", "MuteBackground", "false");
            power::tick(&both);
            check("turns the sound on again", power::is_muted(other.id) == Some(false) && !settings::on("Performance", "Muted"));
            set("Performance", "MuteBackground", "true");
            power::tick(&both);
        }

        set("Performance", "SavePower", "true");
        power::tick(&both);
        power::end(&both);
        check("everything is normal after the app closes", player.shown_title() == "Roblox" && priority(&player) == NORMAL && power::is_muted(other.id) != Some(true) && !settings::on("Performance", "Muted"));
    }

    // Coming back after a disconnect

    const DROPPED: &str = "[FLog::Network] Client has been disconnected with reason: Lost connection to the game server, please reconnect";

    fn ticking(seconds: f64, done: impl Fn() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        while Instant::now() < until { live::tick(&players::all()); if done() { return true } pause(100) }
        done()
    }

    /// The window of an account that is in a game on this server.
    fn playing(account: &Login, job: usize) -> Arc<Player> {
        let player = until_window(account);
        joins(&player, account, job);
        check_with("gets into the game", ticking(15.0, || live::phase_of(player.id) == Some(live::Phase::Playing)), format!("{:?}", live::phase_of(player.id)));
        player
    }

    fn until_window(account: &Login) -> Arc<Player> { until_for(12.0, || { live::tick(&players::all()); players::of(account).iter().any(|player| player.window().is_some()) }); players::of(account).pop().expect("a window") }

    pub fn joins(player: &Player, account: &Login, job: usize) {
        write_log(player, &[&format!("[FLog::Output] ! Joining game '{}' place 1818 at 10.0.0.1", server(job)), "[FLog::Network] Connection accepted from 10.0.0.1|5000", &format!("[FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:1818, join_time:1.5, universeid:2818, sid:x, userid:{},", account.id())]);
    }

    /// Waits for another window of this account and returns the link it was started with.
    fn comes_again(account: &Login, old: u32) -> Option<String> {
        let count = started().len();
        ticking(14.0, || players::of(account).iter().any(|player| player.id != old && player.window().is_some()) && started().len() > count).then(|| unescape(started().last().unwrap()))
    }

    pub fn minimizing() {
        let accounts = fresh(&["One", "Two"]);
        let picked = || accounts::all().iter().map(|account| !account.field(account_control::MINIMIZES).is_empty()).collect::<Vec<_>>();
        check("no account is minimized by itself", picked() == [false, false]);
        accounts::save_now();

        // It was one switch for everyone before.
        set("AccountControl", "MinimizeJoined", "true");
        accounts::load();
        check("who had it on keeps it for every account", picked() == [true, true] && !settings::on("AccountControl", "MinimizeJoined"));
        let random = || accounts::all().iter().map(|account| !account.field(launcher::RANDOM).is_empty()).collect::<Vec<_>>();
        check("without turning on anything else", random() == [false, false]);
        set("General", "ShuffleJobId", "true");
        accounts::load();
        check("the same with random servers", random() == [true, true] && !settings::on("General", "ShuffleJobId"));
        accounts::load();
        check("which is saved", picked() == [true, true]);
        let choose = |id: &str, on: bool| accounts::edit_window(&strings(&[id]), &json!({ "minimize": on })).unwrap();
        for id in ["100", "101"] { choose(id, false) }
        accounts::save_now();
        accounts::load();
        check("and only happens once", picked() == [false, false]);

        let accounts = accounts::all();
        choose("100", true);
        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        pause(1500);
        launcher::launch(&accounts[1], &to(1818), true).unwrap();
        let both = [playing(&accounts[0], 1), playing(&accounts[1], 1)];
        let tick = || { account_control::tick(&players::all()); power::tick(&players::all()) };
        let small = || both.iter().map(|player| player.is_minimized()).collect::<Vec<_>>();
        check_with("only the picked one is minimized", until(|| { tick(); small() == [true, false] }), format!("{:?}", small()));
        tick();
        check("and saves power", priority(&both[0]) == (0x4000, 1) && priority(&both[1]) == (0x20, 0));
        both[0].show();
        until(|| !both[0].is_minimized());
        for _ in 0..3 { tick(); pause(100) }
        check("it can be opened again", small() == [false, false]);

        // A small box, although Roblox wants to be larger. The frame adds 16 and 39.
        for (name, value) in [("WindowSize", "Custom"), ("WindowWidth", "464"), ("WindowHeight", "261")] { set("AccountControl", name, value) }
        let size = |player: &Player| unsafe { let mut area = windows::Win32::Foundation::RECT::default(); windows::Win32::UI::WindowsAndMessaging::GetWindowRect(player.window().unwrap(), &mut area).unwrap(); (area.right - area.left, area.bottom - area.top) };
        let watch = || { stage::tick(&players::all()); pause(100) };
        check_with("as a small box", until_for(4.0, || { watch(); size(&both[0]) == (480, 300) }), format!("{:?}", size(&both[0])));
        check_with("the other one is as large as before", size(&both[1]) == (816, 638), format!("{:?}", size(&both[1])));
        unsafe { windows::Win32::UI::WindowsAndMessaging::MoveWindow(both[0].window().unwrap(), 40, 40, 1000, 700, true).unwrap(); }
        for _ in 0..12 { tick(); watch() }
        check_with("made larger by hand it stays that way", size(&both[0]) == (1000, 700), format!("{:?}", size(&both[0])));
        both[0].minimize();
        until(|| both[0].is_minimized());
        for _ in 0..3 { watch() }
        both[0].show();
        until(|| !both[0].is_minimized());
        for _ in 0..12 { watch() }
        check_with("also after it was minimized by hand", size(&both[0]) == (1000, 700), format!("{:?}", size(&both[0])));

        both[0].minimize();
        until(|| both[0].is_minimized());
        set("AccountControl", "MinimizePicked", "false");
        tick();
        check("the main switch is for everyone", !account_control::minimizes(&both[0]) && priority(&both[0]) == (0x20, 0));
        power::end(&both);

        // A fresh PC: turned on before there is any account
        fresh(&[]);
        for name in ["MinimizePicked", "MinimizeNew"] { set("AccountControl", name, "true") }
        let window = from_website(556);
        window.answer(true);
        check("it counts for a Roblox without an account", account_control::minimizes(&window));
        window.close();
        let mut join = |id: i64, name: &str| { let cookie = roblox().add(id, name).cookie.clone(); accounts::add(&cookie, None, None).unwrap(); };
        join(100, "One");
        join(101, "Two");
        check("accounts that are added later get it", picked() == [true, true]);
        set("AccountControl", "MinimizeNew", "false");
        join(102, "Three");
        check("not when it was picked for single ones", picked() == [true, true, false]);
    }

    pub fn coming_back() {
        let accounts = fresh(&["One", "Two"]);
        for (name, value) in [("Enabled", "true"), ("Wait", "2"), ("Tries", "3")] { set("Rejoin", name, value) }
        check("no account comes back by itself", accounts::all().iter().all(|account| account.field(live::COMES_BACK).is_empty()));
        accounts::edit_window(&accounts::all().iter().map(|account| account.id()).collect::<Vec<_>>(), &json!({ "rejoin": true })).unwrap();
        live::tick(&players::all());

        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        let first = playing(&accounts[0], 1);
        let row = &live::view()["windows"][0];
        check_with("the page knows game, server and account", row["place"] == "1818" && row["job"] == server(1) && row["id"] == "100" && row["state"] == "playing", row);
        check_with("and gets the name of the game", until(|| !live::view()["windows"][0]["game"].words().is_empty()), live::view());
        check("other accounts can be sent there", live::server_of(first.id).unwrap().job == server(1));

        // Far more than one block, with a line that is longer than a block in between
        let (filler, long) = ("[FLog::Something] ünd so on ".repeat(8), "x".repeat(600_000));
        write_log(&first, &vec![filler.as_str(); 4000]);
        write_log(&first, &[&long]);
        write_log(&first, &vec![filler.as_str(); 4000]);
        write_log(&first, &[DROPPED]);
        let link = comes_again(&accounts[0], first.id);
        check_with("joins the same server again", link.as_ref().is_some_and(|link| link.contains(&format!("gameId={}", server(1)))) && first.gone(), format!("{link:?}"));

        // The next server is full by then.
        let second = playing(&accounts[0], 3);
        check("says that it is back", until(|| events("control").iter().any(|event| event["rejoin"].words().contains("is back"))));
        write_log(&second, &["[FLog::Network] Sending disconnect with reason: 288"]);
        let link = comes_again(&accounts[0], second.id);
        check_with("takes another server when it is full", link.as_ref().is_some_and(|link| link.contains("placeId=1818") && !link.contains("gameId=")), format!("{link:?}"));

        // A private server needs its code again.
        let target = Destination::parse("https://www.roblox.com/games/1818/x?privateServerLinkCode=1234", "", None).unwrap();
        answer_next("no");
        launcher::launch(&accounts[1], &target, true).unwrap();
        let own = playing(&accounts[1], 2);
        write_log(&own, &["[FLog::Network] Client has been disconnected with reason: You were kicked. Come back later"]);
        let link = comes_again(&accounts[1], own.id);
        check_with("goes back to its private server", link.as_ref().is_some_and(|link| link.contains("linkCode=1234")), format!("{link:?}"));

        // Two logs of the same moment
        let third = playing(&accounts[0], 4);
        write_log(&third, &["[FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:1818, join_time:1.5, universeid:2818, sid:x, userid:999,"]);
        ticking(1.0, || false);
        check("a log of another account is put aside", live::phase_of(third.id) == Some(live::Phase::Starting));
    }

    pub fn stopping_to_come_back() {
        let accounts = fresh(&["One", "Two", "Three"]);
        for (name, value) in [("Enabled", "true"), ("Wait", "2"), ("Tries", "1")] { set("Rejoin", name, value) }
        check("no account comes back by itself", accounts::all().iter().all(|account| account.field(live::COMES_BACK).is_empty()));
        accounts::edit_window(&accounts::all().iter().map(|account| account.id()).collect::<Vec<_>>(), &json!({ "rejoin": true })).unwrap();
        live::tick(&players::all());
        for account in &accounts { launcher::launch(account, &to(1818), true).unwrap(); pause(300) }
        let mut open: Vec<_> = accounts.iter().enumerate().map(|(index, account)| playing(account, index + 1)).collect();
        let quiet = |seconds: f64| { let count = started().len(); !ticking(seconds, || started().len() > count) };

        write_log(&open[0], &["[FLog::Network] Client has been disconnected with reason: Teleport"]);
        write_log(&open[1], &["[FLog::Network] Client has been disconnected with reason: Same account launched experience from different device"]);
        write_log(&open[2], &["[FLog::Network] Sending disconnect with reason: 285", "[FLog::SingleSurfaceApp] returnToLuaApp: ... App has been initialized, returning from game."]);
        check("not after a teleport, on another device, or after leaving", quiet(3.5) && !live::coming_back(100) && !live::coming_back(101) && !live::coming_back(102));

        // Closed by hand while it waits
        write_log(&open[0], &[DROPPED]);
        check("waits before it joins", ticking(3.0, || live::coming_back(100)));
        open[0].close();
        check("closing the window stops it", quiet(3.0) && !live::coming_back(100));

        // An account that is left out
        accounts::edit_window(&strings(&["101"]), &json!({ "rejoin": false })).unwrap();
        joins(&open[1], &accounts[1], 5);
        ticking(1.0, || false);
        write_log(&open[1], &[DROPPED]);
        check("an account can be left out", quiet(3.0) && !live::coming_back(101));

        // Only one try is allowed.
        joins(&open[2], &accounts[2], 6);
        ticking(1.0, || false);
        write_log(&open[2], &[DROPPED]);
        let link = comes_again(&accounts[2], open[2].id);
        open[2] = playing(&accounts[2], 6);
        write_log(&open[2], &[DROPPED]);
        check("stops after the last try", link.is_some() && quiet(3.0) && !live::coming_back(102) && events("toast").iter().any(|toast| toast["title"] == "Rejoin stopped"));

        // Anti-AFK without keys: the kick for being idle is expected.
        set("Rejoin", "Enabled", "false");
        set("AntiAfk", "Enabled", "true");
        set("AntiAfk", "Way", "rejoin");
        joins(&open[2], &accounts[2], 7);
        ticking(1.0, || false);
        write_log(&open[2], &["[FLog::Network] Client has been disconnected with reason: You were disconnected for being idle 20 minutes"]);
        check("comes back after being idle, also without rejoin", comes_again(&accounts[2], open[2].id).is_some());
    }

    pub fn messages() {
        let accounts = fresh(&["my_farm", "Two"]);
        let posts = || roblox().posts.clone();
        let hook = format!("https://discord.com/api/webhooks/123456789012345678/{}", "t".repeat(60));

        discord::tell(discord::Kind::Joined, &accounts[0], "Joined a game".into());
        pause(1600);
        check("nothing without a link", posts().is_empty());
        check("refuses other links", call("discord.set", &json!({ "link": "https://example.com/api/webhooks/1/2" })).is_err());
        call("discord.set", &json!({ "link": format!(" {hook} ") })).unwrap();
        check("the test arrives", call("discord.test", &json!({})).is_ok() && posts().len() == 1 && posts()[0].contains("It works"));

        roblox().busy_discord = 1;
        discord::tell(discord::Kind::Joined, &accounts[0], "Joined my_game".into());
        discord::tell(discord::Kind::Lost, &accounts[1], "The server shut down".into());
        discord::tell(discord::Kind::Closed, &accounts[1], "Roblox was closed".into()); // turned off
        until(|| posts().len() == 2);
        pause(300);
        let sent: Value = serde_json::from_str(&posts()[1]).unwrap();
        check_with("waits when Discord asks for it and sends everything at once", posts().len() == 2 && sent["embeds"].items().len() == 2 && sent["embeds"][0]["author"]["name"] == "my_farm" && sent["embeds"][0]["description"] == r"Joined my\_game", &sent);
        check("nobody gets pinged", sent["allowed_mentions"]["parse"].items().is_empty());

        set("General", "HideUsernames", "true");
        discord::tell(discord::Kind::Joined, &accounts[0], "Joined".into());
        until(|| posts().len() == 3);
        check("hidden usernames stay hidden", !posts()[2].contains("my_farm"));
        set("General", "HideUsernames", "false");

        // The report
        launcher::launch(&accounts[1], &to(1818), true).unwrap();
        let player = playing(&accounts[1], 1);
        call("discord.report", &json!({})).unwrap();
        let report = posts().last().unwrap().clone();
        check_with("without Screenshots it only sends the list", report.contains("Two: ") && !report.contains("files[") && !report.contains("jpg") && !report.contains("picture"), report);
        set("Discord", "Pictures", "true");
        call("discord.report", &json!({})).unwrap();
        let report = posts().last().unwrap().clone();
        check_with("sends a picture of each window", report.contains("name=\"files[0]\"") && report.contains("attachment://window0.jpg") && report.contains("Two: ") && report.len() > 1500, report.chars().take(700).collect::<String>());
        // A minimized window is opened for its picture, and nothing else of the app touches it meanwhile.
        use windows::Win32::UI::WindowsAndMessaging::*;
        let window = player.window().unwrap();
        let place = || unsafe { let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() }; GetWindowPlacement(window, &mut place).unwrap(); (place.rcNormalPosition, place.flags & WPF_RESTORETOMAXIMIZED) };
        set("AccountControl", "AutoMinimize", "true");
        set("AccountControl", "AutoGrid", "true");
        unsafe { let _ = ShowWindow(window, SW_MAXIMIZE); }
        stage::tick(&players::all());
        stage::shrink(&player, &players::all());
        unsafe { let _ = ShowWindow(window, SW_SHOWMAXIMIZED); }
        player.minimize();
        until(|| player.is_minimized());
        let before = place();
        let sent = posts().len();
        let sending = std::thread::spawn(|| call("discord.report", &json!({})));
        let (mut opened, start) = (0, Instant::now());
        while !sending.is_finished() { let all = players::all(); account_control::tick(&all); power::tick(&all); stage::tick(&all); opened += !player.is_minimized() as usize; pause(40) }
        let time = start.elapsed().as_secs_f64();
        sending.join().unwrap().unwrap();
        let report = posts().last().unwrap().clone();
        check_with("a minimized window gets its picture too", posts().len() == sent + 1 && opened > 5 && report.contains("name=\"files[0]\"") && !report.contains("no picture"), format!("{opened} {}", report.chars().take(500).collect::<String>()));
        check_with("it is only open for a moment", time < 3.5, time);
        check_with("and is minimized again as it was", player.is_minimized() && place() == before && !stage::peeking(), format!("{before:?} {:?}", place()));
        for name in ["AutoMinimize", "AutoGrid"] { set("AccountControl", name, "false") }

        call("discord.set", &json!({ "link": hook.replace("123456789012345678", "404456789012345678") })).unwrap();
        refused("says when the link is gone", "does not know", discord::test());
        let log = fs::read_to_string(paths::log()).unwrap_or_default();
        check("the link never gets into the log", !log.contains("ttttt"));
    }

    /// Makes a file look as if it was made at another time.
    fn set_created(file: &std::path::Path, time: std::time::SystemTime) {
        use std::os::windows::fs::FileTimesExt;
        fs::File::options().write(true).open(file).unwrap().set_times(fs::FileTimes::new().set_created(time)).unwrap()
    }

    pub fn undoing() {
        let accounts = fresh(&["One", "Two", "Three", "Four"]);
        let order = || accounts::ids();
        accounts[2].edit(|data| data.alias = "kept".into());
        while accounts::undos() > 0 { let _ = accounts::undo_remove(); }
        accounts::remove(&order().iter().map(i64::to_string).filter(|id| !["100", "101", "102", "103"].contains(&id.as_str())).collect::<Vec<_>>());
        let first = order();

        // Their games and pictures, one of them old enough to be cleaned up
        game_store::load().unwrap();
        let photo = game_store::add_photo(&pixel()).unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(3 * 24 * 3600);
        let file = pictures::photo(&photo).unwrap();
        set_created(&file, old);
        let games = json!([{ "id": "g", "name": "Game", "slots": [{ "id": "s", "name": "Slot", "photos": [photo] }] }]);
        call("store.set", &json!({ "account": "102", "games": games })).unwrap();

        accounts::remove(&strings(&["101", "102"]));
        accounts::remove(&strings(&["100"]));
        check("removes them", order() == [103]);
        game_store::save();
        check_with("their games leave the file, the pictures stay for now", game_store::view().get("102").is_none() && file.exists(), game_store::view());
        let back = call("accounts.undoRemove", &json!({})).unwrap();
        check_with("brings the last one back first", back["ids"][0] == "100" && order() == [100, 103], &back);
        call("accounts.undoRemove", &json!({})).unwrap();
        check_with("everyone is back in the old order", order() == first && one("102").read(|data| data.alias.clone()) == "kept", format!("{:?}", order()));
        check_with("with the games and pictures", game_store::view()["102"][0]["slots"][0]["photos"][0] == json!(photo) && file.exists(), game_store::view());
        accounts::save_now();
        check("and in the file", saved_text().contains("\"Three\""));
        until(|| accounts::undos() <= 1);
        while accounts::undos() > 0 { let _ = accounts::undo_remove(); }
        refused("until nothing is left", "nothing to undo", accounts::undo_remove());

        // Who may add the accounts to private servers
        let choices = call("me.private", &json!({ "ids": ["100", "101"] })).unwrap();
        check_with("reads the choices", choices["options"].items().len() > 1 && choices["value"] == "NoOne", &choices);
        roblox().people[1].pin = Some("1234".into());
        let value = choices["options"][0].words();
        let result = call("me.setPrivate", &json!({ "ids": ["100", "101", "102"], "value": value })).unwrap();
        check_with("changes several at once and names the ones that did not work", result["changed"] == 2 && result["failed"][0]["user"] == "Two" && roblox().people[0].privacy == value && roblox().people[1].privacy == "NoOne", &result);
    }

    /// The part that moves windows around runs on a desktop nobody sees.
    pub fn own_desktop() {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
        use windows::Win32::System::StationsAndDesktops::*;
        use windows::Win32::System::Threading::*;
        if std::env::var("CALIBURN_DESKTOP").is_ok() { return moving_windows() }

        let output = pretend::folder().join("output.txt");
        let file = fs::File::create(&output).unwrap();
        unsafe {
            let name = format!("CaliburnChecks{}", std::process::id());
            let desktop = CreateDesktopW(&windows::core::HSTRING::from(&name), None, None, DESKTOP_CONTROL_FLAGS(0), 0x1000_0000, None).unwrap();
            let mut place = local::wide(&name);
            let handle = HANDLE(file.as_raw_handle());
            SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT).unwrap();
            let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: windows::core::PWSTR(place.as_mut_ptr()), dwFlags: STARTF_USESTDHANDLES, hStdOutput: handle, hStdError: handle, ..Default::default() };
            std::env::set_var("CALIBURN_DESKTOP", "1");
            let mut line = local::wide(&format!("\"{}\" core::tests::own_desktop --exact --nocapture", std::env::current_exe().unwrap().display()));
            let mut child = PROCESS_INFORMATION::default();
            CreateProcessW(None, Some(windows::core::PWSTR(line.as_mut_ptr())), None, None, true, CREATE_NO_WINDOW, None, None, &start, &mut child).unwrap();
            WaitForSingleObject(child.hProcess, 60_000);
            let mut code = 1;
            let _ = GetExitCodeProcess(child.hProcess, &mut code);
            if code == 259 { let _ = TerminateProcess(child.hProcess, 1); }
            println!("{}", fs::read_to_string(&output).unwrap().lines().filter(|line| line.starts_with("  ") || line.contains("panicked")).collect::<Vec<_>>().join("\n"));
            check_with("the part on the other desktop went well", code == 0, code);
            let _ = CloseDesktop(desktop);
        }
    }

    /// Every window of a program, for messages: its class, whether it can be seen, and its size.
    fn every_window(id: u32) -> Vec<String> {
        use windows::Win32::Foundation::{HWND, LPARAM, RECT};
        use windows::Win32::UI::WindowsAndMessaging::*;
        extern "system" fn look(window: HWND, found: LPARAM) -> windows::core::BOOL {
            unsafe {
                let found = &mut *(found.0 as *mut (u32, Vec<String>));
                let (mut owner, mut name, mut area) = (0, [0u16; 64], RECT::default());
                GetWindowThreadProcessId(window, Some(&mut owner));
                if owner != found.0 { return true.into() }
                let length = GetClassNameW(window, &mut name).max(0) as usize;
                let _ = GetWindowRect(window, &mut area);
                found.1.push(format!("{} seen={} {}x{}", String::from_utf16_lossy(&name[..length]), IsWindowVisible(window).as_bool(), area.right - area.left, area.bottom - area.top));
                true.into()
            }
        }
        let mut found = (id, vec![]);
        unsafe { let _ = EnumWindows(Some(look), LPARAM(&mut found as *mut _ as isize)); }
        found.1
    }

    fn moving_windows() {
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::Graphics::Gdi::*;
        use windows::Win32::UI::WindowsAndMessaging::*;

        fresh(&[]);
        let area = |player: &Player| unsafe { let mut area = RECT::default(); GetWindowRect(player.window().unwrap(), &mut area).unwrap(); (area.left, area.top, area.right - area.left, area.bottom - area.top) };
        let screen = unsafe { let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }; assert!(GetMonitorInfoW(MonitorFromWindow(HWND::default(), MONITOR_DEFAULTTOPRIMARY), &mut screen).as_bool()); screen.rcWork };
        for _ in 0..5 { pretend::start(&pretend::player(), "roblox-player:1 -b 77", false).unwrap(); pause(150) }
        until(|| players::all().len() == 5 && windows(&players::all()));
        let all = players::all();
        for player in &all { player.answer(true) }

        // The grid that follows the windows
        set("AccountControl", "AutoGrid", "true");
        stage::tick(&all);
        for player in &all[..4] { player.minimize(); }
        until(|| all[..4].iter().all(|player| player.is_minimized()));
        pretend::start(&pretend::player(), "roblox-player:1 -b 78", false).unwrap();
        until_for(7.5, || { for player in players::all() { player.answer(true) } stage::tick(&players::all()); pause(200); false });
        let sixth = players::all().into_iter().find(|player| player.tracker == "78").unwrap();
        check("the grid leaves minimized windows alone", all[..4].iter().all(|player| player.is_minimized()));
        // Small boxes next to each other, from the corner on. Windows draws an invisible edge around each.
        let near = |value: i32, wanted: i32| (value - wanted).abs() <= 24;
        let in_boxes = |places: &[(i32, i32, i32, i32)]| {
            let stage::Places { size: (wide, high), columns, .. } = stage::places(places.len(), (screen.right - screen.left, screen.bottom - screen.top), 96, None);
            places.iter().enumerate().all(|(index, place)| near(place.0, screen.left + wide * (index % columns) as i32) && near(place.1, screen.top + high * (index / columns) as i32) && near(place.2, wide) && near(place.3, high))
        };
        check_with("and makes small boxes of the others", in_boxes(&[area(&all[4]), area(&sixth)]), format!("{:?} {:?}", area(&all[4]), area(&sixth)));
        for player in &all[..4] { let window = player.window().unwrap(); unsafe { let _ = ShowWindow(window, SW_SHOWNOACTIVATE); } }
        check("a window that is back gets its place again", until_for(7.5, || { stage::tick(&players::all()); pause(200); in_boxes(&players::all().iter().map(|player| area(player)).collect::<Vec<_>>()) }));
        set("AccountControl", "AutoGrid", "false");
        sixth.close();

        // The background place
        let before = area(&all[0]);
        check("sends a window to the background", stage::send_away(&all[0]) && stage::is_away(&all[0]) && all[0].window().is_some());
        check("it is on no screen", unsafe { MonitorFromWindow(all[0].window().unwrap(), MONITOR_DEFAULTTONULL) }.is_invalid());
        check("rules leave it there", !all[0].minimize() && stage::is_away(&all[0]));
        check_with("and it comes back to its old place", stage::bring_back(&all[0]) && area(&all[0]) == before, format!("{before:?} {:?}", area(&all[0])));
        all[1].minimize();
        until(|| all[1].is_minimized());
        check("a minimized one can go there too", stage::send_away(&all[1]) && !all[1].is_minimized());

        // The grid
        check_with("arranges the others", stage::grid(&all, HWND::default()).is_ok_and(|count| count == 4), all.len());
        pause(300);
        let places: Vec<_> = [0, 2, 3, 4].iter().map(|index| area(&all[*index])).collect();
        check_with("as small boxes without gaps", in_boxes(&places), format!("{places:?} on {screen:?}"));
        check("the one in the background stays there", stage::is_away(&all[1]));
        stage::end(&all);
        check("closing the app brings everything back", !stage::is_away(&all[1]));

        // An account that always starts there
        let accounts = fresh(&["One"]);
        accounts::edit_window(&strings(&["100"]), &json!({ "startAway": true })).unwrap();
        stage::tick(&players::all());
        pretend::start(&pretend::player(), &format!("roblox-player:1+browsertrackerid:{}", accounts[0].tracker()), false).unwrap();
        check("starts in the background when it should", until(|| { let all = players::all(); stage::tick(&all); all.first().is_some_and(|player| stage::is_away(player)) }));
    }

    /// Whether another program could take the lock that Multi Roblox needs.
    fn lock_is_free() -> bool { std::thread::spawn(|| take(0)).join().unwrap() }

    /// Takes the lock on this thread for a moment.
    fn take(milliseconds: u64) -> bool {
        use windows::Win32::Foundation::{CloseHandle, WAIT_ABANDONED, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
        unsafe {
            let mutex = CreateMutexW(None, false, &windows::core::HSTRING::from(format!("{}_singletonMutex", pretend::player()))).unwrap();
            let free = matches!(WaitForSingleObject(mutex, 0), WAIT_OBJECT_0 | WAIT_ABANDONED);
            pause(milliseconds);
            if free { ReleaseMutex(mutex).unwrap() }
            CloseHandle(mutex).unwrap();
            free
        }
    }

    fn use_time(left_after: f64) { players::use_names(players::Names { player: pretend::player(), helper: format!("{}Helper", pretend::player()), left_after }) }

    pub fn several_windows() {
        const TRAY: &str = "--launch-to-tray";
        const GAME: &str = "\"roblox-player:1\" --hidden";
        let accounts = fresh(&["One", "Two"]);
        let player = pretend::player();
        let toast = |text: &str| events("toast").iter().any(|toast| toast.to_string().contains(text));
        let shown = |account: &Login| until(|| players::of(account).iter().any(|player| player.window().is_some()));
        let any_window = || until(|| players::every().iter().any(|player| player.window().is_some()));

        use_time(2.0);
        set("General", "CloseTrayRoblox", "true");
        set("General", "EnableMultiRbx", "true");

        // Roblox was faster: it starts with Windows and sits in the tray.
        let mut tray = start(&player, TRAY, true).unwrap();
        until(|| !lock_is_free());
        check("the tray blocks it at first", !multi_roblox::update());
        check("the one in the tray does not count as playing", players::all().is_empty() && players::every().len() == 1);
        check("closes the one in the tray and takes the lock", until(multi_roblox::active) && tray.try_wait().unwrap().is_some() && !lock_is_free());

        // Another tool closes the lock of this app.
        unsafe { let _ = windows::Win32::Foundation::CloseHandle(windows::Win32::Foundation::HANDLE(multi_roblox::HELD.load(Ordering::Relaxed) as _)); }
        check("a lost lock", lock_is_free());
        check("is taken again by itself", until_for(4.0, || !lock_is_free() && multi_roblox::active()));
        multi_roblox::stop();

        // Left alone when the setting is off.
        set("General", "CloseTrayRoblox", "false");
        let mut tray = start(&player, TRAY, true).unwrap();
        until(|| !lock_is_free());
        multi_roblox::update();
        pause(3500);
        check("leaves the tray alone when that is off", !multi_roblox::active() && multi_roblox::blocker() == "roblox" && tray.try_wait().unwrap().is_none());
        set("General", "CloseTrayRoblox", "true");
        check("closes it once that is on", until(multi_roblox::active) && tray.try_wait().unwrap().is_some());
        multi_roblox::stop();

        // A game was open first. That is never closed without asking.
        let mut game = start(&player, GAME, true).unwrap();
        any_window();
        check("a game that is open blocks it", !multi_roblox::update() && multi_roblox::blocker() == "roblox");
        forget_events();
        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        check("says so when an account starts", toast("turns on when Roblox is closed"));
        pause(3000);
        check("the game stays open", game.try_wait().unwrap().is_none() && !multi_roblox::active());
        lock(&ANSWERS).clear();
        answer_next("no");
        engine::check_multi(true).unwrap();
        check("asks before it closes a game", game.try_wait().unwrap().is_none() && lock(&QUESTIONS).last().unwrap().contains("Close it now"));
        game.kill().unwrap();
        game.wait().unwrap();
        check("turns on by itself once the game is closed", until_for(5.0, multi_roblox::active) && until_for(1.0, || toast("Multi Roblox is on")));
        multi_roblox::stop();
        players::close_all();

        let mut game = start(&player, GAME, true).unwrap();
        any_window();
        answer_next("yes");
        engine::check_multi(true).unwrap();
        check("closes it on a yes and takes over", game.try_wait().unwrap().is_some() && multi_roblox::active());
        multi_roblox::stop();

        // The original manager has the lock.
        let mut manager = start(&format!("{player}Manager"), TRAY, true).unwrap();
        until(|| !lock_is_free());
        check("works while the old manager is open", multi_roblox::update() && !multi_roblox::active() && multi_roblox::blocker() == "manager");
        manager.kill().unwrap();
        manager.wait().unwrap();
        check("takes over when that is closed", until_for(5.0, multi_roblox::active));

        // Everything that can stay behind.
        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        shown(&accounts[0]);
        *lock(&pretend::LEAVE) = Some(1500);
        launcher::launch(&accounts[1], &to(1818), true).unwrap();
        *lock(&pretend::LEAVE) = None;
        shown(&accounts[1]);
        let left = players::of(&accounts[1]).remove(0);
        check("closes one that stayed behind after its window closed", until(|| { multi_roblox::close_tray(); left.gone() }));
        check("but not one that plays", players::of(&accounts[0]).len() == 1);

        set("General", "CloseTrayRoblox", "false");
        *lock(&pretend::LEAVE) = Some(1500);
        launcher::launch(&accounts[1], &to(1818), true).unwrap();
        *lock(&pretend::LEAVE) = None;
        shown(&accounts[1]);
        until(|| players::of(&accounts[1]).iter().all(|player| player.window().is_none()));
        let left = players::of(&accounts[1]).remove(0);
        left.close();
        check("Close ends one without a window", left.gone() && players::of(&accounts[1]).is_empty());

        // Closing while the rest of the app keeps looking at the same windows.
        players::close_all();
        let stop = AtomicBool::new(false);
        let problem = std::thread::scope(|threads| {
            for _ in 0..3 { threads.spawn(|| while !stop.load(Ordering::Relaxed) { for player in players::every() { player.window(); player.idle(); } pause(3) }); }

            let rounds = || -> Out {
                for round in 0..6 {
                    launcher::launch(&accounts[0], &to(1818), true)?;
                    if !shown(&accounts[0]) { return problem("no window") }
                    if round % 2 == 1 { players::close(&players::of(&accounts[0])) }
                }
                Ok(())
            };
            let result = ui::guarded(rounds);
            stop.store(true, Ordering::Relaxed);
            result.err()
        });
        check_with("closing and starting again never trips over the watcher", problem.is_none(), format!("{problem:?}"));

        players::close_all();
        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        shown(&accounts[0]);

        let mut tray = start(&player, TRAY, false).unwrap();
        let mut helper = start(&format!("{player}Helper"), TRAY, false).unwrap();
        let elsewhere = pretend::folder().join("studio");
        fs::create_dir_all(&elsewhere).unwrap();
        let mut studio = pretend::start_in(&elsewhere, &format!("{player}Helper"), TRAY, false).unwrap();
        until(|| players::every().len() == 2);
        pause(500);
        let closed = players::close_all();
        check_with("Close all ends windows, the tray and helpers", closed == json!({ "windows": 1, "left": 2, "still": 0 }) && tray.try_wait().unwrap().is_some() && helper.try_wait().unwrap().is_some(), &closed);
        check("but nothing of Studio", studio.try_wait().unwrap().is_none());
        studio.kill().unwrap();
        studio.wait().unwrap();
        check("nothing left to close", players::close_all()["left"] == 0);

        // Defaults
        multi_roblox::stop();
        let wanted = || settings::on("General", "EnableMultiRbx");
        fs::write(paths::settings(), "[General]\r\nEnableMultiRbx=false\r\nMaxRecentGames=5\r\n").unwrap();
        settings::load().unwrap();
        check("on by default, also with the settings of the old manager", wanted() && settings::get("General", "MaxRecentGames") == "5");
        set("General", "EnableMultiRbx", "false");
        settings::load().unwrap();
        check("stays off once turned off here", !wanted());

        // Relaunch and Server sync had one list together.
        let lists = || (settings::get("AccountControl", "SyncTargets"), settings::get("AccountControl", "RelaunchTargets"));
        fs::write(paths::settings(), "[AccountControl]\r\nSyncTargets=100,101\r\n").unwrap();
        settings::load().unwrap();
        check_with("both lists begin with the accounts from before", lists() == ("100,101".into(), "100,101".into()), format!("{:?}", lists()));
        set("AccountControl", "SyncTargets", "102");
        settings::load().unwrap();
        check_with("and go their own way", lists() == ("102".into(), "100,101".into()), format!("{:?}", lists()));
        fs::write(paths::settings(), "[General]\r\nMaxRecentGames=5\r\n").unwrap();
        settings::load().unwrap();
        set("AccountControl", "SyncTargets", "100");
        settings::load().unwrap();
        check_with("an empty one stays empty", lists() == ("100".into(), String::new()), format!("{:?}", lists()));

        // The file several windows would share.
        let cookies = paths::roblox_data().join("LocalStorage").join("RobloxCookies.dat");
        fs::create_dir_all(cookies.parent().unwrap()).unwrap();
        fs::write(&cookies, "x").unwrap();
        multi_roblox::release_cookies();
        multi_roblox::update();
        check("holds the shared cookie file", multi_roblox::holds_cookies() && fs::read(&cookies).is_err());
        multi_roblox::stop();
        multi_roblox::release_cookies();
        check("and gives it back", fs::read(&cookies).is_ok());
    }

    pub fn one_copy() {
        fresh(&["One"]);
        let (send, ready) = std::sync::mpsc::channel();
        let (close, closing) = std::sync::mpsc::channel::<()>();
        let first = std::thread::spawn(move || { let mine = program::only(false); send.send(mine.is_some()).unwrap(); let _ = closing.recv(); });
        let second = || std::thread::spawn(|| program::only(false).is_some()).join().unwrap();

        check("the first copy opens", ready.recv().unwrap());
        check("a second one does not", !second());
        std::thread::spawn(move || { pause(1000); drop(close) });
        check("one started while the first is closing does", second());
        first.join().unwrap();

        // A file that can't be opened right now must never be replaced by an empty list.
        let cookie = roblox().add(5, "Kept").cookie.clone();
        accounts::add(&cookie, None, None).unwrap();
        accounts::save_now();
        let saved = fs::read(paths::accounts()).unwrap();

        {
            use std::os::windows::fs::OpenOptionsExt;
            let _held = fs::File::options().read(true).share_mode(0).open(paths::accounts()).unwrap();
            accounts::load();
            check("a file in use counts as unreadable", accounts::status() == State::Broken && accounts::load_problem().is_some());
            refused("starting over waits for it", "in use", accounts::start_over());
            refused("no password over it", "Open the accounts", accounts::protect("1234", ""));
        }

        accounts::save_now();
        check("the file stays as it was", fs::read(paths::accounts()).unwrap() == saved);
        accounts::load();
        check("and opens later", accounts::status() == State::Ready && accounts::find("5").is_some());
    }

    pub fn control() {
        let accounts = fresh(&["Source", "Two", "Three"]);
        set("AccountControl", "SyncSource", "100");
        set("AccountControl", "SyncTargets", "100,101,102");

        refused("needs Multi Roblox", "Multi Roblox", account_control::join_source());
        set("General", "EnableMultiRbx", "true");
        check("takes the lock", multi_roblox::update() && multi_roblox::active());

        refused("the source has to play", "not in a server", account_control::join_source());
        { let mut roblox = roblox(); let source = &mut roblox.people[0]; (source.presence, source.place, source.job) = (2, 1818, Some(server(1))); }

        let sent_to = |number: usize| started().len() == 2 && started().iter().all(|link| unescape(link).contains(&format!("gameId={}", server(number))));
        check("lists who plays", account_control::sources("").unwrap().items().len() == 1);
        let result = account_control::join_source().unwrap();
        check_with("sends the others", result["started"] == 2 && sent_to(1), &result);

        set("AccountControl", "PersistenceFollow", "true");
        account_control::tick(&[]);
        until(|| events("control").iter().any(|event| event["status"] == "Following Source"));
        roblox().people[0].job = Some(server(2));
        lock(&STARTED).clear();
        check_with("follows to the next server", until_for(16.0, || { account_control::tick(&[]); sent_to(2) }), started().join("\n"));
        set("AccountControl", "PersistenceFollow", "false");

        multi_roblox::stop();
        check("lets go of the lock", lock_is_free());
        let other = std::thread::spawn(|| take(1500));
        until(|| !lock_is_free());
        check("notices when Roblox holds the lock", !multi_roblox::update());
        other.join().unwrap();

        until(|| windows(&players::all()));
        for account in &accounts[players::all().len().min(3)..] { launcher::launch(account, &to(1818), false).unwrap(); pause(300) }
        until(|| players::all().len() >= 3);
        let (open, newest) = (players::all().len(), players::all().last().unwrap().id);
        set("AccountControl", "AutoCloseExcess", "true");
        set("AccountControl", "MaximumInstances", &(open - 1).to_string());
        pause(2100);
        account_control::tick(&players::all());
        pause(500);
        check_with("closes the newest window over the limit", players::all().len() == open - 1 && players::all().iter().all(|player| player.id != newest), players::all().len());
        set("AccountControl", "AutoCloseExcess", "false");
        players::close(&players::all());
    }

    // Each of these lets go of the pretend website again, so several fit in one line.
    fn asked(part: &str) -> usize { roblox().asked(part) }
    fn seen() -> String { format!("{:?}", roblox().seen) }

    /// Runs the parts that watch Roblox the way the app does.
    fn watch_for(seconds: f64, done: impl Fn() -> bool) -> bool { until_for(seconds, || { let all = players::all(); launcher::watch(&all); live::tick(&all); account_control::tick(&all); pause(200); done() }) }
    fn relaunch_after(wait: &str, targets: &str) { for (name, value) in [("RelaunchTargets", targets), ("RelaunchPlaceId", "1818"), ("RelaunchWait", wait), ("RelaunchDelay", "10"), ("AutoRelaunch", "true")] { set("AccountControl", name, value) } }
    fn relaunch_says(text: &str) -> bool { events("control").iter().any(|event| event["relaunch"].words().contains(text)) }

    /// The window of an account that was started longer ago.
    fn older(account: &Login) -> Arc<Player> {
        pretend::start(&pretend::player(), &format!("roblox-player:1+browsertrackerid:{}", account.tracker()), false).unwrap();
        playing(account, 1)
    }

    pub fn staying_closed() {
        let accounts = fresh(&["One", "Two", "Three"]);
        for person in &mut roblox().people { person.presence = 1 }
        relaunch_after("5", "100,101,102");
        let open: Vec<_> = accounts.iter().map(older).collect();
        watch_for(1.0, || false);
        let begun = started().len();

        call("players", &json!({ "do": "close", "ids": ["100"] })).unwrap();
        call("instances.do", &json!({ "do": "close", "windows": [open[1].id] })).unwrap();
        check("accounts closed with a button stay closed", open[0].gone() && open[1].gone() && !watch_for(9.0, || started().len() > begun));
        check("which it says", relaunch_says(" stays closed"));
        open[2].kill("crashed");
        check_with("one that was not closed by anyone comes back", watch_for(9.0, || started().len() > begun) && started().last().unwrap().contains("TICKET102"), started().join("\n"));
        until(|| !launcher::busy());

        let closed = |user: i64| lock(&account_control::CLOSED).as_ref().is_some_and(|closed| closed.contains_key(&user));
        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        check("started again, it is looked after again", !closed(100) && closed(101));
        set("AccountControl", "AutoRelaunch", "false");
        account_control::tick(&players::all());
        check("turned off, everyone is forgotten", !closed(101));
    }

    /// The play time in the game storage. Hours are added by hand, so nobody waits for them.
    pub fn play_time() {
        let accounts = fresh(&["One", "Two"]);
        for person in &mut roblox().people { person.presence = 1 }
        let file = paths::games().join("PlayTime.json");
        game_store::load().unwrap();
        fs::remove_file(&file).ok();
        history::clear().unwrap();
        for account in ["100", "101"] { call("store.set", &json!({ "account": account, "games": [] })).unwrap() ; }
        playtime::checks::forget();
        let (hour, long) = (3600, 24 * 3_600_000);
        let times = |account: &str, game: &str| call("store.times", &json!({ "account": account })).unwrap()[game].items().iter().map(|time| time.whole().unwrap()).collect::<Vec<_>>();
        let near = |found: &[i64], wanted: [i64; 4]| found.len() == 4 && found.iter().zip(wanted).all(|(found, wanted)| (wanted..wanted + 90).contains(found));
        let asked = || roblox().seen.iter().filter(|asked| asked.contains("/universe") && asked.contains("8800")).count();
        let ended = |id: &str, days: i64, place: i64, game: &str, seconds: i64| json!({ "at": now() - days * long, "id": id, "name": "x", "kind": "left", "place": place, "game": game, "seconds": seconds });

        // From the history
        history::merge(&[ended("100", 2, 1818, "Thing 1818", 2 * hour), ended("100", 10, 5000, "[UPD] Blade Ball", hour), ended("100", 40, 1818, "Thing 1818", hour), ended("101", 1, 1818, "Thing 1818", 600), ended("100", 3, 77, "Something else", 600)]);
        let games = json!([{ "id": "g1", "name": "Mine", "place": "1818", "slots": [] }, { "id": "g2", "name": "Blade Ball", "slots": [] }, { "id": "g3", "name": "Sea", "place": "880001", "slots": [] }]);
        call("store.set", &json!({ "account": "100", "games": games })).unwrap();
        check_with("a new game starts with what the history knows", times("100", "g1") == [0, 2 * hour, 2 * hour, 3 * hour] && times("100", "g2") == [0, 0, hour, hour] && times("100", "g3") == [0; 4], format!("{:?} {:?} {:?}", times("100", "g1"), times("100", "g2"), times("100", "g3")));
        check("only for the accounts that saved it", call("store.times", &json!({ "account": "101" })).unwrap() == json!({}));

        // In the game
        for account in &accounts { pretend::start(&pretend::player(), &format!("roblox-player:1+browsertrackerid:{}", account.tracker()), false).unwrap(); }
        let open: Vec<_> = accounts.iter().enumerate().map(|(index, account)| playing(account, index + 1)).collect();
        ticking(1.5, || false);
        check_with("counts while it is in the game", (1..30).contains(&times("100", "g1")[0]), format!("{:?}", times("100", "g1")));
        let before = until_for(3.0, || file.exists()).then(|| fs::read_to_string(&file).unwrap()).unwrap_or_default();
        playtime::checks::pass(open[0].id, hour as u64);
        ticking(4.0, || false);
        check_with("the window sees it right away", near(&times("100", "g1"), [hour, 3 * hour, 3 * hour, 4 * hour]), format!("{:?}", times("100", "g1")));
        check("nothing is written while it plays", !before.is_empty() && fs::read_to_string(&file).unwrap() == before);
        check("the other account counts nothing without a saved game", call("store.times", &json!({ "account": "101" })).unwrap() == json!({}) && asked() == 0);

        // To another place of a game
        let joins = |place: i64| write_log(&open[0], &[&format!("[FLog::Output] ! Joining game '{}' place {place} at 10.0.0.1", server(7)), "[FLog::Network] Connection accepted from 10.0.0.1|5000"]);
        joins(880_002);
        check("leaving the game writes it down", ticking(6.0, || fs::read_to_string(&file).unwrap() != before));
        ticking(2.5, || false);
        playtime::checks::pass(open[0].id, hour as u64);
        ticking(0.5, || false);
        check_with("another place of a saved game belongs to it", near(&times("100", "g3"), [hour; 4]) && near(&times("100", "g1"), [hour, 3 * hour, 3 * hour, 4 * hour]), format!("{:?} {:?}", times("100", "g3"), times("100", "g1")));
        check_with("and Roblox is asked once for each place", asked() == 2, asked());

        // Lost the connection: nothing more is counted.
        write_log(&open[0], &[DROPPED]);
        ticking(1.0, || false);
        let there = times("100", "g3");
        playtime::checks::pass(open[0].id, hour as u64);
        ticking(2.0, || false);
        check("stops when the connection is lost", times("100", "g3") == there);

        // Started again
        playtime::finish();
        playtime::checks::forget();
        check_with("it is still there after a restart", times("100", "g3") == there && playtime::checks::known() == 3, format!("{:?} {}", times("100", "g3"), playtime::checks::known()));
        joins(880_001);
        ticking(1.0, || false);
        playtime::checks::pass(open[0].id, hour as u64);
        ticking(0.5, || false);
        playtime::finish();
        playtime::checks::forget();
        check_with("closing the app saves a game that is still running", near(&times("100", "g3"), [2 * hour; 4]), format!("{:?}", times("100", "g3")));
        ticking(1.0, || false);
        playtime::checks::pass(open[0].id, hour as u64);
        crate::ui::run::shut_down();
        check("so does turning off the PC, and the app can go on", near(&times("100", "g3"), [3 * hour; 4]) && ticking(1.0, || !live::view()["windows"].items().is_empty()));
        playtime::checks::forget();
        check_with("it is there after that", near(&times("100", "g3"), [3 * hour; 4]), format!("{:?}", times("100", "g3")));
        end_players();
        ticking(1.0, || false);

        // Older days
        playtime::checks::sleep(6);
        let week = times("100", "g3");
        playtime::checks::sleep(23);
        let month = times("100", "g3");
        playtime::checks::sleep(1);
        let old = times("100", "g3");
        check_with("the days pass", week[0] == 0 && week[1] == week[3] && month[1] == 0 && month[2] == month[3] && old[2] == 0 && old[3] == week[3], format!("{week:?} {month:?} {old:?}"));

        // Backup, removing, starting again at 0
        let (backup, all) = (paths::data().join("Play.caliburn"), call("store.times", &json!({ "account": "100" })).unwrap());
        backup::write(&backup, "Password1").unwrap();
        accounts::remove(&strings(&["100"]));
        check("a removed account takes its times along", call("store.times", &json!({ "account": "100" })).unwrap() == json!({}));
        accounts::undo_remove().unwrap();
        check("and brings them back", call("store.times", &json!({ "account": "100" })).unwrap() == all);
        call("store.resetTime", &json!({ "account": "100", "game": "g3" })).unwrap();
        check("one game can start again at 0", times("100", "g3") == [0; 4] && times("100", "g1") == all["g1"].items().iter().map(|time| time.whole().unwrap()).collect::<Vec<_>>());
        call("store.set", &json!({ "account": "100", "games": [] })).unwrap();
        check("a removed game loses its time", call("store.times", &json!({ "account": "100" })).unwrap() == json!({}));
        backup::restore(&backup, "Password1", false).unwrap();
        check_with("a backup brings everything back", call("store.times", &json!({ "account": "100" })).unwrap() == all, call("store.times", &json!({ "account": "100" })).unwrap());
        fs::remove_file(&backup).unwrap();
        fs::write(&file, "{ broken").unwrap();
        playtime::checks::forget();
        check_with("a broken file does not stop it", times("100", "g3")[3] < 60 && near(&times("100", "g1"), [0, 2 * hour, 2 * hour, 3 * hour]) && paths::with(&file, ".bak").exists(), format!("{:?} {:?}", times("100", "g3"), times("100", "g1")));

        // What it costs
        let many: Vec<(u32, i64)> = (0..100).map(|id| (900_000 + id, 1818)).collect();
        let took = |rounds: u32, work: &dyn Fn()| { let begun = Instant::now(); for _ in 0..rounds { work() } begun.elapsed().as_secs_f64() * 1e6 / rounds as f64 };
        playtime::follow(&many, |_| Some("100".into()));
        let look = took(2000, &|| playtime::follow(&many, |_| None));
        let none = took(2000, &|| playtime::follow(&[], |_| None));
        let shown = took(50, &|| { call("store.times", &json!({ "account": "100" })).unwrap(); });
        check(&format!("a look every second takes {look:.1} µs with 100 windows, {none:.2} µs without any, showing it {shown:.0} µs"), look < 5000.0);
        playtime::checks::forget();
        history::clear().unwrap();
    }

    /// The close timer. The time is moved, so nobody waits for an hour.
    pub fn closing_time() {
        let accounts = fresh(&["One", "Two", "Three", "Four"]);
        for person in &mut roblox().people { person.presence = 1 }
        relaunch_after("5", "100,101,102,103");
        for (name, value) in [("Enabled", "true"), ("Wait", "3"), ("Tries", "5")] { set("Rejoin", name, value) }
        accounts::edit_window(&accounts::all().iter().map(|account| account.id()).collect::<Vec<_>>(), &json!({ "rejoin": true })).unwrap();
        for account in &accounts { pretend::start(&pretend::player(), &format!("roblox-player:1+browsertrackerid:{}", account.tracker()), false).unwrap(); }
        let open: Vec<_> = accounts.iter().enumerate().map(|(index, account)| playing(account, index + 1)).collect();
        let timing = |seconds: f64, done: &dyn Fn() -> bool| watch_for(seconds, || { closing::tick(); done() });
        let last = || events("timer").pop().unwrap_or_default();
        let hour = 3_600_000;

        check("needs a time that is still to come", call("timer.set", &json!({ "at": now() - 1000 })).is_err() && call("timer.set", &json!({ "at": now() + 25 * hour })).is_err() && closing::checks::left().is_none());
        call("timer.set", &json!({ "at": now() + hour, "ids": ["100", "101"], "off": false })).unwrap();
        check("the window is told", last()["ids"] == json!(["100", "101"]) && last()["soon"] == false && last()["off"] == false);
        check("nothing happens before its time", !timing(1.0, &|| open.iter().any(|player| player.gone()) || last()["soon"] == true));
        call("timer.stop", &json!({})).unwrap();
        check("it can be stopped", last().is_null() && closing::checks::left().is_none());

        // A minute before the end
        call("timer.set", &json!({ "at": now() + hour, "ids": ["100", "101"], "off": false })).unwrap();
        closing::checks::pass(hour - 59_500);
        check("says so a minute before", timing(1.0, &|| last()["soon"] == true) && closing::checks::left().is_some_and(|left| left.0 > 50_000 && left.2));
        check("which is not the end yet", !timing(1.0, &|| open.iter().any(|player| player.gone())));

        // One of the picked ones is on its way back at that moment.
        write_log(&open[1], &[DROPPED]);
        check("one of them lost its connection", timing(3.0, &|| live::coming_back(101)));
        closing::checks::pass(58_500);
        check("closes the picked ones", timing(12.0, &|| open[0].gone() && open[1].gone()));
        check_with("and says how many", timing(3.0, &|| events("toast").iter().any(|event| event["title"] == "Close timer")), format!("{:?}", events("toast")));
        check("the others stay open", !open[2].gone() && !open[3].gone() && last().is_null() && closing::checks::left().is_none());
        let begun = started().len();
        check_with("they are not joined or relaunched again", !timing(9.0, &|| started().len() > begun) && !live::coming_back(101), started().join("\n"));
        check("the PC stays on", closing::checks::turned_off() == 0);

        // Asleep over the end
        call("timer.set", &json!({ "at": now() + hour, "ids": [], "off": true })).unwrap();
        check("slept through it, there is still a minute, and the PC stays on", !closing::checks::look_at(now() + 3 * hour) && closing::checks::left().is_some_and(|left| left.0 > 3 * hour && !left.1 && left.2));
        call("timer.set", &json!({ "at": now() + hour, "ids": [], "off": true })).unwrap();
        check("awake again just before the end, there is a whole minute", !closing::checks::look_at(now() + hour - 20_000) && closing::checks::left().is_some_and(|left| left.0 > hour + 30_000 && left.1 && left.2));

        // Everyone, while one is just starting
        forget_events();
        call("timer.set", &json!({ "at": now() + 1200, "ids": [], "off": true })).unwrap();
        check("a short one says so right away", timing(0.7, &|| last()["soon"] == true));
        let late = accounts[0].clone();
        std::thread::spawn(move || launcher::launch(&late, &to(1818), true));
        check("closes everyone, also one that is just starting", timing(15.0, &|| closing::checks::turned_off() == 1) && players::every().is_empty());
        let begun = started().len();
        check("then turns the PC off, once", !timing(7.0, &|| started().len() > begun || closing::checks::turned_off() > 1));
        check("nobody is left", players::every().is_empty() && begun == 1);

        launcher::launch(&accounts[1], &to(1818), true).unwrap();
        check("one that is started by hand stays open", until_window(&accounts[1]).window().is_some() && !timing(2.0, &|| players::of(&accounts[1]).is_empty()));
        for name in ["AutoRelaunch"] { set("AccountControl", name, "false") }
    }

    pub fn full_screen_games() {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let accounts = fresh(&["One", "Two"]);
        let waits = |pause: &str, leave: &str| { set("AntiAfk", "NotFullScreen", pause); set("AntiAfk", "LeaveFullScreen", leave); afk::trial::waits() };
        check("both are off at first", !settings::on("AntiAfk", "NotFullScreen") && !settings::on("AntiAfk", "LeaveFullScreen"));
        check("only an exclusive game is waited for", waits("false", "false") == [false, true, true, true]);
        check("with the pause everything in full screen is", waits("true", "false") == [true; 4]);
        check("an exclusive game can be left, but only right before the kick", waits("false", "true") == [false, true, false, false]);
        check("the pause counts more", waits("true", "true") == [true; 4]);

        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        let game = until_window(&accounts[0]).window().unwrap();
        let (minimized, large) = (|| unsafe { IsIconic(game) }.as_bool(), || unsafe { IsZoomed(game) }.as_bool());
        let show = |how: SHOW_WINDOW_CMD| { let _ = unsafe { ShowWindowAsync(game, how) }; };
        show(SW_MAXIMIZE);
        check("fills the screen", until(large));
        *lock(&players::SAID_WINDOW) = Some(game.0 as isize);
        show(SW_MINIMIZE);
        check("minimizes itself", until(minimized));
        let (start, handle) = (Instant::now(), game.0 as isize);
        let back = std::thread::spawn(move || afk::trial::bring_back(windows::Win32::Foundation::HWND(handle as _)));
        check("is shown again", until(|| !minimized()));
        show(SW_MINIMIZE);
        check("minimizes itself once more, a moment later", until(minimized));
        check_with("and comes back to stay", back.join().unwrap() && !minimized() && large(), format!("{:?}", start.elapsed()));

        // When a game is left. On this desktop no window can get the focus, so nobody gets a key here.
        use windows::Win32::Foundation::{HANDLE, LPARAM, WPARAM};
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
        use windows::core::link;
        link!("user32.dll" "system" fn GetGuiResources(process: HANDLE, kind: u32) -> u32);
        let one = until_window(&accounts[0]);
        let two = { launcher::launch(&accounts[1], &to(1818), true).unwrap(); until_window(&accounts[1]) };
        let all = vec![one.clone(), two.clone()];
        set("AntiAfk", "Enabled", "true");
        waits("false", "true");
        *lock(&afk::trial::SCREEN) = Some(afk::Screen::Exclusive);
        let ages = |first: f64, second: f64| { afk::trial::age_is(one.id, first); afk::trial::age_is(two.id, second) };
        // Looks a few times and tells how many rounds that made.
        let looks = |times: usize| { let before = afk::trial::rounds(); for _ in 0..times { afk::tick(&all); until(|| !afk::pressing()); } afk::trial::rounds() - before };
        ages(18.3, 2.0);
        check("a game is not left before it has to be", looks(5) == 0 && afk::view()["waits"] == "Waits for the full screen game");
        ages(19.3, 2.0);
        check("then once, also when nobody got a key", looks(5) == 1);
        check("and for everyone", afk::trial::age_of(one.id) < 1.0 && afk::trial::age_of(two.id) < 1.0);
        ages(25.0, 2.0);
        check("not for one that should have been kicked already", looks(5) == 0);
        ages(19.3, 2.0);
        unsafe { PostMessageW(Some(one.window().unwrap()), pretend::FREEZE, WPARAM(2500), LPARAM(0)).unwrap() };
        pause(200);
        check("and not while the one it is for hangs", looks(3) == 0);
        until(|| stage::answers(one.window().unwrap()));
        set("AntiAfk", "LeaveFullScreen", "false");
        ages(19.3, 19.3);
        check("never while the switch is off", looks(5) == 0);

        // What it costs
        let held = || unsafe { let mut count = 0; GetProcessHandleCount(GetCurrentProcess(), &mut count).unwrap(); (count, GetGuiResources(GetCurrentProcess(), 0), GetGuiResources(GetCurrentProcess(), 1)) };
        let time = |leave: &str, minutes: f64| { set("AntiAfk", "LeaveFullScreen", leave); ages(minutes, minutes); let start = Instant::now(); for _ in 0..1000 { afk::tick(&all) } start.elapsed().as_micros() as f64 / 1000.0 };
        let memory = || { use windows::Win32::System::ProcessStatus::*; let mut memory = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() }; unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut memory as *mut _ as _, memory.cb) }.unwrap(); memory.PrivateUsage / 1024 };
        time("true", 18.0);
        let (before, at_first) = (held(), memory());
        for _ in 0..100_000 { afk::tick(&all) }
        let grown = memory().saturating_sub(at_first);
        check_with("and the memory stays the same", grown < 512, format!("{grown} KB more"));
        let times = [time("false", 2.0), time("true", 2.0), time("false", 18.0), time("true", 18.0)];
        for _ in 0..6 { set("AntiAfk", "LeaveFullScreen", "true"); ages(19.3, 19.3); afk::tick(&all); until(|| !afk::pressing()); }
        let after = held();
        check_with("nothing stays open", after.0 <= before.0 + 3 && after.1 <= before.1 && after.2 <= before.2, format!("{before:?} {after:?}"));
        println!("       one look: {times:.1?} µs (off, on, off in a game, on in a game), open: {before:?} then {after:?}, memory after 100,000 looks: +{grown} KB");
        set("AntiAfk", "Enabled", "false");
        *lock(&afk::trial::SCREEN) = None;

        players::close(&players::all());
        until(|| !unsafe { IsWindow(Some(game)) }.as_bool());
        let start = Instant::now();
        check("one that was closed is not waited for", !afk::trial::bring_back(game) && start.elapsed().as_millis() < 500);
        *lock(&players::SAID_WINDOW) = None;
    }

    /// A hidden desktop has no window in front and nobody uses it, so it is said here: the window in front, how long ago the last input was, and whether it was in that window.
    fn person(front: u32, quiet: u32, over: bool) {
        static INPUT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
        let new = quiet < 1000;
        *lock(&players::SAID) = Some(front);
        *lock(&in_use::SAID) = Some((quiet, INPUT.fetch_add(new as u32, Ordering::Relaxed) + new as u32, over));
    }
    const AWAY: u32 = 60_000;

    pub fn keeping_minimized() {
        let accounts = fresh(&["One"]);
        pretend::start(&pretend::player(), &format!("roblox-player:1+browsertrackerid:{}", accounts[0].tracker()), false).unwrap();
        let one = until_window(&accounts[0]);
        let all = [one.clone()];
        let look = |front: u32, quiet: u32| { person(front, quiet, false); in_use::look(&all, front); account_control::keep_minimized(&all) };
        let shrinks = |seconds: f64, front: u32, quiet: u32| until_for(seconds, || { look(front, quiet); pause(100); one.is_minimized() });
        let back = || { look(0, AWAY); one.show(); until(|| !one.is_minimized()) };

        check("a new window is minimized, also in front", shrinks(2.0, one.id, AWAY));
        back();
        check("and again when it comes back by itself while it starts", shrinks(2.0, one.id, AWAY));
        back();
        look(one.id, 300);
        check("opened by someone it stays open, also while it starts", !shrinks(4.0, one.id, AWAY));
        check("and a moment longer when it was left", !shrinks(1.2, 0, AWAY));
        check("then it is minimized again", shrinks(3.0, 0, AWAY));

        joins(&one, &accounts[0], 1);
        check("gets into the game", ticking(6.0, || live::phase_of(one.id) == Some(live::Phase::Playing)));
        back();
        check("opened from the taskbar it stays open while it is used", !shrinks(3.0, one.id, AWAY));
        write_log(&one, &[&format!("[FLog::Output] ! Joining game '{}' place 1818 at 10.0.0.2", server(2))]);
        check("the game goes to another server", ticking(6.0, || live::phase_of(one.id) == Some(live::Phase::Joining)));
        check("and the window stays open", !shrinks(3.0, one.id, AWAY));
        check("it is minimized again afterwards", shrinks(5.0, 0, AWAY));
        joins(&one, &accounts[0], 2);
        ticking(6.0, || live::phase_of(one.id) == Some(live::Phase::Playing));

        call("players", &json!({ "do": "show", "ids": ["100"] })).unwrap();
        until(|| !one.is_minimized());
        check("opened with the button it has time to get in front", !shrinks(1.2, 0, AWAY));
        check("stays open while it is used", !shrinks(3.0, one.id, AWAY));
        one.minimize();
        until(|| one.is_minimized());
        shrinks(0.0, one.id, AWAY);
        pause(1600);
        look(0, AWAY);
        check("minimized by hand it does not count as used any more", !in_use::using(one.id));

        // The switch itself
        set("AccountControl", "AutoMinimize", "true");
        back();
        check("the switch does this", until_for(5.0, || { account_control::tick(&players::all()); one.is_minimized() }));
        *lock(&players::SAID) = None;
        *lock(&in_use::SAID) = None;
    }

    /// The folder with themes: what is read from it, what takes the place of missing files, and what is refused.
    pub fn themes() {
        use packs::{ART, FIRST, checks as inner, picture};
        fresh(&["One"]);
        let at = |theme: &str, file: &str| paths::themes().join(theme).join(file);
        let names = || packs::list().join(", ");
        let write = |theme: &str, file: &str, bytes: &[u8]| { fs::create_dir_all(at(theme, "")).unwrap(); fs::write(at(theme, file), bytes).unwrap() };
        let draw = |w: u32, h: u32, color: [u8; 4], kind: image::ImageFormat| {
            let mut bytes = std::io::Cursor::new(vec![]);
            let picture = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(w, h, image::Rgba(color)));
            if kind == image::ImageFormat::Png { picture.write_to(&mut bytes, kind).unwrap() } else { image::DynamicImage::ImageRgb8(picture.into_rgb8()).write_to(&mut bytes, kind).unwrap() }
            bytes.into_inner()
        };
        const RED: [u8; 4] = [200, 16, 46, 255];
        let png = |w, h, color| draw(w, h, color, image::ImageFormat::Png);

        // Without a folder
        let _ = paths::delete_folder(&paths::themes());
        check("Astolfo is there without any files", names() == FIRST && packs::chosen() == FIRST && ART.iter().all(|art| picture(FIRST, art.0).is_some_and(|found| found.1)));
        let own = packs::view(FIRST);
        check_with("and has its colors and places", own["light"]["Accent"] == "FF95B9" && own["dark"]["Accent"] == "FF80B3" && own["light"]["BackgroundZoom"] == 165.0 && own["dark"]["Logo"] == false && own["odd"].items().is_empty(), &own);
        let same = || ART.iter().all(|art| { let (a, inside) = picture(FIRST, art.0).unwrap(); let b = image::load_from_memory(art.1).unwrap(); inside && (b.width() > 1600 || a == b.into_rgba8()) });
        packs::prepare().unwrap();
        check("writing it down changes nothing, so it is not loaded again", packs::view(FIRST) == own);
        let files = || fs::read_dir(at(FIRST, "")).unwrap().count();
        check_with("Astolfo is put into the folder", files() == 11 && packs::view(FIRST)["light"] == own["light"] && packs::view(FIRST)["dark"] == own["dark"], files());
        check("its pictures are the same", same());
        write(FIRST, "Face.png", &png(90, 90, RED));
        check("a changed picture is used", picture(FIRST, "Face").is_some_and(|found| !found.1 && found.0.get_pixel(9, 9).0 == RED) && packs::view(FIRST)["stamp"] != own["stamp"]);
        check("the colors are explained in it", inner::names_explained());
        fs::write(at(FIRST, "Chibi.png"), "broken").unwrap();
        fs::remove_file(at(FIRST, "Face.png")).unwrap();
        packs::prepare().unwrap();
        check("changed files stay", files() == 10 && fs::read(at(FIRST, "Chibi.png")).unwrap() == b"broken");
        check("broken and missing ones come from the program", picture(FIRST, "Chibi").is_some_and(|found| found.1) && picture(FIRST, "Face").is_some_and(|found| found.1) && packs::view(FIRST)["odd"] == json!(["Chibi.png"]));
        write(FIRST, "theme.ini", b"");
        check("so do the colors", packs::view(FIRST)["light"]["Accent"].is_string());
        paths::delete_folder(&at(FIRST, "")).unwrap();
        packs::prepare().unwrap();
        check("a deleted Astolfo comes back", files() == 11);

        // The other themes that come with the app
        let sources = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("themes");
        let bring = |theme: &str| for entry in fs::read_dir(sources.join(theme)).unwrap().flatten() { write(theme, &entry.file_name().to_string_lossy(), &fs::read(entry.path()).unwrap()) };
        // Minimalistic has no background, banner, loading picture and star. The other two have a light and a dark one.
        let whole = |theme: &str| ART.iter().all(|art| match picture(theme, art.0) {
            Some(found) => found.1 == (theme == FIRST || theme == "Minimalistic" && art.0 == "Spark") && found.0.width() > 60,
            None => theme == "Minimalistic" && art.0.contains('-')
        });
        for (theme, pictures, _) in &packs::OURS[1..] {
            bring(theme);
            let look = packs::view(theme);
            check_with("a theme that comes with the app has every picture", whole(theme) && look["odd"] == json!([]), theme);
            check_with("and every color for light and dark", ["light", "dark"].iter().all(|side| packs::NAMES.iter().all(|name| inner::has(&look, side, name).len() == 6)), &look);
            check_with("it is ours until something in it changes", !packs::stays(&paths::data(), std::path::Path::new(&format!(r"Themes\{theme}\{}", pictures[pictures.len() - 3].0))), theme);
        }
        check_with("Astolfo stays the first one and the one that is used", names() == "Astolfo, Giselle, Juuzou, Makima, Minimalistic" && packs::chosen() == FIRST, names());
        let two = |theme: &str| packs::DARK.iter().filter(|art| picture(theme, art).is_some_and(|dark| picture(theme, art.trim_end_matches("-Dark")).unwrap().0 != dark.0)).count();
        check("only Minimalistic has another small figure and face for the dark side", packs::OURS.iter().all(|(theme, ..)| two(theme) == if *theme == "Minimalistic" { 2 } else { 0 }));
        check("and no picture for the loading screen", packs::OURS.iter().all(|(theme, ..)| packs::has_loading(theme) == (*theme != "Minimalistic")));
        let look = packs::view("Minimalistic");
        check_with("it is plain on both sides, Astolfo is not", look["light"]["Plain"] == true && look["dark"]["Plain"] == true && own["light"]["Plain"] != true && own["dark"]["Plain"] != true, &look);
        for (theme, ..) in &packs::OURS[1..] { paths::delete_folder(&at(theme, "")).unwrap() }
        // Saved data is somewhere else than the program
        let next = paths::app().join("Themes");
        fs::create_dir_all(next.join("Beside")).unwrap();
        fs::write(next.join("Beside").join("theme.ini"), "Accent=445566").unwrap();
        let found = names();
        let seen = packs::view("Beside")["light"]["Accent"] == "445566";
        write("Beside", "theme.ini", b"Accent=778899");
        let mine = packs::view("Beside")["light"]["Accent"] == "778899" && names() == found;
        paths::delete_folder(&next).unwrap();
        paths::delete_folder(&at("Beside", "")).unwrap();
        check_with("themes next to the program count too, the saved one goes first", found == "Astolfo, Beside" && seen && mine, found);

        // A theme with one background and one figure
        write("Red", "Background.png", &png(1200, 700, RED));
        write("Red", "chibi.PNG", &png(100, 180, [0, 0, 0, 0]));
        write("Red", "theme.ini", b"Accent = #c8102e\r\n[Dark]\r\nHeader=102030\r\nText=nothing\r\nBackgroundx=20%\r\nLogo=no\r\n");
        let red = packs::view("Red");
        check_with("colors are read, wrong ones are left out", red["light"] == json!({ "Accent": "C8102E" }) && red["dark"] == json!({ "Accent": "C8102E", "Header": "102030", "BackgroundX": 20.0, "Logo": false }), &red);
        check("nothing of Astolfo is left in it, only the star", ART.iter().all(|art| picture("Red", art.0).is_some_and(|found| found.1 == (art.0 == "Spark"))));
        let size = |theme: &str, art: &str| picture(theme, art).unwrap().0.dimensions();
        check_with("pictures get the shape of their place", size("Red", "Chibi") == (180, 180) && size("Red", "Face").0 == size("Red", "Face").1 && size("Red", "Banner-Light") == (1256, 320) && size("Red", "Loading-Dark") == (1200, 700), format!("{:?} {:?}", size("Red", "Banner-Light"), size("Red", "Chibi")));
        let banner = picture("Red", "Banner-Dark").unwrap().0;
        check("a short banner fades out to the left", banner.get_pixel(5, 100).0[3] == 0 && banner.get_pixel(1250, 100).0 == RED && banner.width() as f32 / banner.height() as f32 > 3.9);
        write("Red", "Background-Dark.jpg", &draw(400, 900, [10, 20, 200, 255], image::ImageFormat::Jpeg));
        check("a dark side can have its own", picture("Red", "Background-Dark").unwrap().0.get_pixel(9, 9).0[2] > 150 && picture("Red", "Background-Light").unwrap().0.get_pixel(9, 9).0[0] == 200);

        // Colors from pictures, and themes with only a part
        write("Only pictures", "Face.jpg", &draw(300, 500, [30, 160, 70, 255], image::ImageFormat::Jpeg));
        let accent = packs::view("Only pictures")["light"]["Accent"].words();
        check_with("without a file the color comes from the pictures", accent.len() == 6 && accent[2..4] > accent[..2] && accent[2..4] > accent[4..], &accent);
        check("a face alone puts no background behind the list", picture("Only pictures", "Background-Light").is_none() && picture("Only pictures", "Chibi").unwrap().0.get_pixel(0, 0).0[3] == 0 && picture("Only pictures", "Icon").is_some());
        check("grey pictures have no color", inner::color(&image::RgbaImage::from_pixel(20, 20, image::Rgba([120, 121, 122, 255]))).is_none());
        write("Only colors", "theme.ini", "\u{FEFF}[Both]\nAccent=3d7bff\n".as_bytes());
        check("a theme without pictures shows the ones of Astolfo", ART.iter().all(|art| picture("Only colors", art.0).is_some_and(|found| found.1)) && packs::view("Only colors")["dark"]["Accent"] == "3D7BFF");

        // One file for many places is read once while a theme is loaded, and never kept afterwards.
        packs::remember();
        let first = picture("Red", "Background-Light").unwrap().0;
        write("Red", "Background.png", &png(1200, 700, [1, 2, 3, 255]));
        check("a file is read once", picture("Red", "Loading-Light").unwrap().0 == first);
        packs::forget();
        check("and again the next time", picture("Red", "Loading-Light").unwrap().0.get_pixel(0, 0).0 == [1, 2, 3, 255]);
        write("Red", "Background.png", &png(1200, 700, RED));
        let source = |art: &str| packs::source("Red", art);
        check("the same source only for the same look", source("Loading-Light") == source("Background-Light") && source("Banner-Light") != source("Banner-Dark") && source("Banner-Light") != source("Background-Light") && source("Background-Dark") != source("Background-Light") && source("Chibi") == source("Icon") && source("Face") != source("Chibi") && source("Spark") == "Spark");

        // Files that are no pictures
        for (file, bytes) in [("Background.png", &b"\x89PNG\r\n\x1a\nbroken"[..]), ("Banner.bmp", b"BM123456"), ("Loading.png", b"text"), ("Notes.txt", b"x")] { write("Odd", file, bytes) }
        check_with("files that can't be shown are named", packs::view("Odd")["odd"] == json!(["Banner.bmp", "Loading.png"]) && picture("Odd", "Background-Light").is_none(), &packs::view("Odd")["odd"]);
        let mut huge = png(1, 1, RED);
        huge[16..24].copy_from_slice(&[0, 1, 0, 0, 0, 1, 0, 0]);
        write("Odd", "Background.png", &huge);
        check("a picture that is far too big is not read", picture("Odd", "Background-Light").is_none());

        // The list and the choice
        fs::create_dir_all(at("Empty", "")).unwrap();
        fs::write(paths::themes().join("file.txt"), "x").unwrap();
        check_with("lists the folders that are themes", names() == "Astolfo, Odd, Only colors, Only pictures, Red", names());
        let before = packs::view("Red")["stamp"].clone();
        write("Red", "theme.ini", b"Accent=112233\n");
        check("a changed file is noticed", packs::view("Red")["stamp"] != before && call("themes.look", &json!({ "name": "Red" })).unwrap()["light"]["Accent"] == "112233");
        set("Interface", "Pack", "Red");
        check("the chosen theme is used", packs::chosen() == "Red" && call("start.settings", &json!({})).unwrap()["pack"]["name"] == "Red" && call("themes.list", &json!({})).unwrap()["pack"]["name"] == "Red");
        for name in ["Gone", r"..\Themes\Red", "../Themes/Red", "", ".", "..", r"C:\Windows"] { set("Interface", "Pack", name); check_with("a theme that is not in the folder counts as Astolfo", packs::chosen() == FIRST, name) }
        for name in ["Gone", r"..\Themes\Red", "", ".."] { check_with("and can't be looked at", call("themes.look", &json!({ "name": name })) == Err("This theme is gone".into()), name) }
        check("small pictures only for themes", packs::sample("Red 1a").is_some_and(|bytes| bytes.starts_with(b"\x89PNG")) && packs::sample(r"..\Themes\Red 1a").is_none() && packs::sample("Red").is_none());

        // A new one
        lock(&STARTED).clear();
        check("makes a new theme and opens its folder", call("themes.create", &json!({ "name": " Makima " })) == Ok("Makima".into()) && started().last().is_some_and(|opened| opened.contains("Makima")));
        let text = fs::read_to_string(at("Makima", "theme.ini")).unwrap();
        check_with("with the explanation and no color yet", packs::view("Makima")["dark"] == json!({}) && picture("Makima", "Face").is_some_and(|found| found.1) && text.starts_with("; Makima\r\n; Save this file") && !text.contains("Astolfo") && text.contains("Background "), &text);
        write("Makima", "Chibi.png", &png(120, 120, RED));
        check_with("its first picture gives it the color and nothing of Astolfo stays", packs::view("Makima")["light"]["Accent"] == "C8102E" && picture("Makima", "Face").is_some_and(|found| !found.1) && picture("Makima", "Banner-Light").is_none() && picture("Makima", "Background-Dark").is_none(), &packs::view("Makima")["light"]);
        for name in ["", "  ", "..", "a/b", r"a\b", "a:b", "CON", "com1.x", "x\u{7}"] { check_with("refuses names that are no folder", call("themes.create", &json!({ "name": name })).is_err() && !inner::allowed(name.trim()), name) }
        check("refuses one that exists", call("themes.create", &json!({ "name": "makima" })) == Err("This theme already exists".into()) && call("themes.create", &json!({ "name": "astolfo" })).is_err());
        call("themes.folder", &json!({})).unwrap();
        check("opens the folder", started().last().is_some_and(|opened| opened.trim_end().ends_with("Themes")));
        set("Interface", "Pack", FIRST);
        paths::delete_folder(&paths::themes()).unwrap();
    }

    /// Sizes of small windows, and that a window in use is left alone.
    pub fn small_windows() {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::*;
        let area = |player: &Player| unsafe { let mut area = RECT::default(); GetWindowRect(player.window().unwrap(), &mut area).unwrap(); area };
        let size = |player: &Player| { let area = area(player); (area.right - area.left, area.bottom - area.top) };
        let framed = |player: &Player| unsafe { GetWindowLongW(player.window().unwrap(), GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 };
        let near = |now: (i32, i32), wanted: (i32, i32)| (now.0 - wanted.0).abs() <= 2 && (now.1 - wanted.1).abs() <= 2;
        let size_is = |width: &str, height: &str| for (name, value) in [("WindowSize", "Custom"), ("WindowWidth", width), ("WindowHeight", height)] { set("AccountControl", name, value) };
        let tick = |front: u32, quiet: u32, over: bool| { person(front, quiet, over); let all = players::all(); live::tick(&all); account_control::tick(&all); stage::tick(&all); pause(100) };
        let ticks = |seconds: f64, front: u32, done: &dyn Fn() -> bool| until_for(seconds, || { tick(front, AWAY, false); done() });

        let accounts = fresh(&["One", "Two"]);
        accounts::edit_window(&strings(&["100"]), &json!({ "minimize": true })).unwrap();
        person(0, AWAY, false);

        // In full screen when it joins, and someone plays already
        pretend::FULL.store(true, Ordering::Relaxed);
        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        let one = until_window(&accounts[0]);
        pretend::FULL.store(false, Ordering::Relaxed);
        check_with("starts in full screen", until(|| !framed(&one) && size(&one).0 >= 1000), format!("{:?}", size(&one)));
        let screen = size(&one);
        for _ in 0..4 { tick(one.id, 100, true) }
        joins(&one, &accounts[0], 1);
        check("a window someone plays in is not minimized after joining", !ticks(3.0, one.id, &|| one.is_minimized()) && live::phase_of(one.id) == Some(live::Phase::Playing));
        check_with("and stays in full screen", !framed(&one) && size(&one) == screen, format!("{:?}", size(&one)));
        check("it is minimized when they are done", ticks(5.0, 0, &|| one.is_minimized()));
        one.show();
        until(|| !one.is_minimized());
        check_with("then it has a frame", framed(&one), format!("{:?}", size(&one)));
        check_with("and the size Roblox needs", until(|| near(size(&one), (816, 639))), format!("{:?}", size(&one)));

        // Another size
        size_is("400", "300");
        check_with("a new size is there at once", ticks(4.0, 0, &|| near(size(&one), (416, 339))), format!("{:?}", size(&one)));
        ticks(2.2, 0, &|| false);
        // Roblox makes itself larger when it is used.
        let grow = || unsafe { let place = area(&one); MoveWindow(one.window().unwrap(), place.left, place.top, 416, 340, true).unwrap() };
        grow();
        check_with("in use it is as large as Roblox needs", !ticks(3.0, one.id, &|| !near(size(&one), (816, 638))), format!("{:?}", size(&one)));
        check_with("and small again afterwards", ticks(3.0, 0, &|| near(size(&one), (416, 339))), format!("{:?}", size(&one)));
        ticks(2.2, 0, &|| false);
        // For a moment an opening window is no longer minimized, but still where Windows keeps minimized ones.
        unsafe { SetWindowPos(one.window().unwrap(), None, -32000, -32000, 160, 28, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSENDCHANGING).unwrap() }
        check_with("a window that is just opening is left alone", !ticks(1.0, 0, &|| size(&one) != (160, 28)), format!("{:?}", area(&one)));
        unsafe { MoveWindow(one.window().unwrap(), 30, 30, 816, 638, true).unwrap() }
        check_with("and gets small where it opens", ticks(3.0, 0, &|| near(size(&one), (416, 339)) && area(&one).left == 30), format!("{:?}", area(&one)));
        ticks(2.2, 0, &|| false);
        grow();
        check_with("it is not fought over when Roblox grows alone", !ticks(3.0, 0, &|| !near(size(&one), (816, 638))), format!("{:?}", size(&one)));
        unsafe { MoveWindow(one.window().unwrap(), 30, 30, 1100, 800, true).unwrap() }
        check_with("a size made by hand stays", !ticks(4.0, 0, &|| size(&one) != (1100, 800)), format!("{:?}", size(&one)));

        // The grid leaves the window in use where it is.
        size_is("500", "300");
        set("AccountControl", "AutoGrid", "true");
        launcher::launch(&accounts[1], &to(1818), true).unwrap();
        let two = until_window(&accounts[1]);
        for _ in 0..2 { tick(one.id, 300, true) }
        check_with("the grid arranges the other window", ticks(7.0, one.id, &|| near(size(&two), (502, 332)) || near(size(&two), (516, 339))), format!("{:?}", size(&two)));
        check_with("but not the one in use", size(&one) == (1100, 800), format!("{:?}", area(&one)));
        check_with("which gets its place afterwards", ticks(5.0, 0, &|| size(&one) == size(&two) && (area(&one).left - area(&two).left).abs() >= 480), format!("{:?} {:?}", area(&one), area(&two)));
        size_is("600", "400");
        stage::new_size();
        check_with("the grid follows a new size", ticks(4.0, 0, &|| size(&one).0 >= 602 && size(&two) == size(&one)), format!("{:?} {:?}", size(&one), size(&two)));
        set("AccountControl", "WindowSize", "Auto");
        stage::new_size();
        check_with("Auto fits both next to each other", ticks(4.0, 0, &|| size(&one).0 >= 700 && size(&two) == size(&one) && (area(&one).left - area(&two).left).abs() >= 700), format!("{:?} {:?}", area(&one), area(&two)));

        set("AccountControl", "AutoGrid", "false");
        *lock(&players::SAID) = None;
        *lock(&in_use::SAID) = None;
    }

    /// A Roblox somebody opened with the website, so with a number this app does not know.
    fn from_website(number: u32) -> Arc<Player> {
        let before: Vec<u32> = players::all().iter().map(|player| player.id).collect();
        pretend::start(&pretend::player(), &format!("roblox-player:1+launchmode:play+browsertrackerid:{number}"), false).unwrap();
        let new = || players::all().into_iter().find(|player| !before.contains(&player.id) && player.window().is_some());
        until(|| new().is_some());
        new().expect("a window")
    }

    /// The way Roblox writes it now, without the line about the connection
    fn joins_now(player: &Player, account: &Login, job: usize) { write_log(player, &[&format!("[FLog::Output] ! Joining game '{}' place 1818 at 10.0.0.1", server(job)), &format!("[FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:1818, join_time:0.1, universeid:2818, sid:x, userid:{},", account.user_id)]); }

    /// Many windows in the same second, with all their logs. Each one has to get its own, or the wrong window would be closed.
    pub fn same_second() {
        let names = ["One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight"];
        let accounts = fresh(&names);
        live::tick(&[]);
        for number in 0..names.len() - 1 { pretend::start(&pretend::player(), &format!("roblox-player:1+launchmode:play+browsertrackerid:{}", 900 + number), false).unwrap(); }
        launcher::launch(&accounts[7], &to(1818), true).unwrap();
        check("8 windows at once", until_for(12.0, || players::all().iter().filter(|player| player.window().is_some()).count() == names.len()));

        // The helper of each start leaves a tiny log that comes first, and all the names have the same second.
        let mut open = players::all();
        open.sort_by_key(|player| player.started_for().is_some());
        let first = open.iter().map(|player| player.started).min().unwrap();
        let name = |number: usize| paths::roblox_data().join("logs").join(format!("0.700.0.7000001_{}Z_Player_{number:05X}_last.log", (chrono::DateTime::<chrono::Utc>::from(first) + chrono::Duration::seconds(2)).format("%Y%m%dT%H%M%S")));
        for number in 0..8 { fs::write(name(number), "2026-12-28T00:00:00.000Z,0.01,1,6 [FLog::Output] Just the helper\r\n").unwrap() }
        ticking(3.0, || false);
        check("the log of a helper belongs to nobody", open.iter().all(|player| !live::has_log(player.id)));

        for (index, player) in open.iter().enumerate().rev() {
            // From the last to the first, so the order says nothing either.
            fs::rename(write_log(player, &["[FLog::Output] Start"]), name(100 - index)).unwrap();
            use std::io::Write;
            let mut log = fs::File::options().append(true).open(name(100 - index)).unwrap();
            for line in [format!("[FLog::Output] ! Joining game '{}' place 1818 at 10.0.0.1", server(index)), format!("[FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:1818, join_time:0.1, universeid:2818, sid:x, userid:{},", accounts[index].user_id)] { write!(log, "2026-12-28T00:00:00.000Z,1.0,1,6 {line}\r\n").unwrap() }
        }
        let start = Instant::now();
        let right = || accounts.iter().zip(&open).filter(|(account, player)| { let own = players::of(account); own.len() == 1 && own[0].id == player.id && live::phase_of(player.id) == Some(live::Phase::Playing) }).count();
        ticking(8.0, || right() == names.len());
        check_with("every account has its own window", right() == names.len(), format!("{} of {}", right(), names.len()));
        check_with("within a moment", start.elapsed().as_secs_f64() < 5.0, start.elapsed().as_secs_f64());
        call("players", &json!({ "ids": [accounts[2].id()], "do": "close" })).unwrap();
        check("closing one closes the right one", until(|| players::all().len() == names.len() - 1) && players::of(&accounts[2]).is_empty() && !players::all().iter().any(|player| player.id == open[2].id));
        end_players();
        live::tick(&players::all());
    }

    /// What somebody plays without this app is their own business.
    pub fn own_joins() {
        let accounts = fresh(&["Main", "Farm"]);
        let entries = || call("history", &json!({})).unwrap();
        let time = || call("store.times", &json!({ "account": "100" })).unwrap()["g1"][3].whole().unwrap_or(0);
        history::clear().unwrap();
        game_store::load().unwrap();
        call("store.set", &json!({ "account": "100", "games": [{ "id": "g1", "name": "Mine", "place": "1818", "slots": [] }] })).unwrap();
        playtime::checks::forget();
        call("discord.set", &json!({ "link": format!("https://discord.com/api/webhooks/123456789012345678/{}", "t".repeat(60)) })).unwrap();
        for kind in ["Opened", "Joined", "Lost", "Rejoined", "Failed", "Closed", "Pictures"] { set("Discord", kind, "true") }
        accounts::edit_window(&strings(&["100", "101"]), &json!({ "rejoin": true })).unwrap();
        set("Rejoin", "Wait", "2");
        roblox().posts.clear();
        live::tick(&[]);

        let window = from_website(701);
        joins_now(&window, &accounts[0], 1);
        check("it is recognized", ticking(12.0, || window.account().is_some() && live::phase_of(window.id) == Some(live::Phase::Playing)));
        window.answer(true);
        ticking(2.5, || false);
        check_with("no play time, also after a yes", time() == 0, time());
        check("nothing for the report", live::lines().is_empty() && !window.noted());
        call("discord.report", &json!({})).unwrap();
        let sent = roblox().posts.clone();
        check_with("Send now has no picture of it", sent.len() == 1 && sent[0].contains("No Roblox is open"), format!("{sent:?}"));
        roblox().posts.clear();

        let count = started().len();
        write_log(&window, &[DROPPED]);
        let new = || players::of(&accounts[0]).into_iter().find(|player| player.id != window.id && player.window().is_some());
        check("Auto Rejoin brings it back", ticking(16.0, || started().len() > count && new().is_some()));
        let again = new().unwrap();
        joins_now(&again, &accounts[0], 1);
        check("into the game", ticking(12.0, || live::phase_of(again.id) == Some(live::Phase::Playing)));
        ticking(2.5, || false);
        check("that is still the same own game", !again.noted() && live::lines().is_empty() && time() == 0);
        again.close();
        ticking(2.0, || false);
        check_with("the history has nothing of all that", entries().items().is_empty(), entries());
        let sent = roblox().posts.clone();
        check_with("and Discord heard nothing", sent.is_empty(), format!("{sent:?}"));

        // The same account, now with the app
        live::leave_out(&accounts.iter().map(|account| account.user_id).collect());
        pause(2500);
        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        let ours = playing(&accounts[0], 3);
        ticking(2.5, || false);
        check("started here it counts again", ours.noted() && live::lines().len() == 1 && time() > 0);
        check_with("and is in the history", until(|| entries().items().iter().any(|entry| entry["kind"] == "joined")), entries());
        check("and Discord hears of it", until(|| roblox().posts.iter().any(|post| post.contains("In a game"))));

        // Side by side
        let window = from_website(702);
        joins_now(&window, &accounts[1], 4);
        ticking(12.0, || window.account().is_some());
        let lines = live::lines();
        check("only the one from the app is in the report", players::all().len() == 2 && lines.len() == 1 && lines[0].0.id == ours.id);
        end_players();
        live::tick(&players::all());
    }

    /// Accounts that joined through the website instead of this app.
    pub fn joined_outside() {
        let accounts = fresh(&["One", "Two"]);
        let ids: Vec<_> = accounts.iter().map(|account| account.id()).collect();
        let state = |index: usize| { launcher::watch(&players::all()); accounts::view(&accounts[index]) };
        let stranger = |player: &Player| write_log(player, &[&format!("[FLog::Output] ! Joining game '{}' place 1818 at 10.0.0.1", server(9)), "[FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:1818, join_time:1.5, universeid:2818, sid:x, userid:999,"]);
        let in_game = |player: &Player, job: usize| ticking(15.0, || live::phase_of(player.id) == Some(live::Phase::Playing) && live::server_of(player.id).is_ok_and(|now| now.job == server(job)));
        history::clear().unwrap();
        live::tick(&[]);

        let window = from_website(555);
        live::tick(&players::all());
        check("a window from the website belongs to nobody at first", window.account().is_none() && state(0)["state"] != "running" && live::view()["windows"][0]["id"].is_null());
        check("so it can't be closed for the account", call("players", &json!({ "ids": [ids[0]], "do": "close" })).is_err_and(|error| error.contains("not running")));

        roblox().seen.clear();
        let real = joins_now;
        real(&window, &accounts[0], 1);
        check("it gets into the game", in_game(&window, 1));
        check("the log says whose it is", window.account().is_some_and(|account| account.user_id == accounts[0].user_id) && players::of(&accounts[0]).len() == 1 && players::of(&accounts[1]).is_empty());
        let now = state(0);
        check_with("the list shows it as running, with the dot", now["state"] == "running" && now["presence"]["type"] == 2 && now["presence"]["place"] == "1818", &now);
        check("the other account stays as it is", state(1)["state"] != "running" && state(1)["presence"].is_null());
        let asked = roblox().asked("presence");
        check_with("Roblox is not asked where it is", asked == 0, asked);
        check("the page shows its name", live::view()["windows"][0]["id"] == ids[0]);
        check("the window gets its name after a yes", { window.answer(true); set("General", "WindowNames", "true"); power::tick(&players::all()); until(|| window.shown_title() == "Roblox - One") });

        // Older versions of Roblox say it a little after the connection.
        joins(&window, &accounts[1], 2);
        check("somebody else can join with the same window", in_game(&window, 2) && window.account().is_some_and(|account| account.user_id == accounts[1].user_id) && state(1)["state"] == "running" && state(0)["state"] != "running" && state(0)["presence"].is_null());
        stranger(&window);
        check("someone who is not in the list belongs to nobody", in_game(&window, 9) && window.account().is_none() && state(1)["state"] != "running" && state(0)["state"] != "running");
        real(&window, &accounts[0], 3);
        check("and it can be the first one again", in_game(&window, 3) && state(0)["state"] == "running");

        // What Roblox said before is over once the game was left here.
        accounts[0].edit(|data| data.presence = Some(presence::Presence { user: accounts[0].user_id, kind: presence::Kind::InGame, ..Default::default() }));
        check("it can be closed for the account", call("players", &json!({ "ids": [ids[0]], "do": "close" })).unwrap() == 1 && until(|| players::all().is_empty()));
        live::tick(&players::all());
        check_with("then the dot is gone and it no longer runs", state(0)["state"] != "running" && state(0)["presence"].is_null(), state(0));

        // Auto Rejoin. The names of the logs only have full seconds, so not right after the last one.
        accounts::edit_window(&ids, &json!({ "rejoin": true })).unwrap();
        set("Rejoin", "Wait", "2");
        pause(3000);
        let window = from_website(556);
        real(&window, &accounts[0], 4);
        check("another one is recognized too", in_game(&window, 4));
        window.answer(true);
        let count = started().len();
        write_log(&window, &[DROPPED]);
        let back = ticking(16.0, || started().len() > count && players::of(&accounts[0]).iter().any(|player| player.id != window.id && player.window().is_some()));
        check_with("Auto Rejoin brings it back to its server", back && unescape(started().last().unwrap()).contains(&server(4)), format!("{:?}, phase {:?}, coming back {}, {:?}", started().last(), live::phase_of(window.id), live::coming_back(accounts[0].user_id), events("control")));
        check("and nobody is asked about the new window", players::of(&accounts[0]).iter().any(|player| player.started_for().is_some() && player.user() == 0));
        live::leave_out(&accounts.iter().map(|account| account.user_id).collect());
        accounts::edit_window(&ids, &json!({ "rejoin": false })).unwrap();
        end_players();
        live::tick(&players::all());
        pause(4000);

        // Both opened at the same moment, and at first there is only the log of one of them. These logs do not say who wrote them.
        NAMELESS.store(true, Ordering::Relaxed);
        watcher::SURE.store(0, Ordering::Relaxed);
        let (one, two) = (from_website(557), from_website(558));
        real(&one, &accounts[0], 5);
        ticking(6.0, || one.account().is_some());
        ticking(3.0, || false);
        check("one log never counts for two windows", one.account().is_some_and(|account| account.user_id == accounts[0].user_id) && two.account().is_none());
        real(&two, &accounts[1], 6);
        check("the other one is recognized by its own", ticking(8.0, || two.account().is_some_and(|account| account.user_id == accounts[1].user_id)) && one.account().is_some_and(|account| account.user_id == accounts[0].user_id));
        NAMELESS.store(false, Ordering::Relaxed);
        watcher::SURE.store(20, Ordering::Relaxed);
        end_players();
        live::tick(&players::all());
        pause(3000);

        // The same with one that was started here. That one is sure whose it is.
        let outside = from_website(559);
        pretend::start(&pretend::player(), &format!("roblox-player:1+browsertrackerid:{}", accounts[0].tracker()), false).unwrap();
        let ours = until_window(&accounts[0]);
        real(&ours, &accounts[0], 7);
        check("a window from the website never takes the log of one started here", ticking(8.0, || live::phase_of(ours.id) == Some(live::Phase::Playing)) && !ticking(3.0, || players::of(&accounts[0]).len() != 1) && outside.account().is_none());

        // Windows that were open before the app
        end_players();
        live::forget();
        pause(3000);
        let window = from_website(560);
        real(&window, &accounts[1], 8);
        check("one that was open before the app is recognized", in_game(&window, 8) && state(1)["state"] == "running" && state(1)["presence"]["type"] == 2);
    }

    /// Roblox that was opened without this app: the settings only count for it after a yes.
    pub fn asked_windows() {
        let accounts = fresh(&["Main", "Farm"]);
        let ids: Vec<_> = accounts.iter().map(|account| account.id()).collect();
        let asked = || { outside::tick(&players::all()); outside::view() };
        let follow = |player: &Player, on: bool| call("instances.follow", &json!({ "windows": [player.id], "on": on })).unwrap();
        history::clear().unwrap();
        call("discord.set", &json!({ "link": format!("https://discord.com/api/webhooks/123456789012345678/{}", "t".repeat(60)) })).unwrap();
        for kind in ["Opened", "Joined", "Closed"] { set("Discord", kind, "true") }
        // What this account has of its own. The other one has nothing.
        accounts::edit_window(&ids[..1], &json!({ "limit": "50", "minimize": true })).unwrap();
        person(0, AWAY, false);
        live::tick(&[]);

        unsafe { std::env::set_var("PRETEND_SOUND", "1") }
        let (main, farm, stranger) = (from_website(601), from_website(602), from_website(603));
        unsafe { std::env::remove_var("PRETEND_SOUND") }
        launcher::launch(&accounts[1], &to(1818), true).unwrap();
        let ours = until_window(&accounts[1]);
        live::leave_out(&[accounts[1].user_id].into());
        let theirs = [&main, &farm, &stranger];
        forget_events();
        check_with("right after the start nobody knows whose it is, so nothing is asked", asked().items().is_empty(), asked());
        joins_now(&main, &accounts[0], 1);
        write_log(&stranger, &[&format!("[FLog::Output] ! Joining game '{}' place 1818 at 10.0.0.1", server(9)), "[FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:1818, join_time:1.5, universeid:2818, sid:x, userid:999,"]);
        check("they are recognized", ticking(12.0, || main.account().is_some() && stranger.user() == 999));
        let find = |player: &Player| asked().items().iter().find(|question| question["window"] == player.id).cloned().unwrap_or(Value::Null);
        check_with("it asks for the account that joined", find(&main)["id"] == ids[0] && find(&main)["other"] == false && find(&main)["at"].whole().is_some_and(|window| window != 0), find(&main));
        check_with("and for one that is not in the list", find(&stranger)["id"] == "" && find(&stranger)["other"] == true, find(&stranger));
        check_with("one that stays in the menu is asked about after a moment", until(|| find(&farm)["other"] == false), find(&farm));
        joins_now(&farm, &accounts[1], 2);
        check("and gets its name once it joins", ticking(12.0, || find(&farm)["id"] == ids[1]));
        check_with("never for one that was started here", asked().items().len() == 3 && find(&ours).is_null(), asked());
        let told = events("outside").len();
        for _ in 0..5 { asked(); }
        check_with("the window only hears of it when something changes", events("outside").len() == told && (3..=5).contains(&told), told);

        // Everything that can happen to a window, for these three and the one from here
        let all = players::all();
        let four = [&main, &farm, &stranger, &ours];
        let small = |player: &Player| player.window().is_some_and(|window| stage::see_through(window).unwrap_or(255) < 200);
        let place = |player: &Player| unsafe { let mut area = windows::Win32::Foundation::RECT::default(); _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(player.window().unwrap(), &mut area); (area.left, area.top, area.right, area.bottom) };
        let normal = 0x20;
        let has_sound = until_for(3.0, || theirs.iter().all(|player| power::is_muted(player.id).is_some()));
        if !has_sound { println!("       no sound device, muting was not checked") }
        let look = || {
            power::tick(&all);
            stage::fade(&all, 60.0);
            pause(150);
            four.map(|player| { let slow = priority(player).0 != normal; (slow, small(player), !has_sound || player.id == ours.id || power::is_muted(player.id) == Some(slow)) })
        };
        set("Performance", "SavePower", "true");
        set("Performance", "MuteBackground", "true");
        set("AccountControl", "MinimizePicked", "true");
        set("General", "WindowNames", "true");
        let (no, yes) = ((false, false, true), (true, true, true));
        check_with("without an answer nothing happens to them", look() == [no, no, no, yes], format!("{:?}", look()));
        check("no name in the title either", theirs.iter().all(|player| !player.shown_title().contains('-')));
        account_control::keep_minimized(&all);
        check("Keep minimized leaves them open", until(|| ours.is_minimized()) && { pause(300); theirs.iter().all(|player| !player.is_minimized()) });
        ours.show();
        until(|| !ours.is_minimized());
        let before = theirs.map(|player| place(player));
        check_with("Grid only places the one from here", stage::grid(&all, Default::default()).is_ok_and(|count| count == 1) && { pause(300); theirs.map(|player| place(player)) == before }, format!("{:?}", theirs.map(|player| place(player))));
        check("Auto Minimize does not count for them", theirs.iter().all(|player| !account_control::minimizes(player)));

        let state = |index: usize| { launcher::watch(&players::all()); accounts::view(&accounts[index]) };
        let row = |player: &Player| live::view()["windows"].items().iter().find(|row| row["window"] == player.id).cloned().unwrap_or(Value::Null);
        check("their status is there all the same", state(0)["state"] == "running" && state(0)["presence"]["type"] == 2 && row(&main)["state"] == "playing" && row(&main)["outside"] == true && row(&main)["follows"] == false);
        check("the one from here needs no answer", row(&ours)["outside"] == false && row(&ours)["follows"] == true);

        // No, and a yes for the others
        check("the answers arrive", follow(&farm, false) == 1 && follow(&main, true) == 1 && follow(&stranger, true) == 1);
        check_with("then nothing is asked anymore", asked().items().is_empty() && events("outside").last().is_some_and(|left| left.items().is_empty()), asked());
        check_with("a no leaves it alone, a yes counts for the others", look() == [yes, no, yes, yes], format!("{:?}", look()));
        check("the account gets its name and its own limit", until(|| main.shown_title() == "Roblox - Main") && row(&main)["limit"] == 50.0 && row(&main)["follows"] == true && row(&farm)["follows"] == false);
        check("somebody who is not in the list gets no name", !stranger.shown_title().contains('-'));
        check("Auto Minimize: the account's own choice, or the one for all when it has none", account_control::minimizes(&main) && account_control::minimizes(&stranger) && !account_control::minimizes(&farm) && !account_control::minimizes(&ours));
        follow(&farm, true);
        accounts::edit_window(&ids[1..], &json!({ "fps": "30" })).unwrap();
        check("an account with settings of its own keeps to them", !account_control::minimizes(&farm));
        follow(&farm, false);
        let before = place(&farm);
        check_with("Grid places the ones with a yes", stage::grid(&all, Default::default()).is_ok_and(|count| count == 3) && { pause(300); place(&farm) == before }, format!("{before:?} {:?}", place(&farm)));
        account_control::keep_minimized(&all);
        check("Keep minimized too", until(|| main.is_minimized() && stranger.is_minimized()) && { pause(300); !farm.is_minimized() });

        // One click on a single window still does what it says.
        let act = |windows: &[u32], what: &str| call("instances.do", &json!({ "windows": windows, "do": what })).unwrap();
        let (down, small) = (act(&[farm.id], "minimize"), until(|| farm.is_minimized()));
        act(&[farm.id], "show");
        let open = until(|| !farm.is_minimized());
        check_with("a window with a no can be minimized and shown by hand", down == 1 && small && open, format!("{down} {small} {open}"));
        let many = act(&[], "minimize");
        check_with("Minimize all does not mean it", { pause(300); !farm.is_minimized() }, &many);
        act(&[farm.id], "minimize");
        until(|| four.iter().all(|player| player.is_minimized()));
        act(&[], "show");
        check("Show all does", until(|| four.iter().all(|player| !player.is_minimized())));

        // The answer can be changed.
        main.show();
        until(|| !main.is_minimized());
        follow(&main, false);
        check_with("a no after a yes puts it back to normal", until(|| look()[0] == no) && main.shown_title() == "Roblox" && row(&main)["limit"].is_null(), format!("{:?} {}", look(), main.shown_title()));
        check("that asks nothing again", asked().items().is_empty());
        check("one from here can't be left out this way", follow(&ours, false) == 0 && ours.obeys());

        // The history and Discord only know what was started here.
        ticking(2.5, || false);
        let entries = call("history", &json!({})).unwrap();
        check_with("a yes does not put it into the history", !main.noted() && !stranger.noted() && entries.items().iter().all(|entry| entry["kind"] != "joined"), entries);
        check_with("the report only has the one from here", live::lines().iter().all(|line| line.0.id == ours.id), live::lines().len());

        check("it can be closed for the account", call("players", &json!({ "ids": [ids[0]], "do": "close" })).unwrap() == 1 && until(|| !players::all().iter().any(|player| player.id == main.id)));
        follow(&farm, true);
        let last = from_website(604);
        check_with("another one is asked about again", until(|| asked().items().len() == 1) && find(&last)["other"] == false, asked());
        // Nobody looked at the card in the menu, and later a game is joined.
        call("instances.follow", &json!({ "windows": [last.id], "on": false, "ignored": true })).unwrap();
        check("without an answer it counts as a no", asked().items().is_empty() && !last.obeys());
        joins_now(&last, &accounts[0], 3);
        check_with("it asks once more when a game is joined", ticking(12.0, || find(&last)["id"] == ids[0]), asked());
        call("instances.follow", &json!({ "windows": [last.id], "on": false, "ignored": true })).unwrap();
        joins_now(&last, &accounts[1], 4);
        ticking(4.0, || last.account().is_some_and(|account| account.user_id == accounts[1].user_id));
        check_with("but not at every game", asked().items().is_empty() && !last.obeys(), asked());
        last.answer(false);
        last.ask_again();
        check("it waits for an answer again", asked().items().len() == 1);
        last.close();
        check_with("a closed one is not", until(|| asked().items().is_empty()), asked());
        for name in ["SavePower", "MuteBackground"] { set("Performance", name, "false") }
        power::end(&players::all());
        *lock(&players::SAID) = None;
        *lock(&in_use::SAID) = None;
    }

    /// The Sync button: a Roblox with a no counts like one that was started here from then on.
    pub fn synced_windows() {
        let accounts = fresh(&["Main", "Farm"]);
        let id = accounts[0].id();
        let entries = |kind: &str| call("history", &json!({})).unwrap().items().iter().filter(|entry| entry["kind"] == kind).cloned().collect::<Vec<_>>();
        let times = || { let times = call("store.times", &json!({ "account": "100" })).unwrap()["g1"].clone(); (times[0].whole().unwrap_or(0), times[3].whole().unwrap_or(0)) };
        let unsynced = |index: usize| accounts::view(&accounts[index])["unsynced"] == true;
        let watch = |seconds: f64| { ticking(seconds, || { outside::tick(&players::all()); false }); };
        let follow = |player: &Player, on: bool| call("instances.follow", &json!({ "windows": [player.id], "on": on })).unwrap();
        history::clear().unwrap();
        game_store::load().unwrap();
        call("store.set", &json!({ "account": "100", "games": [{ "id": "g1", "name": "Mine", "place": "1818", "slots": [] }] })).unwrap();
        playtime::checks::forget();
        call("discord.set", &json!({ "link": format!("https://discord.com/api/webhooks/123456789012345678/{}", "t".repeat(60)) })).unwrap();
        for kind in ["Joined", "Closed"] { set("Discord", kind, "true") }
        accounts::edit_window(&strings(&["100", "101"]), &json!({ "rejoin": true })).unwrap();
        set("Rejoin", "Wait", "2");
        set("Performance", "SavePower", "true");
        person(0, AWAY, false);
        roblox().posts.clear();
        live::tick(&[]);

        let window = from_website(801);
        let begun = now();
        joins_now(&window, &accounts[0], 1);
        check("it is in its game", ticking(12.0, || live::phase_of(window.id) == Some(live::Phase::Playing)));
        let inside = now();
        outside::tick(&players::all());
        check("without an answer there is no button yet", !unsynced(0));
        forget_events();
        follow(&window, false);
        check("a no brings the button, only for this account", unsynced(0) && !unsynced(1));
        check("the list hears of it", until(|| events("accounts").iter().any(|event| event["changed"].items().iter().any(|account| account["id"] == id && account["unsynced"] == true))));
        check("others can't be synced", call("instances.sync", &json!({ "ids": [accounts[1].id()] })).is_err());
        watch(4.0);
        check("until then nothing is noted", times() == (0, 0) && entries("joined").is_empty() && roblox().posts.is_empty() && live::lines().is_empty());

        check("the button counts for its window", call("instances.sync", &json!({ "ids": [id] })).unwrap() == 1 && window.obeys() && window.noted() && !unsynced(0));
        let so_far = times();
        let played = (now() - inside) / 1000;
        check_with("the whole game is play time", (played - 1..=played + 2).contains(&so_far.1), format!("{so_far:?} of {played}"));
        check("it is in the history, from when it joined", until(|| entries("joined").len() == 1) && entries("joined")[0]["at"].whole().is_some_and(|at| (begun - 1000..=inside + 1000).contains(&at)) && entries("joined")[0]["id"] == id);
        check("Discord hears of it", until(|| roblox().posts.iter().any(|post| post.contains("In a game"))));
        check("the report and its pictures have it", live::lines().len() == 1 && live::lines()[0].0.id == window.id);
        let normal = 0x20;
        check("and the settings count", { power::tick(&players::all()); priority(&window).0 != normal });
        check("a second time there is nothing to do", call("instances.sync", &json!({ "ids": [id] })).is_err());
        watch(2.5);
        check_with("the time goes on", times().1 > so_far.1, format!("{:?}", times()));

        // Left out again in Account control, and synced once more
        follow(&window, false);
        check("a no takes it all back", !window.obeys() && !window.noted() && unsynced(0) && live::lines().is_empty() && { power::tick(&players::all()); priority(&window).0 == normal });
        watch(1.0);
        let before = times();
        watch(4.0);
        check_with("the time stands still", times() == before && entries("left").is_empty(), format!("{:?} {before:?}", times()));
        call("instances.sync", &json!({ "ids": [id] })).unwrap();
        check_with("the time in between never counts", times().1 - before.1 <= 1, format!("{:?} {before:?}", times()));
        check("this one is a new entry", until(|| entries("joined").len() == 2) && entries("joined")[0]["at"].whole().is_some_and(|at| now() - at < 3000));

        // Like any other it comes back, and that counts too.
        watch(1.5);
        let count = started().len();
        write_log(&window, &[DROPPED]);
        let new = || players::of(&accounts[0]).into_iter().find(|player| player.id != window.id && player.window().is_some());
        check("Auto Rejoin brings it back", ticking(16.0, || started().len() > count && new().is_some()));
        let again = new().unwrap();
        joins_now(&again, &accounts[0], 1);
        check("into the game", ticking(12.0, || live::phase_of(again.id) == Some(live::Phase::Playing)));
        outside::tick(&players::all());
        check("one that was started here never has the button", !unsynced(0));
        check_with("and it still counts", again.noted() && until(|| entries("back").len() == 1) && entries("lost").len() == 1, call("history", &json!({})).unwrap());
        again.close();
        watch(1.5);
        check("the end is noted", until(|| entries("left").len() == 1));

        // Closed without being synced
        let last = from_website(802);
        joins_now(&last, &accounts[1], 2);
        check("another one by hand", ticking(12.0, || last.account().is_some()));
        follow(&last, false);
        check("has the button", unsynced(1) && !unsynced(0));
        last.close();
        watch(1.0);
        check("which goes away when it closes", !unsynced(1) && !players::all().iter().any(|player| player.id == last.id));
        end_players();
        live::tick(&players::all());

        // A game that began the day before yesterday
        let before = times();
        let hours = 49;
        playtime::since(4242, "100", 1818, now() - hours * 3_600_000);
        let after = times();
        check_with("every day gets its own part", (hours * 3600 - 3..=hours * 3600 + 2).contains(&(after.1 - before.1)) && after.0 - before.0 <= 86_400, format!("{before:?} {after:?}"));
        playtime::follow(&[], |_| None);
        check("and only once", times() == after);
        set("Performance", "SavePower", "false");
        power::end(&players::all());
        *lock(&players::SAID) = None;
        *lock(&in_use::SAID) = None;
    }

    /// One Roblox that hangs must not hold up the others.
    pub fn frozen_windows() {
        use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::*;
        let area = |player: &Player| unsafe { let mut area = RECT::default(); GetWindowRect(player.window().unwrap(), &mut area).unwrap(); area };
        let accounts = fresh(&["One", "Two"]);
        for name in ["SavePower", "MuteBackground"] { set("Performance", name, "true") }
        set("General", "WindowNames", "true");
        person(0, AWAY, false);
        for account in &accounts { launcher::launch(account, &to(1818), true).unwrap(); }
        let (one, two) = (playing(&accounts[0], 1), playing(&accounts[1], 2));
        let both = || vec![one.clone(), two.clone()];
        let hang = |milliseconds: usize| unsafe { PostMessageW(Some(one.window().unwrap()), pretend::FREEZE, WPARAM(milliseconds), LPARAM(0)).unwrap(); pause(200) };
        let took = |work: &dyn Fn()| { let start = Instant::now(); work(); start.elapsed().as_millis() };
        let all = |note: &str| {
            let desktop = HWND::default();
            let times = [
                ("looking", took(&|| { players::all(); players::in_front(); })),
                ("live", took(&|| live::tick(&both()))),
                ("control", took(&|| account_control::tick(&both()))),
                ("power", took(&|| power::tick(&both()))),
                ("stage", took(&|| stage::tick(&both()))),
                ("afk", took(&|| afk::tick(&both()))),
                ("watcher", took(&|| watcher::tick(&both()))),
                ("grid", took(&|| { stage::grid(&both(), desktop).unwrap(); })),
                ("opacity", took(&|| stage::fade(&both(), 60.0))),
                ("background", took(&|| { stage::send_away(&one); })),
                ("back", took(&|| { stage::bring_back(&one); })),
                ("small", took(&|| stage::shrink(&one, &both()))),
                ("minimize", took(&|| { one.minimize(); })),
                ("show", took(&|| { one.show(); })),
                ("Anti-AFK", took(&|| { afk::trial::round(std::slice::from_ref(&one)); })),
                ("name", took(&|| one.name(Some("Another name")))),
            ];
            check_with(&format!("nothing waits for a window that hangs {note}"), times.iter().all(|time| time.1 < 900), format!("{times:?}"));
        };
        check("a normal window answers", stage::answers(one.window().unwrap()));

        hang(12_000);
        let start = Instant::now();
        check("one that hangs does not", !stage::answers(one.window().unwrap()) && stage::answers(two.window().unwrap()));
        all("since a moment");
        pause(5500);
        all("for a while");
        set("Discord", "Pictures", "true");
        call("discord.set", &json!({ "link": format!("https://discord.com/api/webhooks/123456789012345678/{}", "t".repeat(60)) })).unwrap();
        two.show();
        until(|| !two.is_minimized());
        let sending = took(&|| call("discord.report", &json!({})).map(drop).unwrap());
        let report = roblox().posts.last().unwrap().clone();
        check_with("the report has the picture of the others", sending < 3000 && report.contains("name=\"files[0]\"") && report.contains("(no picture)"), format!("{sending} ms {}", report.chars().take(500).collect::<String>()));
        check_with("it still hung until now", start.elapsed().as_millis() < 11_500 && !stage::answers(one.window().unwrap()), start.elapsed().as_millis());
        check("then it answers again", until_for(8.0, || stage::answers(one.window().unwrap())));
        one.show();
        check("and can be shown again", until(|| !one.is_minimized()));
        hang(2500);
        stage::grid(&both(), HWND::default()).unwrap();
        let other = area(&two);
        check("the grid does not wait for it", !stage::answers(one.window().unwrap()));
        check_with("later it has its place next to the other one", until(|| { stage::tick(&both()); pause(200); let now = area(&one); (now.right - now.left, now.bottom - now.top) == (other.right - other.left, other.bottom - other.top) && now.left != other.left && now.top == other.top }), format!("{:?} {other:?}", area(&one)));
        *lock(&players::SAID) = None;
        *lock(&in_use::SAID) = None;
    }

    /// The internet is gone while several accounts wait to come back.
    pub fn outage() {
        let accounts = fresh(&["One", "Two", "Three"]);
        for (name, value) in [("Enabled", "true"), ("Wait", "2"), ("Tries", "1")] { set("Rejoin", name, value) }
        accounts::edit_window(&strings(&["100", "101", "102"]), &json!({ "rejoin": true })).unwrap();
        live::tick(&players::all());
        for account in &accounts { launcher::launch(account, &to(1818), true).unwrap(); }
        let open: Vec<_> = accounts.iter().map(|account| playing(account, 1)).collect();
        let probes = || roblox().seen.iter().filter(|asked| asked.contains("client-version/WindowsPlayer")).count();
        let before = probes();
        roblox().offline = true;
        let count = started().len();
        for player in &open { write_log(player, &[DROPPED]); }
        check("one of them looks for the internet", ticking(8.0, || probes() == before + 1));
        ticking(7.0, || false);
        check_with("and the others wait for it", probes() == before + 1 && started().len() == count, probes() - before);
        check_with("until the next look", ticking(8.0, || probes() == before + 2), probes() - before);
        roblox().offline = false;
        check_with("then all of them come back", ticking(40.0, || accounts.iter().zip(&open).all(|(account, old)| players::of(account).iter().any(|player| player.id != old.id && player.window().is_some()))), started().len() - count);
        let links: Vec<_> = started()[count..].iter().map(|link| unescape(link)).collect();
        check_with("to the server they were in", links.len() == 3 && links.iter().all(|link| link.contains(&format!("gameId={}", server(1)))), format!("{links:?}"));
        let log = fs::read_to_string(paths::log()).unwrap_or_default();
        let lines = |text: &str| log.lines().filter(|line| line.contains("clientsettingscdn.roblox.com") && line.contains(text)).count();
        check_with("the log says it once, and when it is back", lines("offline") == 1 && lines("answers again") == 1, format!("{} {}", lines("offline"), lines("answers again")));

        // Roblox does not say whether a server has room
        check("a full server is full", !servers::has_room(&accounts[0], 1818, &server(3)).unwrap());
        roblox().offline = true;
        check("without an answer the same server is worth a try", servers::has_room(&accounts[0], 1818, &server(3)).unwrap());
        roblox().offline = false;
        roblox().limit_next = 5;
        check("also when it is asked too often", servers::has_room(&accounts[0], 1818, &server(3)).unwrap());
        roblox().limit_next = 0;

        // One setting for many accounts
        let names: Vec<_> = (0..12).map(|number| format!("Many{number}")).collect();
        let many = fresh(&names.iter().map(String::as_str).collect::<Vec<_>>());
        *lock(&pretend::BUSY) = (0, 0);
        let result = call("me.setPrivate", &json!({ "ids": many.iter().map(|account| account.id()).collect::<Vec<_>>(), "value": "Friends" })).unwrap();
        let most = lock(&pretend::BUSY).1;
        check_with("many accounts ask for a few at a time", result["changed"] == 12 && (2..=4).contains(&most), format!("{most} {result}"));
    }

    /// The app starts while Roblox is open since hours.
    pub fn long_logs() {
        let accounts = fresh(&["One"]);
        history::clear().unwrap();
        pretend::start(&pretend::player(), &format!("roblox-player:1+browsertrackerid:{}", accounts[0].tracker()), false).unwrap();
        check("a window is open", until(|| players::all().iter().any(|player| player.window().is_some())));
        let player = players::all().pop().unwrap();
        joins(&player, &accounts[0], 1);
        let filler = vec!["[FLog::Something] a line about something else that nobody needs to know"; 100_000];
        for _ in 0..2 { write_log(&player, &filler); }
        write_log(&player, &["[FLog::Network] Sending disconnect with reason: 285"]);
        joins(&player, &accounts[0], 2);
        write_log(&player, &filler);
        set("Watcher", "Enabled", "true");

        let (mut longest, mut looks, mut wrong, start) = (0, 0, vec![], Instant::now());
        while live::server_of(player.id).map(|now| now.job).ok() != Some(server(2)) || live::phase_of(player.id) != Some(live::Phase::Playing) {
            if start.elapsed().as_secs() > 40 { break }
            let look = Instant::now();
            let all = players::all();
            live::tick(&all);
            watcher::tick(&all);
            longest = longest.max(look.elapsed().as_millis());
            looks += 1;
            let row = &live::view()["windows"][0];
            if row["state"] == "playing" && row["job"] != server(2) { wrong.push(row.to_string()) }
            pause(30);
        }
        println!("       {looks} looks, the longest one {longest} ms, {:.1} s", start.elapsed().as_secs_f64());
        check_with("a long log is read to its end", live::phase_of(player.id) == Some(live::Phase::Playing) && live::server_of(player.id).unwrap().job == server(2), live::view());
        check_with("in several looks that are all short", looks > 4 && longest < 700, format!("{looks} {longest}"));
        check_with("and what is long over is not shown", wrong.is_empty(), wrong.join(" "));
        check_with("nothing of it is news", call("history", &json!({})).unwrap().items().is_empty(), call("history", &json!({})).unwrap());
        write_log(&player, &[DROPPED]);
        check("but what happens now is", ticking(6.0, || call("history", &json!({})).unwrap().items().iter().any(|entry| entry["kind"] == "lost")));
    }

    pub fn trying_forever() {
        let accounts = fresh(&["One"]);
        for (name, value) in [("Enabled", "true"), ("Wait", "2"), ("Tries", "0")] { set("Rejoin", name, value) }
        accounts::edit_window(&strings(&["100"]), &json!({ "rejoin": true })).unwrap();
        live::tick(&players::all());
        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        let mut one = playing(&accounts[0], 1);
        for time in ["first", "second", "third"] {
            write_log(&one, &[DROPPED]);
            check(&format!("comes back the {time} time without a limit"), comes_again(&accounts[0], one.id).is_some());
            if time != "third" { one = playing(&accounts[0], 1) }
        }
        check("and never gives up", !events("toast").iter().any(|toast| toast["title"] == "Rejoin stopped"));
    }

    pub fn relaunching() {
        fresh(&["One", "Two", "Three"]);
        { let mut roblox = roblox(); for person in &mut roblox.people { person.presence = 1 } let two = &mut roblox.people[1]; (two.presence, two.place, two.job) = (2, 1818, Some(server(1))); }
        relaunch_after("5", "101,102");
        roblox().seen.clear();
        check("waits before it asks or starts anything", !watch_for(4.0, || !started().is_empty() || asked("") > 0) && relaunch_says("start again, the next one in "));
        check_with("relaunches only who is not in a game", watch_for(4.0, || !started().is_empty()) && !watch_for(1.5, || started().len() > 1) && started()[0].contains("TICKET102"), started().join("\n"));
        check_with("asks as little as possible", asked("presence") <= 6, seen());
        check("tells what it did", until(|| relaunch_says("Relaunched 1 account at ")));
        set("AccountControl", "AutoRelaunch", "false");
        account_control::tick(&[]);

        // Something is wrong with the server that was entered.
        forget_events();
        lock(&STARTED).clear();
        set("AccountControl", "RelaunchJobId", "nonsense");
        relaunch_after("5", "100");
        watch_for(6.5, || false);
        check("says what is wrong", watch_for(6.0, || relaunch_says("This is not a Job ID or a private server lin")));
        set("AccountControl", "RelaunchJobId", "https://www.roblox.com/share?code=ended&type=Server");
        account_control::tick(&[]);
        set("AccountControl", "AutoRelaunch", "false");
        account_control::tick(&[]);
        relaunch_after("5", "100");
        roblox().seen.clear();
        watch_for(9.0, || false);
        check_with("and asks about a private server that ended only once a minute", asked("resolve-link") == 1 && asked("") == 1 && started().is_empty() && relaunch_says("This private server is inactive, next try in "), seen());
        set("AccountControl", "RelaunchJobId", "");
        set("AccountControl", "AutoRelaunch", "false");
    }

    pub fn relaunching_windows() {
        let accounts = fresh(&["One", "Two", "Three", "Four"]);
        for person in &mut roblox().people { person.presence = 1 }
        relaunch_after("5", "100,101,102");
        for account in &accounts[..3] { launcher::launch(account, &to(1818), true).unwrap(); pause(200) }
        watch_for(8.0, || windows(&players::all()));
        let (one, two, three) = (until_window(&accounts[0]), until_window(&accounts[1]), until_window(&accounts[2]));
        joins(&one, &accounts[0], 1);
        joins(&two, &accounts[1], 2);
        roblox().seen.clear();
        check("leaves alone who plays, and who still loads", !watch_for(9.0, || started().len() > 3) && !three.gone());
        check_with("without asking Roblox", asked("") == 0, seen());

        write_log(&one, &[DROPPED]);
        write_log(&two, &["[FLog::Network] Sending disconnect with reason: 285", "[FLog::SingleSurfaceApp] returnToLuaApp: ... App has been initialized, returning from game."]);
        check("waits after a kick", !watch_for(4.0, || started().len() > 3) && relaunch_says(" start again, the next one in "));
        check_with("brings back a kicked one and one in the home menu", watch_for(8.0, || started().len() == 5) && one.gone() && two.gone() && !three.gone(), format!("{} started", started().len() - 3));
        check("the new windows get their time", !watch_for(3.0, || started().len() > 5));

        // Roblox does not answer: it could be in a game somewhere else.
        set("AccountControl", "RelaunchTargets", "103");
        roblox().limit_next = 1;
        check("without an answer it waits", !watch_for(7.5, || started().len() > 5) && relaunch_says("Roblox does not answer, next try in "));
        set("AccountControl", "AutoRelaunch", "false");
        account_control::tick(&[]);
    }

    /// The Instances page and the Anti-AFK look at the same windows, each on a thread of its own.
    pub fn no_freeze() {
        let accounts = fresh(&["One", "Two"]);
        for (name, value) in [("Enabled", "true"), ("Way", "press"), ("Minutes", "18")] { set("AntiAfk", name, value) }
        for account in &accounts { launcher::launch(account, &to(1818), true).unwrap() }
        until(|| players::all().len() == 2 && windows(&players::all()));

        static LOOKS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
        static END: AtomicBool = AtomicBool::new(false);
        std::thread::spawn(|| while !END.load(Ordering::Relaxed) { let all = players::all(); live::tick(&all); afk::tick(&all); LOOKS[0].fetch_add(1, Ordering::Relaxed); });
        std::thread::spawn(|| while !END.load(Ordering::Relaxed) { live::view(); LOOKS[1].fetch_add(1, Ordering::Relaxed); });
        pause(6000);
        let before = LOOKS.each_ref().map(|look| look.load(Ordering::Relaxed));
        let goes_on = until_for(3.0, || LOOKS.iter().zip(before).all(|(look, before)| look.load(Ordering::Relaxed) > before + 5));
        // The rest of the run would wait forever too.
        if !goes_on { println!("  FAIL the page and the Anti-AFK wait for each other, after {before:?} rounds"); end_players(); std::process::exit(1) }
        check("the page and the Anti-AFK never wait for each other", before.iter().all(|count| *count > 50));
        END.store(true, Ordering::Relaxed);
        pause(300);
        set("AntiAfk", "Enabled", "false");
    }

    /// The question about a Roblox from outside, the list of accounts and its changes all lock the same things.
    pub fn no_freeze_outside() {
        let accounts = fresh(&["One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight"]);
        live::tick(&[]);
        let window = from_website(801);
        joins_now(&window, &accounts[0], 1);
        check("it is in its game", ticking(12.0, || live::phase_of(window.id) == Some(live::Phase::Playing)));

        static LOOKS: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];
        static END: AtomicBool = AtomicBool::new(false);
        fn again(which: usize, work: impl Fn(usize) + Send + 'static) { std::thread::spawn(move || while !END.load(Ordering::Relaxed) { work(LOOKS[which].fetch_add(1, Ordering::Relaxed)); std::thread::sleep(Duration::from_micros(200)) }); }
        let found = players::all();
        again(0, move |round| { window.ask_again(); outside::tick(&found); outside::answer(&[window.id], round % 2 == 0, false); });
        again(1, |_| { accounts::views(); });
        again(2, |_| { accounts::changed(100); accounts::send_changes() });
        pause(5000);
        let before = LOOKS.each_ref().map(|look| look.load(Ordering::Relaxed));
        let goes_on = until_for(3.0, || LOOKS.iter().zip(before).all(|(look, before)| look.load(Ordering::Relaxed) > before + 5));
        if !goes_on { println!("  FAIL the question and the list wait for each other, after {before:?} rounds"); end_players(); std::process::exit(1) }
        check_with("the question and the list never wait for each other", before.iter().all(|count| *count > 50), format!("{before:?}"));
        END.store(true, Ordering::Relaxed);
        pause(300);
    }

    /// Whose start it was.
    fn has_started(account: &Login) -> bool { let ticket = format!("TICKET{}", account.id()); started().iter().any(|start| start.contains(&ticket)) }
    const TO_THE_MENU: [&str; 2] = ["[FLog::Network] Sending disconnect with reason: 285", "[FLog::SingleSurfaceApp] returnToLuaApp: ... App has been initialized, returning from game."];

    /// What runs by itself takes nobody out of a Roblox that was opened without this app, until somebody says yes.
    pub fn left_alone() {
        let accounts = fresh(&["Source", "Own", "Other"]);
        for person in &mut roblox().people { person.presence = 1 }
        set("General", "EnableMultiRbx", "true");
        multi_roblox::update();
        live::tick(&[]);
        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        let source = until_window(&accounts[0]);
        joins_now(&source, &accounts[0], 1);
        let own = from_website(801);
        joins_now(&own, &accounts[1], 5);
        let plays = |player: &Player| live::phase_of(player.id) == Some(live::Phase::Playing);
        check("both play", ticking(12.0, || plays(&source) && plays(&own)));
        outside::answer(&[own.id], false, false);

        for (name, value) in [("SyncSource", "100"), ("SyncTargets", "101,102"), ("PersistenceFollow", "true")] { set("AccountControl", name, value) }
        check("one is followed", watch_for(6.0, || events("control").iter().any(|event| event["status"] == "Following Source")));
        joins_now(&source, &accounts[0], 2);
        check("only who is not in a window of their own goes along", watch_for(8.0, || has_started(&accounts[2])) && !watch_for(2.5, || has_started(&accounts[1])));
        outside::answer(&[own.id], true, false);
        joins_now(&source, &accounts[0], 3);
        check("after a yes it goes along too", watch_for(8.0, || has_started(&accounts[1])));
        set("AccountControl", "PersistenceFollow", "false");
        // Three were sent, next to the first two. Otherwise the last one would only open after everything here is over.
        check("all of them open", until_for(12.0, || { let all = players::all(); all.len() == 5 && windows(&all) }));
    }

    /// In the menu an account is out of its game, but its window is still open.
    pub fn left_in_menu() {
        let accounts = fresh(&["Own", "Other"]);
        for person in &mut roblox().people { person.presence = 1 }
        live::tick(&[]);
        let own = from_website(801);
        joins_now(&own, &accounts[0], 1);
        check("it is in its game", ticking(12.0, || live::phase_of(own.id) == Some(live::Phase::Playing)));
        outside::answer(&[own.id], false, false);
        write_log(&own, &TO_THE_MENU);
        relaunch_after("5", "100,101");
        check("relaunching leaves it in its menu", watch_for(12.0, || has_started(&accounts[1])) && !watch_for(4.0, || has_started(&accounts[0])) && !own.gone());
        own.close();
        check("and starts the account once it is closed", watch_for(12.0, || has_started(&accounts[0])));
        set("AccountControl", "AutoRelaunch", "false");
        account_control::tick(&[]);
        for account in &accounts { until_window(account); }
    }

    /// A game somebody joined without this app stays their own when Auto Rejoin brings it back.
    pub fn own_again() {
        let accounts = fresh(&["Own"]);
        let account = &accounts[0];
        let plays = |id: u32| live::phase_of(id) == Some(live::Phase::Playing);
        let entries = || call("history", &json!({})).unwrap().items().len();
        let marked = || accounts::saved()[0]["Fields"]["OwnGame"] == "true";
        accounts::edit_window(&strings(&["100"]), &json!({ "rejoin": true })).unwrap();
        history::clear().unwrap();
        live::tick(&[]);

        set("Rejoin", "Wait", "5");
        let window = from_website(801);
        joins_now(&window, account, 1);
        check("it is in its game", ticking(12.0, || plays(window.id)));
        outside::answer(&[window.id], true, false);
        write_log(&window, &[DROPPED]);
        check("it is about to come back", ticking(8.0, || live::coming_back(100)));
        outside::answer(&[window.id], false, false);
        check("a no stops that too", !live::coming_back(100) && !ticking(7.0, || !started().is_empty()) && !window.gone());
        window.close();
        ticking(2.0, || false);

        set("Rejoin", "Wait", "2");
        let window = from_website(802);
        joins_now(&window, account, 2);
        check("another one", ticking(12.0, || plays(window.id)));
        outside::answer(&[window.id], true, false);
        write_log(&window, &[DROPPED]);
        let new = || players::of(account).into_iter().find(|player| player.id != window.id && player.window().is_some());
        check("Auto Rejoin brings it back", ticking(16.0, || !started().is_empty() && new().is_some()));
        let id = new().unwrap().id;
        joins_now(&new().unwrap(), account, 2);
        check("into its game", ticking(12.0, || plays(id)) && !new().unwrap().noted() && marked());

        // The app is closed and opened again while it runs.
        players::forget();
        live::forget();
        outside::forget();
        let now = || players::all().into_iter().find(|player| player.id == id).unwrap();
        check("a new copy of the app knows the game", ticking(12.0, || plays(id) && now().account().is_some()));
        check_with("and it is still their own", !now().noted() && now().obeys() && live::lines().is_empty() && entries() == 0, format!("noted {}, {} lines, {} entries", now().noted(), live::lines().len(), entries()));
        now().close();
        ticking(2.0, || false);
        launcher::launch(account, &to(1818), true).unwrap();
        check("started here it counts again", until_window(account).noted() && !marked());
    }

    /// Without the app every Roblox has its sound, also the next one.
    pub fn sound_after_closing() {
        let accounts = fresh(&["One"]);
        let open = || { let window = open_with(&accounts[0], "PRETEND_SOUND"); until_for(3.0, || power::is_muted(window.id).is_some()); window };
        let first = open();
        if power::is_muted(first.id).is_none() { return println!("       no sound device, muting was not checked") }
        *lock(&players::SAID) = Some(0);
        set("Performance", "MuteBackground", "true");

        // The app closes in the middle of a round.
        power::tick(&[first.clone()]);
        check("mutes it in the background", power::is_muted(first.id) == Some(true));
        power::end(&[first.clone()]);
        power::tick(&[first.clone()]);
        check("the round that was still going on does not mute it again", power::is_muted(first.id) == Some(false) && !settings::on("Performance", "Muted"));
        first.close();
        pause(1000);
        let second = open();
        check("and the next one has its sound", power::is_muted(second.id) == Some(false));

        // One that was opened without the app, while another one is muted
        power::forget();
        power::tick(&[second.clone()]);
        // Windows needs a few seconds to write that down.
        pause(6000);
        unsafe { std::env::set_var("PRETEND_SOUND", "1") }
        let own = from_website(555);
        unsafe { std::env::remove_var("PRETEND_SOUND") }
        until_for(3.0, || power::is_muted(own.id).is_some());
        check("Windows starts another one without sound", !own.obeys() && power::is_muted(own.id) == Some(true));
        let look = || { pause(4100); power::tick(&[second.clone(), own.clone()]) };
        look();
        check("it gets its sound, and the other one stays quiet", power::is_muted(own.id) == Some(false) && power::is_muted(second.id) == Some(true));
        power::mute_by_hand(own.id);
        look();
        check("whoever mutes it in Windows wants it that way", power::is_muted(own.id) == Some(true));
        own.close();

        // Closed while it was muted, and the app after it. Windows needs a few seconds.
        second.close();
        pause(1000);
        power::tick(&[]);
        power::end(&[]);
        pause(6000);
        let third = open();
        check("one that was closed without sound does not pass that on", power::is_muted(third.id) == Some(false));

        // Windows shuts down.
        power::forget();
        power::tick(&[third.clone()]);
        check("muted once more", power::is_muted(third.id) == Some(true));
        engine::windows_ends();
        check("the sound is back before Windows shuts down, and it is still noted", power::is_muted(third.id) == Some(false) && settings::on("Performance", "Muted"));
        *lock(&players::SAID) = None;
    }

    /// Windows gives a program the sound it had the last time.
    pub fn sound_after_muting() {
        let accounts = fresh(&["One"]);
        let first = open_with(&accounts[0], "PRETEND_SOUND");
        if !until_for(3.0, || power::is_muted(first.id).is_some()) { return println!("       no sound device, muting was not checked") }

        set("Performance", "MuteBackground", "true");
        power::tick(&[first.clone()]);
        check("mutes the first one", power::is_muted(first.id) == Some(true));
        first.close();
        pause(1000);
        set("Performance", "MuteBackground", "false");
        power::tick(&players::all());
        println!("       still noted as muted after it was closed: {}", settings::on("Performance", "Muted"));

        let second = open_with(&accounts[0], "PRETEND_SOUND");
        until_for(3.0, || power::is_muted(second.id).is_some());
        println!("       the next one starts muted: {:?}", power::is_muted(second.id));
        // It looks every four seconds.
        check("the next Roblox gets its sound", until_for(6.0, || { power::tick(&players::all()); pause(200); power::is_muted(second.id) == Some(false) && !settings::on("Performance", "Muted") }));

        // Closed while muted, together with the app
        set("Performance", "MuteBackground", "true");
        power::tick(&[second.clone()]);
        second.close();
        pause(500);
        power::end(&[]);
        power::forget();
        set("Performance", "MuteBackground", "false");
        let third = open_with(&accounts[0], "PRETEND_SOUND");
        until_for(3.0, || power::is_muted(third.id).is_some());
        power::tick(&players::all());
        check("also after the app was closed", power::is_muted(third.id) == Some(false));

        // The efficiency mode of a copy that was ended
        set("Performance", "SavePower", "true");
        power::tick(&[third.clone()]);
        check("notes that it slowed one down", settings::on("Performance", "Saving") && priority(&third) == (0x4000, 1));
        power::forget();
        set("Performance", "SavePower", "false");
        power::tick(&[third.clone()]);
        check_with("a new copy gives it back its speed", priority(&third) == (0x20, 0) && !settings::on("Performance", "Saving"), format!("{:?}", priority(&third)));

        // One that was opened while the app was gone
        check("a new copy notices one that is not slowed down yet", {
            set("Performance", "SavePower", "true");
            settings::set("Performance", "Saving", "true");
            let fourth = open_with(&accounts[0], "PRETEND_SOUND");
            power::forget();
            until_for(3.0, || { power::tick(&[fourth.clone()]); pause(100); priority(&fourth) == (0x4000, 1) })
        });
    }

    pub fn fewer_requests() {
        use std::io::Write;
        let accounts = fresh(&["Source", "Two", "Three"]);

        // Who can be joined: one question for everyone, and one more for the picked one when it hides itself.
        for (index, hides) in [(0, false), (1, true)] { let mut roblox = roblox(); let person = &mut roblox.people[index]; (person.presence, person.place, person.job, person.hides) = (2, 1818, Some(server(1)), hides); }
        for account in &accounts { presence::of(account.user_id, Some(account)).unwrap(); }
        roblox().seen.clear();
        let live = |picked: &str| account_control::sources(picked).unwrap().items().iter().map(|row| row["id"].words()).collect::<Vec<_>>();
        check_with("asks once for all accounts", live("") == ["100"] && asked("presence") == 1, seen());
        check_with("the picked one is known already", live("100") == ["100"] && asked("presence") == 1, seen());
        check_with("a picked one that hides itself is asked", live("101") == ["100", "101"] && asked("presence") == 2, seen());
        check_with("one that plays nothing too, but only once", live("102").len() == 2 && live("102").len() == 2 && live("101").len() == 2 && asked("presence") == 3, seen());
        for person in &mut roblox().people { (person.presence, person.place, person.job, person.hides) = (0, 0, None, false) }

        // The version of Roblox
        check_with("nobody has asked for the version yet", asked("client-version") == 0, seen());
        check_with("it is asked for once, when somebody needs it", launcher::version() == "version-pretend" && launcher::version() == "version-pretend" && asked("client-version") == 1, seen());

        // Following an account that plays on this PC
        set("General", "EnableMultiRbx", "true");
        multi_roblox::update();
        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        let source = until_window(&accounts[0]);
        joins(&source, &accounts[0], 1);
        for (name, value) in [("SyncSource", "100"), ("SyncTargets", "101"), ("PersistenceFollow", "true")] { set("AccountControl", name, value) }
        roblox().seen.clear();
        check("follows a window of this PC", watch_for(4.0, || events("control").iter().any(|event| event["status"] == "Following Source")));
        watch_for(3.0, || false);
        check_with("without asking Roblox", asked("presence") == 0, seen());
        joins(&source, &accounts[0], 2);
        check("and notices right away when it moves", watch_for(4.0, || started().len() == 2) && unescape(&started()[1]).contains(&server(2)));
        set("AccountControl", "PersistenceFollow", "false");
        players::close(&players::all());

        // Only new lines of a log are read.
        let log = paths::roblox_data().join("logs").join("0.700.0.7000001_20261228T000001Z_Player_AAAAA_last.log");
        let write = |text: &str| fs::File::options().create(true).append(true).open(&log).unwrap().write_all(text.as_bytes()).unwrap();
        let filler = "2026-12-28T00:00:00.000Z,1.0,1234,6 [FLog::Output] Something a game writes down all the time, about as long as this line\r\n".repeat(60_000);
        write(&format!("x ! Joining game '{}' place 1818 at 10.0.0.1\r\nx userid:777,\r\n{filler}", server(5)));
        let look = || { let start = Instant::now(); let found = account_control::from_logs(&[777]).remove(&777); (found.and_then(|found| found.job), start.elapsed().as_secs_f64() * 1000.0) };
        let (first, again) = (look(), look());
        check_with("finds the server and reads a log only once", first.0 == Some(server(5)) && again.0 == Some(server(5)) && again.1 < first.1 / 4.0, format!("{first:?} {again:?}"));
        println!("       {:.0} ms, then {:.1} ms", first.1, again.1);
        write(&format!("x ! Joining game '{}' place 1818 at", server(6)));
        check("a line that is not finished yet is left for later", look().0 == Some(server(5)));
        write(" 10.0.0.1\r\nx userid:777,\r\n");
        check("and read when it is", look().0 == Some(server(6)));
        write("x [FLog::Network] Sending disconnect with reason: 288\r\n");
        check("an account that left is not in its server anymore", look().0.is_none());

        // Roblox wants fewer requests.
        roblox().limit_next = 1;
        refused("says so when somebody asked", "limiting", presence::update(&accounts, true));
        roblox().seen.clear();
        check("asks nothing by itself for a while", presence::update(&accounts, false).is_ok() && asked("") == 0);
        check("the button still works, and ends the break", presence::update(&accounts, true).is_ok() && presence::update(&accounts, false).is_ok() && asked("presence") >= 2);

        // Logins at the start
        for account in &accounts { account.edit(|data| (data.last_use, data.session) = (Moment::days_before_now(3), Session::Unknown)) }
        accounts[1].edit(|data| data.last_use = Moment::now());
        roblox().people[2].cookie = "gone".into();
        roblox().seen.clear();
        accounts::check_old_sessions(&Stop::default()).unwrap();
        check_with("checks only the logins that were not used lately", asked("authenticated") == 2 && accounts[1].session() == Session::Good && accounts[2].expired(), seen());
        for account in &accounts { account.edit(|data| data.session = Session::Unknown) }
        roblox().seen.clear();
        accounts::check_old_sessions(&Stop::default()).unwrap();
        check_with("and at the next start only the one that did not work", asked("authenticated") == 1 && accounts[2].expired() && accounts[0].session() == Session::Good, seen());
        accounts[0].edit(|data| data.last_use = Moment::now());
        roblox().people[0].cookie = "gone".into();
        accounts[0].check_session().unwrap();
        accounts[0].edit(|data| data.session = Session::Unknown);
        accounts::check_old_sessions(&Stop::default()).unwrap();
        check("a login that ran out while it was in use is noticed at the next start", accounts[0].expired());
        pause(1800);
        let saved = fs::read_to_string(paths::login_checks()).unwrap();
        check_with("remembers that, and no cookies", saved.contains("\"100\":0") && !saved.contains("WARNING"), saved);
        set("General", "EnableMultiRbx", "false");
    }

    pub fn updates() {
        check("nothing released yet is fine", updater::check().unwrap().is_none());

        // The new version copies itself over the old one and keeps the saved data.
        const PROGRAM: &str = "Caliburn Account Manager.exe";
        let (source, target) = (pretend::folder().join("new"), pretend::folder().join("installed"));
        fs::create_dir_all(source.join("Tools")).unwrap();
        fs::create_dir_all(&target).unwrap();
        fs::write(source.join(PROGRAM), "new").unwrap();
        fs::write(source.join("Tools").join("x.txt"), "tool").unwrap();
        fs::write(target.join(PROGRAM), "old").unwrap();
        fs::write(target.join("AccountData.json"), "mine").unwrap();
        refused("does not touch other folders", "not found", updater::replace(&pretend::folder().join("other").to_string_lossy(), u32::MAX, "x"));
        check("saved data is not part of the app", !paths::app().join("AccountData.json").exists());

        // Themes come with it. One that somebody made or changed stays as it is.
        let sources = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("themes");
        for theme in ["Giselle", "Juuzou", "Makima", "Minimalistic"] {
            for (folder, wanted) in [(&source, true), (&target, theme != "Makima" && theme != "Minimalistic")] {
                fs::create_dir_all(folder.join("Themes").join(theme)).unwrap();
                if wanted { for file in [if theme == "Minimalistic" { "Face-Dark.png" } else { "Face.png" }, "theme.ini"] { fs::copy(sources.join(theme).join(file), folder.join("Themes").join(theme).join(file)).unwrap(); } }
            }
        }
        fs::remove_file(target.join(r"Themes\Giselle\Face.png")).unwrap();
        fs::write(target.join(r"Themes\Juuzou\theme.ini"), "Accent=112233").unwrap();
        fs::remove_file(target.join(r"Themes\Juuzou\Face.png")).unwrap();

        updater::copy_over(&source, &target).unwrap();
        let read = |name: &str| fs::read_to_string(target.join(name)).unwrap();
        let there = |name: &str| target.join("Themes").join(name).is_file();
        check("brings the themes", there(r"Giselle\Face.png") && there(r"Makima\Face.png") && there(r"Makima\theme.ini") && there(r"Minimalistic\Face-Dark.png") && there(r"Minimalistic\theme.ini"));
        check("leaves a changed one alone", read(r"Themes\Juuzou\theme.ini") == "Accent=112233" && !there(r"Juuzou\Face.png"));
        check("copies over the old version and keeps saved data", read(PROGRAM) == "new" && read("Tools\\x.txt") == "tool" && read("AccountData.json") == "mine");

        // A release on the pretend GitHub.
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let plain = zip::write::SimpleFileOptions::default();
        zip.start_file(format!("App/{PROGRAM}"), plain).unwrap();
        std::io::Write::write_all(&mut zip, b"program").unwrap();
        let zip = zip.finish().unwrap().into_inner();
        let digest: String = <sha2::Sha256 as sha2::Digest>::digest(&zip).iter().map(|byte| format!("{byte:02x}")).collect();

        let release = |tag: &str, link: &str, digest: &str| {
            let body = json!({ "tag_name": tag, "body": "New things", "assets": [{ "name": "source.txt" }, { "name": "App.zip", "size": 7, "browser_download_url": link, "digest": format!("sha256:{digest}") }, { "name": "App.zip.sig", "browser_download_url": format!("{link}.sig") }] }).to_string();
            http::answer_with(move |_| Ok(http::Answer { status: 200, headers: vec![], body: body.clone().into_bytes() }));
        };
        let good = format!("{}/releases/download/v99.1.0/App.zip", updater::PROJECT);
        let signed = Arc::new(Mutex::new(signature::sign_for_test("99.1.0", &digest)));
        { let signed = signed.clone(); http::download_with(move |link| Some(if link.ends_with(".sig") { lock(&signed).clone().into_bytes() } else { zip.clone() })) }

        release("v99.1.0", &good, &digest);
        let found = updater::check().unwrap();
        check("finds a newer release", found == Some(json!({ "version": "99.1.0", "notes": "New things", "size": 7 })));
        call("update.install", &json!({})).unwrap();
        let start = started().last().unwrap().clone();
        check_with("starts the new version", start.contains("files\\App\\Caliburn Account Manager.exe --replace \"") && start.contains(&format!(" {} ", std::process::id())) && events("exit").len() == 1, start);
        updater::clean();
        check("cleans up after an update", !paths::update().exists());

        let begun = started().len();
        *lock(&signed) = signature::sign_for_test("99.0.0", &digest);
        updater::check().unwrap();
        refused("refuses an old update under a new number", "not signed", updater::install());
        *lock(&signed) = "nothing".into();
        refused("refuses an update without a real signature", "not signed", updater::install());
        let real = signature::sign_for_test("99.1.0", &digest);
        *lock(&signed) = real.clone();
        *lock(&signature::TEST_KEY) = None;
        refused("refuses one that was signed with another key", "not signed", updater::install());
        check("and starts none of them", started().len() == begun && !paths::update().exists());
        // Made with the script that signs the releases.
        check("knows a signature of the real key", signature::valid("5.1.0", "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03", "HTUUOVpifcdJc7aOT3J370tUlCi+iKLxzj0ux+IFQMVRHdrptdv+jqS/cTIs9P0DEYuy9jjRPunb+S6iWXmjjw==").unwrap() && !signature::valid("5.1.1", "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03", "HTUUOVpifcdJc7aOT3J370tUlCi+iKLxzj0ux+IFQMVRHdrptdv+jqS/cTIs9P0DEYuy9jjRPunb+S6iWXmjjw==").unwrap());
        *lock(&signed) = signature::sign_for_test("99.1.0", &digest);

        release("v99.1.0", &good, "00");
        updater::check().unwrap();
        refused("refuses a damaged download", "damaged", updater::install());
        release("v99.1.0", "https://example.com/App.zip", &digest);
        updater::check().unwrap();
        refused("refuses another address", "unexpected address", updater::install());
        release(&format!("v{}", updater::version()), &good, &digest);
        check("the same version is no update", updater::check().unwrap().is_none());
        release("v3.9.9", &good, &digest);
        check("an older one neither", updater::check().unwrap().is_none());
    }

    /// Made of pretend files, in a folder of its own and with other places than the real ones.
    pub fn installing() {
        use super::setup::{self, PROGRAM, Places, Wish};
        let base = pretend::folder();
        let places = Places { key: format!(r"Software\CaliburnCheck\Tests{}", std::process::id()), menu: base.join("Menu"), desktop: base.join("Desktop"), clips: base.join("Videos") };
        let zip = |files: &[(&str, &str)]| {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
            for (name, text) in files { zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap(); std::io::Write::write_all(&mut zip, text.as_bytes()).unwrap() }
            zip.finish().unwrap().into_inner()
        };
        let own = vec![7u8; 3_000_000];
        let colors = |theme: &str| packs::OURS.iter().find(|ours| ours.0 == theme).unwrap().2;
        let made = setup::pack(&own, &zip(&[("LICENSE", "free"), ("Licenses/CefSharp.txt", "other"), ("Themes/Makima/theme.ini", colors("Makima")), ("Themes/Juuzou/theme.ini", colors("Juuzou")), ("Add Ons/Clipping/Caliburn-Clipping.exe", "recorder"), ("Add Ons/Clipping/Caliburn-Clipping.exe.sig", "signed"), ("Add Ons/Clipping/version.txt", updater::version())]));
        let file = base.join("Setup.exe");
        fs::write(&file, &made).unwrap();
        let package = setup::package(&file).unwrap();

        // Which file is an installer
        let plain = base.join("plain.exe");
        fs::write(&plain, &own).unwrap();
        check("the app itself is no installer", setup::package(&plain).is_none() && setup::package(&std::env::current_exe().unwrap()).is_none());
        fs::write(&plain, "x").unwrap();
        check("a tiny file neither", setup::package(&plain).is_none() && setup::package(&base.join("nothing.exe")).is_none());

        // Folders
        let wrong = |text: &str| setup::check_folder(text).is_err();
        check("refuses what is no whole path", wrong("") && wrong("Games") && wrong(r"..\Games") && wrong(r"\Games") && wrong(r"C:\Ga|mes") && wrong(r"C:\Games:x") && wrong("C:") && wrong("\u{e9}\u{e9}"));
        refused("refuses the temporary folder", "empties this folder", setup::check_folder(&std::env::temp_dir().join("x").to_string_lossy()));
        let ok = |text: &str| setup::check_folder(text).unwrap().to_string_lossy().into_owned();
        check("takes a new folder as it is", ok(r"C:\CaliburnNothing\App") == r"C:\CaliburnNothing\App" && ok("\" C:/CaliburnNothing \"") == r"C:\CaliburnNothing");
        check("makes a folder inside a drive or a full folder", ok(r"C:\") == r"C:\Caliburn Account Manager" && ok(r"C:\Windows") == r"C:\Windows\Caliburn Account Manager");

        // Installing
        let folder = base.join("App");
        let wish = |menu, desktop| Wish { folder: folder.clone(), menu, desktop, clipping: false };
        let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap_or_default();
        let entry = |name: &str| shell::user_text(&places.key, name).unwrap_or_default();
        let link = |place: &std::path::Path| place.join("Caliburn Account Manager.lnk");
        let steps = Mutex::new(vec![]);
        setup::install(&package, &wish(true, true), &places, &|share| lock(&steps).push(share)).unwrap();
        check("writes the program and the other files", fs::read(folder.join(PROGRAM)).unwrap() == own && read("LICENSE") == "free" && read(r"Licenses\CefSharp.txt") == "other" && !folder.join(format!("{PROGRAM}.new")).exists());
        check("the bar only goes up and gets to the end", lock(&steps).is_sorted() && lock(&steps).last() == Some(&1.0) && lock(&steps).len() > 5);
        let target = |place: &std::path::Path| shell::shortcut_target(&link(place)).unwrap();
        check("both shortcuts start it", target(&places.menu) == folder.join(PROGRAM) && target(&places.desktop) == folder.join(PROGRAM));
        let uninstaller = |link: &std::path::Path| shell::read_shortcut(link).is_ok_and(|(program, arguments)| program == folder.join(PROGRAM) && arguments == "--uninstall");
        let (in_folder, in_menu) = (folder.join("Uninstall.lnk"), places.menu.join("Uninstall Caliburn Account Manager.lnk"));
        check("an uninstaller is in the folder and in the start menu", uninstaller(&in_folder) && uninstaller(&in_menu));
        check("Windows lists it with its version and how to remove it", entry("DisplayVersion") == updater::version() && entry("InstallLocation") == folder.to_string_lossy() && entry("UninstallString") == format!("\"{}\" --uninstall", folder.join(PROGRAM).display()) && shell::user_number(&places.key, "NoModify") == Some(1) && shell::user_number(&places.key, "EstimatedSize") == Some(2930));
        check("the next installer finds the folder", setup::installed(&places) == Some(folder.clone()) && setup::usual_folder(&places) == folder && setup::own_folder(&folder) == folder);

        // Again, with saved data and other wishes
        fs::write(folder.join("AccountData.json"), "mine").unwrap();
        fs::write(folder.join("LICENSE"), "old").unwrap();
        check("writes the themes", read(r"Themes\Makima\theme.ini") == colors("Makima") && read(r"Themes\Juuzou\theme.ini") == colors("Juuzou"));
        fs::write(folder.join(r"Themes\Makima\theme.ini"), "Accent=FF0000").unwrap();
        setup::install(&package, &wish(true, false), &places, &|_| {}).unwrap();
        check("a changed theme stays as it is", read(r"Themes\Makima\theme.ini") == "Accent=FF0000");
        check("installing again updates and keeps the accounts", read("LICENSE") == "free" && read("AccountData.json") == "mine");
        check("a shortcut that is not wanted any more goes", link(&places.menu).is_file() && !link(&places.desktop).exists());
        shell::shortcut(&link(&places.desktop), &base.join("Other").join(PROGRAM), "", "x").unwrap();
        setup::install(&package, &wish(true, false), &places, &|_| {}).unwrap();
        check("the shortcut of another copy stays", link(&places.desktop).is_file());

        setup::install(&package, &wish(false, false), &places, &|_| {}).unwrap();
        check("without the start menu only the one in the folder stays", uninstaller(&in_folder) && !in_menu.exists());
        setup::install(&package, &wish(true, false), &places, &|_| {}).unwrap();

        // The app updated itself, and the old installer made no uninstallers
        for link in [&in_folder, &in_menu] { fs::remove_file(link).unwrap() }
        shell::set_user_text(&places.key, "DisplayVersion", Some("4.0.0")).unwrap();
        setup::refresh(&places, &base).unwrap();
        check("another copy does not touch the entry", entry("DisplayVersion") == "4.0.0");
        setup::refresh(&places, &folder).unwrap();
        check("after an update Windows lists the new version", entry("DisplayVersion") == updater::version());
        check("and has the uninstallers", uninstaller(&in_folder) && uninstaller(&in_menu));
        fs::remove_file(&in_menu).unwrap();
        setup::refresh(&places, &folder).unwrap();
        check("one that was deleted by hand stays deleted", !in_menu.exists());
        shell::shortcut(&in_menu, &folder.join(PROGRAM), "--uninstall", "x").unwrap();

        // What must not work
        let mut broken = made.clone();
        broken[1000] ^= 1;
        fs::write(&file, &broken).unwrap();
        refused("refuses a damaged installer", "damaged", setup::install(&setup::package(&file).unwrap(), &wish(true, true), &places, &|_| {}));
        fs::write(&file, setup::pack(&own, &zip(&[("../outside.txt", "x")]))).unwrap();
        check("refuses paths that lead outside", setup::install(&setup::package(&file).unwrap(), &wish(true, true), &places, &|_| {}).is_err() && !base.join("outside.txt").exists());
        fs::write(&file, &made).unwrap();
        let used = fs::OpenOptions::new().read(true).open(folder.join(PROGRAM)).unwrap();
        {
            use std::os::windows::fs::OpenOptionsExt;
            let _held = fs::OpenOptions::new().read(true).share_mode(1).open(folder.join("LICENSE")).unwrap();
            check("a file in use stops it, and nothing is left behind", setup::install(&package, &wish(true, true), &places, &|_| {}).is_err() && read("LICENSE") == "free" && !folder.join("LICENSE.new").exists());
        }
        drop(used);
        let open = program::alone(&format!("CaliburnTestApp{}", std::process::id()), "nothing").unwrap();
        refused("waits until the app is closed", "Close it first", setup::install(&package, &wish(true, true), &places, &|_| {}));
        refused("removing too", "Close it first", setup::remove(&folder, true, false, &places, &|_| {}));
        drop(open);
        check("a refused removal deletes nothing", folder.join(PROGRAM).is_file() && read("AccountData.json") == "mine");
        refused("removes nothing from another folder", "not found", setup::remove(&base, true, false, &places, &|_| {}));

        // Removing, first without the accounts
        fs::create_dir_all(folder.join("Tools")).unwrap();
        for name in ["RAMSettings.ini", "AccountData.json.bak", "holiday.png", r"Tools\handle64.exe"] { fs::write(folder.join(name), name).unwrap() }
        fs::create_dir_all(folder.join("GameData").join("Photos")).unwrap();
        fs::write(folder.join("GameData").join("Photos").join("a.png"), "a").unwrap();
        fs::create_dir_all(folder.join("Themes").join("Red")).unwrap();
        fs::write(folder.join("Themes").join("Red").join("theme.ini"), "Accent=FF0000").unwrap();
        shell::set_user_text(startup_key(), "Caliburn Account Manager", Some(&format!("\"{}\"", base.join("Other").join(PROGRAM).display()))).unwrap();
        let gone = setup::remove(&folder, false, false, &places, &|_| {}).unwrap();
        check("removing keeps the accounts and settings", !gone && !folder.join(PROGRAM).exists() && !folder.join("LICENSE").exists() && !folder.join("Licenses").exists() && read("AccountData.json") == "mine" && read("RAMSettings.ini") != "" && folder.join(r"GameData\Photos\a.png").is_file() && folder.join(r"Themes\Red\theme.ini").is_file());
        check("themes that came with it go, changed ones stay", !folder.join(r"Themes\Juuzou").exists() && read(r"Themes\Makima\theme.ini") == "Accent=FF0000");
        check("the shortcut and the entry in Windows are gone", !link(&places.menu).exists() && link(&places.desktop).is_file() && !in_menu.exists() && !in_folder.exists() && setup::installed(&places).is_none() && entry("DisplayName").is_empty());
        check("another copy still starts with Windows", engine::runs_at_startup());

        // Installed again it finds the accounts. Then with everything.
        setup::install(&package, &wish(false, false), &places, &|_| {}).unwrap();
        check("installed again the accounts are back", read("AccountData.json") == "mine");
        shell::set_user_text(startup_key(), "Caliburn Account Manager", Some(&format!("\"{}\"", folder.join(PROGRAM).display()))).unwrap();
        let gone = setup::remove(&folder, true, false, &places, &|_| {}).unwrap();
        let left: Vec<_> = fs::read_dir(&folder).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
        check_with("with everything only files of somebody else stay", !gone && left == ["holiday.png"], format!("{left:?}"));
        check("it does not start with Windows any more", !engine::runs_at_startup());
        fs::remove_file(folder.join("holiday.png")).unwrap();
        setup::install(&package, &wish(false, false), &places, &|_| {}).unwrap();
        check("an empty folder goes too", setup::remove(&folder, true, false, &places, &|_| {}).unwrap() && !folder.exists());
        shell::delete_user_key(startup_key()).ok();

        // The clip recorder, which is a choice
        let recorder = folder.join(addons::FOLDER).join("Clipping");
        let with = |clipping| Wish { folder: folder.clone(), menu: false, desktop: false, clipping };
        check("the installer knows that it has the recorder", package.clipping());
        setup::install(&package, &with(false), &places, &|_| {}).unwrap();
        check("without the choice nothing of it is installed", !folder.join(addons::FOLDER).exists() && !setup::has_clipping(&folder));
        setup::install(&package, &with(true), &places, &|_| {}).unwrap();
        check("with it, it is", setup::has_clipping(&folder) && addons::FILES.iter().all(|name| recorder.join(name).is_file()) && fs::read_dir(&recorder).unwrap().count() == 3);
        setup::install(&package, &with(false), &places, &|_| {}).unwrap();
        check("installing again without it removes it", !folder.join(addons::FOLDER).exists() && folder.join(PROGRAM).is_file());
        setup::install(&package, &with(true), &places, &|_| {}).unwrap();
        fs::create_dir_all(folder.join(addons::FOLDER).join("New")).unwrap();
        fs::write(folder.join(addons::FOLDER).join("New").join("Caliburn-Clipping.exe"), "half").unwrap();
        fs::write(folder.join("AccountData.json"), "mine").unwrap();
        fs::create_dir_all(&places.clips).unwrap();
        let clips = ["Blox Fruits 2027-01-01 18-13-00.mp4", "Blox Fruits 2027-01-01 18-13-00 (2).mp4"];
        let others = ["my best clip.mp4", "Blox Fruits 2027-01-01 18-13-00.png", "holiday 2027-01-01.mp4"];
        for name in clips.iter().chain(&others) { fs::write(places.clips.join(name), "video").unwrap() }
        let there = |name: &&str| places.clips.join(name).is_file();
        fs::write(places.clips.join("Blox Fruits 2027-01-01 18-20-00.unfinished"), "x").unwrap();
        check("only clips count as clips", clips::made(&places.clips, &folder.join("Clips.json")).len() == 2 && clips::made(&places.clips, &folder.join("Clips.json")).iter().all(|clip| clip.1 == 5));
        {
            // It still saves its last clip.
            use std::os::windows::fs::OpenOptionsExt;
            let held = fs::OpenOptions::new().read(true).share_mode(1).open(recorder.join("Caliburn-Clipping.exe")).unwrap();
            let done = std::thread::spawn(move || { std::thread::sleep(Duration::from_secs(4)); drop(held) });
            setup::remove(&folder, false, false, &places, &|_| {}).unwrap();
            done.join().unwrap();
        }
        check("what is left of a clip that never got finished goes too", !places.clips.join("Blox Fruits 2027-01-01 18-20-00.unfinished").exists());
        check("the recorder always goes with the app, also a half loaded one", !folder.join(addons::FOLDER).exists() && read("AccountData.json") == "mine");
        check("the clips stay when nobody asked", clips.iter().all(there) && others.iter().all(there));
        setup::install(&package, &with(true), &places, &|_| {}).unwrap();
        check("with accounts and clips everything goes", setup::remove(&folder, true, true, &places, &|_| {}).unwrap() && !folder.exists() && !clips.iter().any(there));
        check("but no other videos", others.iter().all(there));
        for name in others { fs::remove_file(places.clips.join(name)).unwrap() }
        setup::install(&package, &with(false), &places, &|_| {}).unwrap();
        fs::write(places.clips.join(clips[0]), "video").unwrap();
        fs::write(folder.join("AccountData.json"), "mine").unwrap();
        setup::remove(&folder, false, true, &places, &|_| {}).unwrap();
        check("only the clips go when only they are chosen, with their empty folder", !places.clips.exists() && read("AccountData.json") == "mine");
        let real = paths::real_clips();
        check("clips are saved with the videos and not in the folder of the app", real.is_absolute() && real.ends_with("Caliburn Clips") && !real.starts_with(paths::app()) && real.parent().is_some_and(|videos| videos.components().count() > 1));
        fs::write(&file, setup::pack(&own, &zip(&[("LICENSE", "free")]))).unwrap();
        check("an installer without it says so", !setup::package(&file).unwrap().clipping());

        // Everything the app saves is on the list of what goes. Clips are with the videos, only checks have them here.
        let sources = concat!(include_str!("paths.rs"), include_str!("../main.rs"));
        let saved: Vec<_> = regex!(r#"inside\("([^"]+)"\)"#).captures_iter(sources).map(|found| found[1].to_owned()).collect();
        let kept: Vec<_> = saved.iter().filter(|name| *name != "Clips" && !setup::is_saved(name)).collect();
        check_with("deletes everything the app saves", saved.len() > 15 && kept.is_empty(), format!("{kept:?} of {}", saved.len()));

        // From the app itself
        let (begun, left) = (started().len(), events("exit").len());
        call("uninstall", &json!({})).unwrap();
        let start = started().last().unwrap().clone();
        check_with("the app starts a copy that waits for it, and closes", started().len() == begun + 1 && start.contains("Uninstall.exe --uninstall \"") && start.ends_with(&format!("\" {} back", std::process::id())) && events("exit").len() == left + 1, start);
        setup::clean();
    }

    // More than the .NET version checked

    /// Every request with its name, its arguments and the shape of its answer.
    pub fn requests() {
        // Nothing may be missing. This is the list of names in Bridge.cs.
        const NAMES: &str = "answer start.settings start.accounts start.ready settings.set settings.prompts settings.startup settings.folder settings.log settings.clientFile theme.save theme.reset theme.import themes.list themes.look themes.create themes.folder update.check update.install uninstall link link.roblox \
            accounts.unlock accounts.startOver accounts.useBackup accounts.protect accounts.import accounts.addCookies accounts.edit accounts.remove accounts.move accounts.renameGroup accounts.sort accounts.clearSaved accounts.check accounts.presence \
            accounts.fields accounts.setField accounts.dump accounts.copy copy faces browsers browsers.pick browsers.stop browsers.reinstall browsers.manual browsers.manualLink login login.again login.bulk login.stop login.custom browse \
            launch launch.cancel launch.app players players.windows players.closeAll store.times store.resetTime timer.set timer.stop multi.fix version version.set control.sources control.join watcher.logs watcher.handle places.search places.universe places.inside places.forget \
            favorites.add favorites.rename favorites.check favorites.remove servers.list servers.find servers.stop servers.regions store.set store.photo me.info me.privacy me.setPrivacy me.pin me.password me.email me.displayName me.signOutOthers \
            me.friend me.block me.unblockAll me.enterCode me.confirmCode clipboard.code outfits outfits.get avatar.get avatar.wear avatar.buy log
            instances instances.do instances.grid instances.follow instances.sync instances.join afk.now discord.set discord.test discord.report accounts.window accounts.undoRemove me.private me.setPrivate \
            accounts.addGroup accounts.saveTag accounts.deleteTag accounts.tag history history.clear friends.list friends.requests friends.accept friends.decline friends.remove friends.faces inventory inventory.pictures \
            addons.install addons.uninstall clips.picking clips.folder clips.open clips.list clips.show clips.rename clips.delete clips.programs clips.browse backup.save backup.pick backup.restore proxies.list proxies.find proxies.check proxies.stop proxies.close proxies.save proxies.add proxies.remove proxies.copy cleanup.look cleanup.run";
        // These open a dialog or are asked with real arguments elsewhere.
        const DIALOGS: [&str; 7] = ["clips.browse", "uninstall", "settings.clientFile", "theme.import", "accounts.import", "backup.save", "backup.pick"];

        let accounts = fresh(&["One", "Two"]);
        let ok = |op: &str, args: Value| call(op, &args).unwrap_or_else(|error| { check_with(op, false, format!("refused: {error}")); Value::Null });
        let keys = |value: &Value| value.as_object().map(|value| value.keys().map(String::as_str).collect::<Vec<_>>().join(" ")).unwrap_or_default();

        // A login would open a real window on the Roblox site, so that one is only looked up. The others stop at their missing arguments.
        let handled = |name: &str| if name == "login" { include_str!("bridge.rs").contains("\"login\" => {") } else { !call(name, &json!({})).is_err_and(|error| error.starts_with("Unknown request: ")) };
        for name in ["login.again", "login.bulk", "login.custom", "browse"] { check_with(&format!("{name} opens nothing without its arguments"), call(name, &json!({})).is_err(), "it went on") }
        let missing: Vec<_> = NAMES.split_whitespace().filter(|name| !DIALOGS.contains(name) && !handled(name)).collect();
        check_with("every request is known", missing.is_empty(), missing.join(" "));
        let source: String = fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ui")).unwrap().map(|file| file.unwrap().path()).filter(|file| !file.ends_with("demo.rs")).map(|file| fs::read_to_string(file).unwrap()).collect();
        let used: Vec<_> = regex!(r#"\.(?:ask|call|call_ok|tell|form_call)\("([a-zA-Z.]+)""#).captures_iter(&source).map(|found| found.get(1).unwrap().as_str().to_owned()).filter(|name| !NAMES.split_whitespace().any(|known| known == name)).collect();
        check_with("and the window uses no other", used.is_empty() && source.contains("\"instances.grid\""), used.join(" "));
        check("others are not", call("nothing", &Value::Null) == Err("Unknown request: nothing".into()));
        end_players();
        fresh(&["One", "Two"]);
        drop(accounts);

        let start = ok("start.settings", json!({}));
        check_with("start.settings", keys(&start) == "version addons updated data settings theme pack places games gamesBroken startup multi" && start["version"] == updater::version() && start["settings"]["General"]["AccountJoinDelay"] == "0" && keys(&start["multi"]) == "active blocker" && keys(&start["places"]) == "recent favorites checking", keys(&start));
        accounts::save_now();
        let door = ok("start.accounts", json!({}));
        check_with("start.accounts", keys(&door) == "state problem backup password accounts groups tags" && door["state"] == "ready" && door["accounts"].items().len() == 2, &door);
        check_with("what the window sees of an account", keys(&door["accounts"][0]) == "id user alias desc group fav used aging state expired launching presence unsynced hasPassword savedPlace savedJob keepCookie limit fps noAfk noClips rejoin tags startAway minimize random", &door["accounts"][0]);

        ok("settings.set", json!({ "section": "General", "name": "HideUsernames", "value": true }));
        check("a switch can be sent as true", settings::on("General", "HideUsernames"));
        check("unknown settings are refused", call("settings.set", &json!({ "section": "General", "name": "Nope", "value": "1" })) == Err("Unknown setting".into()));
        ok("theme.save", json!({ "FormsBG": "#ABCDEF" }));
        check("theme.reset", theme::load(None).unwrap()["FormsBG"] == "#ABCDEF" && ok("theme.reset", json!({}))["FormsBG"] == "#120C14");

        lock(&STARTED).clear();
        ok("link", json!({ "name": "project" }));
        ok("link.roblox", json!({ "id": "5", "kind": "user" }));
        ok("settings.folder", json!({}));
        ok("accounts.dump", json!({ "ids": ["100"] }));
        check_with("opens links, folders and files", started()[..2] == [updater::PROJECT.to_string(), "https://www.roblox.com/users/5/profile".into()] && started()[3].ends_with("One.txt") && fs::read_to_string(&started()[3]).unwrap().starts_with("Username: One\r\nUserId: 100\r\nRobux: 100"), started().join("\n"));

        ok("accounts.setField", json!({ "id": "100", "name": "b", "value": "2" }));
        ok("accounts.setField", json!({ "id": "100", "name": "A", "value": "1" }));
        check("accounts.fields", ok("accounts.fields", json!({ "id": "100" })) == json!([{ "name": "A", "value": "1" }, { "name": "b", "value": "2" }]));

        let copied = || shell::paste().unwrap();
        check("copies names and passwords", ok("accounts.copy", json!({ "ids": ["100", "101"], "what": "combo" })) == 2 && copied() == "One:Password1\r\nTwo:Password1");
        check("cookies need developer mode", call("accounts.copy", &json!({ "ids": ["100"], "what": "token" })) == Err("Turn on developer mode first".into()));
        set("Developer", "DevMode", "true");
        ok("accounts.copy", json!({ "ids": ["100"], "what": "playerLink", "place": "1818" }));
        check("copies a launch link", copied().starts_with("roblox-player:1+launchmode:play+gameinfo:TICKET100+") && copied().contains("placeId%3D1818"));
        ok("copy", json!({ "text": " ab12c3 " }));
        check("finds a code in the clipboard", ok("clipboard.code", json!({})) == "AB12C3");
        check("nothing to copy", call("copy", &json!({})) == Err("There is nothing to copy".into()));

        let faces = ok("faces", json!({}));
        check_with("faces", faces["100"] == "https://tr.rbxcdn.com/face100" && faces["101"] == "https://tr.rbxcdn.com/face101", &faces);
        check("me.info", ok("me.info", json!({ "id": "100" })) == json!({ "robux": 100, "pin": false }));
        check("me.privacy", ok("me.privacy", json!({ "id": "100" })) == json!({ "value": "NoOne", "options": ["All", "FriendsAndFollowers", "Friends", "NoOne"] }));
        check("me.friend", ok("me.friend", json!({ "ids": ["100", "101"], "user": "Two" })) == json!({ "sent": 1, "problem": "Two: Two: You can't add yourself (400)" }));
        check("me.enterCode", ok("me.enterCode", json!({ "id": "100", "code": " abc123" })) == json!({ "device": "Pretend PC", "location": "Nowhere" }));
        let missing = ok("avatar.wear", json!({ "ids": ["100"], "outfit": "11" }));
        check_with("avatar.wear", missing[0]["id"] == "100" && keys(&missing[0]["item"]) == "id name price icon", &missing);
        check("outfits", ok("outfits", json!({ "user": "Two" }))[0] == json!({ "id": "11", "name": "First", "icon": null }));

        let place = places::get(1818).unwrap().unwrap().view();
        check_with("what is known about a game", keys(&place) == "placeId universeId name icon creator playing likes server id state looked code game twin" && place["icon"] == "https://tr.rbxcdn.com/game1818", &place);
        check("places.universe", ok("places.universe", json!({ "place": "1818" })) == "2818");
        let favorite = ok("favorites.add", json!({ "place": "1818", "job": "VIP:abc", "name": "Mine" }));
        check_with("favorites.add", favorite["server"] == "VIP:abc" && favorite["name"] == "Mine" && favorite["game"] == "Thing 1818", &favorite);
        check("favorites.check", keys(&ok("favorites.check", json!({ "ids": [favorite["id"]], "again": true }))) == "looked failed problem");
        forget_events();
        check("servers.list", ok("servers.list", json!({ "place": "1818", "id": "100" })) == json!({ "count": 61, "stopped": false }));
        check_with("what the window sees of a server", keys(&events("servers")[0]["add"][0]) == "id type region name playing maxPlayers ping fps job", &events("servers")[0]["add"][0]);
        check("servers.find", ok("servers.find", json!({ "place": "1818", "user": "One" }))["id"] == server(33));

        let photo = ok("store.photo", json!({ "data": PIXEL }));
        ok("store.set", json!({ "account": "100", "games": [{ "id": "g", "name": "Game", "slots": [{ "id": "s", "name": "1", "photos": [photo] }] }] }));
        check("store.set", game_store::view() == json!({ "100": [{ "id": "g", "name": "Game", "place": null, "note": null, "icon": null, "slots": [{ "id": "s", "name": "1", "note": null, "photos": [photo] }] }] }));
        check("a broken picture is refused", call("store.photo", &json!({ "data": "???" })) == Err("This picture could not be read".into()));

        ok("accounts.edit", json!({ "ids": ["100"], "values": { "savedPlace": "1818" } }));
        check("a launch needs a place", call("launch", &json!({ "ids": ["100", "101"] })) == Err("Enter a Place ID".into()));
        lock(&STARTED).clear();
        let result = ok("launch", json!({ "ids": ["100"] }));
        check_with("launch uses the saved game", result == json!({ "started": 1, "failed": [], "stopped": false }) && unescape(&started()[0]).contains("placeId=1818"), &result);
        ok("launch", json!({ "ids": ["101"], "place": "1819" }));
        check("remembers the last game", until(|| places::view()["recent"][0]["placeId"] == 1819));
        until(|| players::all().len() == 2);
        check("players count and close", ok("players", json!({ "ids": [], "do": "count" })) == 2 && ok("players", json!({ "ids": ["100"], "do": "close" })) == 1);
        check("players.closeAll", keys(&ok("players.closeAll", json!({}))) == "windows left still" && call("players", &json!({ "do": "count" })) == Err("Roblox is not running".into()));
        ok("version.set", json!({ "version": "" }));
        check("version", ok("version", json!({})) == "version-pretend");
        ok("version.set", json!({ "version": "version-x" }));
        check("version.set", ok("version", json!({})) == "version-x");

        check("full links only", call("login.custom", &json!({ "url": "roblox.com" })) == Err("Enter a full link, starting with https://".into()));
        check("group links", call("browse", &json!({ "ids": ["100"], "group": "x" })) == Err("Enter a group link or its ID".into()));
        check("logins need a name and a password", call("login.bulk", &json!({ "text": "nobody" })) == Err("Enter one login per line, as User:Password".into()));

        let folder = pretend::folder().join("another");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("AccountData.json"), r#"[{"UserID":9,"Username":"Plain","SecurityToken":"x"}]"#).unwrap();
        let result = ok("accounts.import", json!({ "folder": folder.to_string_lossy() }));
        check_with("accounts.import", result["result"] == json!({ "added": 1, "updated": 0, "games": 0 }), &result);

        // A crash inside a request is an answer too.
        http::answer_with(|_| panic!("broken on purpose"));
        check("a crash is told in general words", call("places.universe", &json!({ "place": "77" })) == Err("Something went wrong. Details are in log.txt".into()) && fs::read_to_string(paths::log()).unwrap().contains("[ERROR] places.universe: broken on purpose"));
        let told = lock(&EVENTS).iter().map(|event| event.1.to_string()).collect::<String>();
        check("no event holds a cookie, a ticket or a password", !told.contains("WARNING") && !told.contains("TICKET") && !told.contains("Password1"));
    }

    pub fn pictures_and_photos() {
        fresh(&["One"]);
        game_store::load().unwrap();
        let picture = pictures::load("https://tr.rbxcdn.com/30DAY-Avatar/150/150/Png").unwrap();
        check("loads a picture from Roblox", image::load_from_memory(&picture).is_ok_and(|picture| picture.width() == 96));

        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        http::answer_with(move |_| { count.fetch_add(1, Ordering::Relaxed); Ok(http::Answer { status: 200, headers: vec![], body: vec![1; 9 * 1024 * 1024] }) });
        for _ in 0..3 { pictures::load("https://t0.rbxcdn.com/a").unwrap(); }
        check("asks once for the same picture", asked.load(Ordering::Relaxed) == 1);
        for name in ["b", "c", "d"] { pictures::load(&format!("https://t0.rbxcdn.com/{name}")).unwrap(); }
        pictures::load("https://t0.rbxcdn.com/a").unwrap();
        check("lets go of old ones when they take too much room", asked.load(Ordering::Relaxed) == 5);

        let before = asked.load(Ordering::Relaxed);
        let bad = ["http://tr.rbxcdn.com/x", "https://rbxcdn.com.example.com/x", "https://notrbxcdn.com/x", "https://example.com/tr.rbxcdn.com", "https://tr.rbxcdn.com@example.com/x", "https://a:b@tr.rbxcdn.com/x", "file:///C:/x.png", "C:\\x.png", ""];
        check("refuses every other address", bad.iter().all(|url| matches!(pictures::load(url), Err(Fail::Problem(_)))) && asked.load(Ordering::Relaxed) == before);

        let name = game_store::add_photo(&pixel()).unwrap();
        check("reads a stored photo", pictures::load(&format!("photos.example/{name}")).unwrap() == pixel() && pictures::load(&format!("https://photos.example/{name}")).unwrap() == pixel());
        accounts::save_now();
        fs::write(paths::games().join("secret.png"), "x").unwrap();
        let bad = ["../secret.png", "..\\secret.png", "..%2Fsecret.png", "../../AccountData.json", "C:\\Windows\\win.ini", "secret.png:x", "", ".", "..", "missing.png"];
        check("a photo name can't leave the folder", bad.iter().all(|name| pictures::load(&format!("photos.example/{name}")).is_err()));
        let old = paths::photos().join("old.png");
        fs::write(&old, "x").unwrap();
        game_store::set("100", &json!([{ "id": "g", "name": "Game", "slots": [] }])).unwrap();
        game_store::finish();
        check("a new photo without a slot stays for a day", old.exists() && pictures::photo(&name).is_some());
    }

    /// A small web server on this computer, for the part that talks to the network.
    fn serve(answer: impl Fn(&str) -> Vec<u8> + Send + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (address, seen) = (format!("http://{}", listener.local_addr().unwrap()), Arc::new(Mutex::new(vec![])));
        let log = seen.clone();

        std::thread::spawn(move || for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = vec![0; 16 * 1024];
            let mut size = 0;
            loop {
                let count = stream.read(&mut request[size..]).unwrap_or(0);
                size += count;
                let text = String::from_utf8_lossy(&request[..size]).into_owned();
                let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| body.len() >= regex!(r"(?i)content-length: (\d+)").captures(head).map_or(0, |length| length[1].parse().unwrap()));
                if whole || count == 0 { lock(&log).push(text.clone()); let _ = stream.write_all(&answer(text.split(' ').nth(1).unwrap_or_default())); break }
            }
        });

        (address, seen)
    }

    pub fn network() {
        let long = vec![7u8; 700_000];
        let body = long.clone();
        let (address, seen) = serve(move |path| {
            let head = |status: &str, more: &str, body: &[u8]| [format!("HTTP/1.1 {status}\r\nConnection: close\r\n{more}\r\n").as_bytes(), body].concat();
            match path {
                "/moved" => head("302 Found", "Location: /file\r\nContent-Length: 0\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2; path=/\r\n", b""),
                "/file" => head("200 OK", &format!("Content-Length: {}\r\n", body.len()), &body),
                "/short" => head("200 OK", &format!("Content-Length: {}\r\n", body.len()), &body[..1000]),
                "/slow" => { pause(3000); head("200 OK", "Content-Length: 2\r\n", b"ok") }
                "/post" => head("403 Forbidden", "x-csrf-token: T\r\nContent-Length: 15\r\n", br#"{"errors":[{}]}"#),
                _ => head("404 Not Found", "Content-Length: 0\r\n", b""),
            }
        });
        http::answer_with(http::network);

        let moved = http::Ask::get(format!("{address}/moved")).send().unwrap();
        check_with("does not follow redirects by itself", moved.status == 302 && moved.header("location") == "/file" && moved.cookie("b") == "2", moved.status);
        let sent = lock(&seen)[0].to_lowercase();
        check_with("looks like a browser", sent.contains("user-agent: mozilla/5.0 (windows nt 10.0; win64; x64)") && sent.contains("accept: application/json, text/plain, */*"), &sent);
        lock(&seen).clear();
        let post = http::Ask::post(format!("{address}/post")).form(&[("a", "1 &ü"), ("b", "")]).send().unwrap();
        let sent = lock(&seen).clone();
        check_with("sends forms, and again with the token", post.status == 403 && sent.len() == 2 && sent[0].ends_with("a=1+%26%C3%BC&b=") && sent[0].contains("application/x-www-form-urlencoded") && sent[1].to_lowercase().contains("x-csrf-token: t"), sent.join("\n"));
        check("explains a status without a message", post.reason() == "Roblox answered 403");
        let gone = http::Ask::get("http://127.0.0.1:9/").send().unwrap();
        check("nobody there means offline", gone.offline() && gone.reason() == "No connection to Roblox");

        let stop = Stop::default();
        let (other, watch) = (stop.clone(), Instant::now());
        std::thread::spawn(move || { pause(300); other.stop() });
        let stopped = http::Ask::get(format!("{address}/slow")).stop(&stop).send();
        check("a request can be given up", matches!(stopped, Err(Fail::Cancelled)) && watch.elapsed().as_millis() < 1500);

        // Downloads use the network again here.
        http::download_from_network();
        let file = pretend::folder().join("download");
        let share = Mutex::new(0.0);
        let load = |path: &str, stop: bool| http::download(&format!("{address}{path}"), &file, &|now| *lock(&share) = now, &AtomicBool::new(stop));
        load("/moved", false).unwrap();
        check("downloads follow redirects and tell how far they are", fs::read(&file).unwrap() == long && *lock(&share) == 1.0);
        check_with("notices a download that ends early", load("/short", false).is_err(), "it was accepted");
        check("notices a missing file", load("/nothing", false).is_err_and(|error| error.to_string().contains("404")));
        check("a download can be stopped", matches!(load("/file", true), Err(Fail::Cancelled)));

        let follow = |to: &str| http::follow("https://www.roblox.com/games/5?x=1", to).unwrap_or_default();
        check("joins addresses", follow("/a?b") == "https://www.roblox.com/a?b" && follow("//x.com/") == "https://x.com/" && follow("http://y.com") == "http://y.com" && follow("6") == "https://www.roblox.com/games/6" && follow("").is_empty());
    }

    /// Small rules of the files, and the order things are written in.
    pub fn formats() {
        let read = |text: &str| Moment::read(text).unwrap();
        check("times keep their form", ["2026-01-02T03:04:05", "0001-01-01T00:00:00", "2026-05-06T07:08:09.1234567", "2026-05-06T07:08:09Z"].iter().all(|text| read(text).write() == *text));
        let now = Moment::now();
        check_with("a time with its zone survives", read(&now.write()) == now && now.write().len() > 25, now.write());
        check("a time from another zone is the same moment", read("2026-01-01T00:00:00+05:00").millis() == read("2025-12-31T19:00:00Z").millis());

        let ini = ini::Ini::read("; note\r\n[RBX Alt Manager]\r\n=A==1=2\r\nB=\r\n[General]\r\n x = y \r\nNoValue\r\n");
        check("reads odd settings files", ini.find("Roblox Account Manager", "A") == Some("1=2") && ini.find("Roblox Account Manager", "B").is_none() && ini.find("General", "x") == Some("y"));

        fs::write(paths::settings(), "\u{FEFF}[General]\r\nUseCefSharpBrowser=true\r\nCustom=1\r\n[Other]\r\na=b\r\n").unwrap();
        settings::load().unwrap();
        set("General", "Theme", "x");
        set("General", "HideUsernames", "true\r\n[x]");
        let text = fs::read_to_string(paths::settings()).unwrap();
        check_with("keeps what it does not know in the settings", settings::get("General", "Browser") == "cefsharp" && text.contains("Custom=1\r\n") && text.contains("[Other]\r\na=b\r\n") && !text.contains("\r\n[x]"), &text);
        check("numbers fall back to the usual value", { set("General", "MaxRecentGames", "abc"); settings::number("General", "MaxRecentGames", 0.0, 100.0) == 8.0 } && { set("General", "MaxRecentGames", "500"); settings::number("General", "MaxRecentGames", 0.0, 100.0) == 100.0 });

        fresh(&["One"]);
        one("100").edit(|data| data.fields.insert("Odd".into(), json!("ü\"\\")));
        accounts::save_now();
        let saved: Value = serde_json::from_str(&saved_text()).unwrap();
        let names: Vec<_> = saved[0].as_object().unwrap().keys().cloned().collect();
        check_with("writes the names of the original", names == ["Valid", "SecurityToken", "Username", "LastUse", "Alias", "Description", "Password", "Group", "UserID", "Fields", "LastAttemptedRefresh", "BrowserTrackerID"], names.join(" "));

        fs::write(paths::no_encryption(), "").unwrap();
        accounts::save_now();
        check("saves plain text only with the file for it", fs::read_to_string(paths::accounts()).unwrap().starts_with("[{\"Valid\":true"));
        accounts::load();
        check("and opens it", accounts::status() == State::Ready && one("100").field("Odd") == "ü\"\\");
        fs::remove_file(paths::no_encryption()).unwrap();

        // The backup is at most 8 hours old.
        let backup = paths::with(&paths::accounts(), ".backup");
        fs::write(&backup, "old").unwrap();
        accounts::save_now();
        let kept = fs::read_to_string(&backup).unwrap() == "old";
        fs::File::options().write(true).open(&backup).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(9 * 3600)).unwrap();
        accounts::save_now();
        check("replaces a backup after 8 hours", kept && fs::read(&backup).unwrap() != b"old");

        let arguments = |text: &str| program::Arguments::read(&text.split(' ').map(String::from).collect::<Vec<_>>());
        check("reads the arguments of the program", arguments("--data C:\\x --updated") == program::Arguments { data: Some("C:\\x".into()), updated: true, replace: None } && arguments("--replace a 5 b").replace == Some(("a".into(), 5, "b".into())));

        let folder = pretend::folder().join("own");
        fs::create_dir_all(&folder).unwrap();
        for name in ["a.exe", "b.dll", "readme.md"] { fs::write(folder.join(name), "").unwrap() }
        let alone = program::own_folder(&folder, &folder);
        fs::write(folder.join("holiday.jpg"), "").unwrap();
        check("notices a folder with other files", alone && !program::own_folder(&folder, &folder) && program::own_folder(&folder, &pretend::folder()));
        check("only repairs an autostart entry that starts nothing", engine::starts_nothing("\"C:\\missing\\x.exe\"") && !engine::starts_nothing(&format!("\"{}\"", std::env::current_exe().unwrap().display())));
        // What Windows shows in the details of the exe
        let details = include_bytes!("../../assets/app.res");
        let fixed = details.windows(4).position(|four| four == 0xFEEF_04BDu32.to_le_bytes()).unwrap();
        let part = |at: usize| u16::from_le_bytes([details[fixed + at], details[fixed + at + 1]]);
        let version = env!("CARGO_PKG_VERSION");
        let wide: Vec<u8> = version.encode_utf16().flat_map(u16::to_le_bytes).collect();
        check_with("the exe says its version", format!("{}.{}.{}", part(10), part(8), part(14)) == version && details.windows(wide.len()).filter(|part| **part == *wide).count() == 2, version);
        let hidden = |text: &str| secrets::hide(text);
        check_with("hides the codes of private servers", hidden("https://www.roblox.com/games/5/x?privateServerLinkCode=1234567&a=b") == "https://www.roblox.com/games/5/x?privateServerLinkCode=[hidden]&a=b" && hidden("roblox-player:1+placelauncherurl:https%3A%2F%2Fx%3Frequest%3DRequestPrivateGame%26accessCode%3Dabc-1%26linkCode%3D77") == "roblox-player:1+placelauncherurl:https%3A%2F%2Fx%3Frequest%3DRequestPrivateGame%26accessCode%3D[hidden]%26linkCode%3D[hidden]" && hidden("https://www.roblox.com/share?code=ab12&type=Server") == "https://www.roblox.com/share?code=[hidden]&type=Server", hidden("accessCode%3Dabc-1%26linkCode%3D77 ?code=ab12&type=Server"));
        check_with("hides links to a webhook", hidden("POST discord.com/api/webhooks/123/a-B_c: no") == "POST discord.com/api/webhooks/[hidden]: no" && hidden("https://discord.com/api/v10/webhooks/1/x?wait=true") == "https://discord.com/api/v10/webhooks/[hidden]?wait=true", hidden("POST discord.com/api/webhooks/123/a-B_c: no"));
        check("other lines stay as they are", hidden("GET games.roblox.com/v1/games/1818/servers: no connection, code 5, zip=1") == "GET games.roblox.com/v1/games/1818/servers: no connection, code 5, zip=1");
        check("hides secrets", !secrets::hide(&format!("{WARNING}ABCDEF gameinfo:TICKET+x linkCode=5-5")).contains("ABCDEF"));

        let answer = std::thread::spawn(|| { answer_next("yes!"); ui::ask(ui::Question { title: "T", text: "Q", ..Default::default() }) }).join().unwrap();
        let before = lock(&QUESTIONS).len();
        check("a remembered answer is not asked again", answer && ui::ask(ui::Question { title: "T", text: "Q", ..Default::default() }) && lock(&QUESTIONS).len() == before);
        settings::clear("Prompts").unwrap();
        check("until that is cleared", !ui::ask(ui::Question { title: "T", text: "Q", ..Default::default() }));
    }

    /// The window calls from many threads at once.
    pub fn at_once() {
        fresh(&["One", "Two", "Three", "Four"]);
        call("start.settings", &json!({})).unwrap();
        set("General", "EnableMultiRbx", "true");
        let calls = [
            ("accounts.edit", json!({ "ids": ["100", "101"], "values": { "alias": "x", "fav": true } })), ("accounts.move", json!({ "ids": ["103"], "target": "100" })), ("accounts.sort", json!({})), ("accounts.presence", json!({})),
            ("accounts.check", json!({ "ids": ["102"] })), ("settings.set", json!({ "section": "General", "name": "Sort", "value": "name" })), ("settings.set", json!({ "section": "General", "name": "EnableMultiRbx", "value": "true" })), ("faces", json!({})),
            ("favorites.check", json!({ "again": true })), ("servers.list", json!({ "place": "1818" })), ("store.set", json!({ "account": "100", "games": [{ "id": "g", "name": "Game" }] })),
            ("me.info", json!({ "id": "101" })), ("me.block", json!({ "id": "101", "user": "One" })), ("players.windows", json!({})), ("control.sources", json!({})), ("theme.save", json!({ "FormsBG": "#111111" })), ("log", json!({ "text": "x" })),
        ];
        let work: Vec<_> = (0..12).flat_map(|_| calls.iter()).collect();
        let watch = Instant::now();
        let wrong: Vec<_> = together(&work, |(op, args)| call(op, args).err().map(|error| format!("{op}: {error}"))).into_iter().flatten().collect();
        check_with(&format!("{} requests at once", work.len()), wrong.is_empty() && watch.elapsed().as_secs() < 30, wrong.join("\n"));
        pause(700);
        accounts::save_now();
        check("the list is whole after that", accounts::count() == 4 && serde_json::from_str::<Value>(&saved_text()).unwrap().items().len() == 4);
        finish();
        check("ends cleanly", !multi_roblox::active() && lock_is_free());
    }
}

mod by_hand {
    use super::*;

    /// The finished installer, whose file stands in CALIBURN_SETUP: installs with and without the add-on, and uninstalls. Everything happens in the folder of the test.
    pub fn real_setup() {
        use super::setup::{self, PROGRAM, Places, Wish};
        let base = pretend::folder();
        let places = Places { key: format!(r"Software\CaliburnCheck\Setup{}", std::process::id()), menu: base.join("Menu"), desktop: base.join("Desktop"), clips: base.join("Videos") };
        let package = setup::package(&PathBuf::from(std::env::var("CALIBURN_SETUP").expect("CALIBURN_SETUP is the file of the installer"))).expect("an installer");
        let folder = base.join("App");
        let recorder = folder.join("Add Ons").join("Clipping").join("Caliburn-Clipping.exe");
        let wish = |clipping| Wish { folder: folder.clone(), menu: true, desktop: true, clipping };
        setup::install(&package, &wish(false), &places, &|_| {}).unwrap();
        let size = |file: &std::path::Path| file.metadata().map_or(0, |about| about.len());
        check("installs without the add-on", size(&folder.join(PROGRAM)) > 15_000_000 && folder.join("Themes").join("Makima").join("theme.ini").is_file() && !recorder.exists());
        setup::install(&package, &wish(true), &places, &|_| {}).unwrap();
        let text = |ending: &str| fs::read_to_string(recorder.with_file_name(ending)).unwrap_or_default();
        check("with it the recorder is there, in this version", size(&recorder) > 500_000 && text("version.txt") == env!("CARGO_PKG_VERSION"));
        check("and it is signed", signature::valid_for("Caliburn Clipping", env!("CARGO_PKG_VERSION"), &updater::hash(&recorder).unwrap(), &text("Caliburn-Clipping.exe.sig")).unwrap());
        let clip = places.clips.join("Blox Fruits 2027-01-01 14-32-05.mp4");
        fs::create_dir_all(&places.clips).unwrap();
        fs::write(&clip, "a clip").unwrap();
        check("uninstalling takes the add-on along and leaves the clips", setup::remove(&folder, true, false, &places, &|_| {}).is_ok() && !recorder.exists() && !folder.join(PROGRAM).exists() && clip.is_file());
        setup::install(&package, &wish(true), &places, &|_| {}).unwrap();
        check("the clips too when that was picked", setup::remove(&folder, true, true, &places, &|_| {}).is_ok() && !recorder.exists() && !clip.exists());
        check("no shortcut stays", fs::read_dir(&places.menu).map_or(0, |all| all.count()) + fs::read_dir(&places.desktop).map_or(0, |all| all.count()) == 0);
    }

    /// The app and the real recorder together. Its file stands in CALIBURN_RECORDER. The windows are beside the screen and get no focus.
    pub fn real_recorder() {
        let accounts = fresh(&["One"]);
        *lock(&clipping::INSTEAD) = Some(|| Command::new(std::env::var("CALIBURN_RECORDER").expect("CALIBURN_RECORDER is the file of the recorder")));
        settings::on_change(|section, name| if section == "Clipping" { clipping::changed(name) });
        let data = b"recorder".to_vec();
        let file = pretend::folder().join("digest");
        fs::write(&file, &data).unwrap();
        let signed = signature::sign_as("Caliburn Clipping", updater::version(), &updater::hash(&file).unwrap());
        http::download_with(move |link| Some(if link.ends_with(".sig") { signed.clone().into_bytes() } else { data.clone() }));
        addons::install().unwrap();
        call("discord.set", &json!({ "link": format!("https://discord.com/api/webhooks/123456789012345678/{}", "t".repeat(60)) })).unwrap();
        for name in ["Auto", "Send", "Delete"] { set("Clipping", name, "true") }

        let files = || fs::read_dir(paths::clips()).map_or(vec![], |files| files.flatten().map(|file| file.path()).collect::<Vec<_>>());
        let soon = |seconds: f64, done: &dyn Fn() -> bool| until_for(seconds, || { let players = players::all(); live::tick(&players); clipping::tick(&players); done() });
        launcher::launch(&accounts[0], &to(1818), true).unwrap();
        let player = until_for(12.0, || players::of(&accounts[0]).first().is_some_and(|player| player.window().is_some())).then(|| players::of(&accounts[0]).remove(0)).unwrap();
        checks::joins(&player, &accounts[0], 1);
        soon(5.0, &|| false);
        let window = player.window().unwrap().0 as i64;
        clipping::order(json!({ "do": "front", "window": window }));
        check_with("the recorder holds on to the game", soon(10.0, &|| events("clip").iter().any(|card| card["kind"] == "on" && card["game"] == "Thing 1818")), format!("{:?}", events("clip")));
        soon(3.0, &|| false);
        clipping::order(json!({ "do": "press", "window": window }));
        check_with("the key saves a clip", soon(15.0, &|| events("clip").iter().any(|card| card["kind"] == "saved")), format!("{:?}", events("clip")));
        let made = files();
        // The stand-in never changes, so its clip is a single picture.
        check_with("with the name of the game", made.len() == 1 && paths::file_name(&made[0]).starts_with("Thing 1818 20") && made[0].extension().unwrap() == "mp4" && fs::metadata(&made[0]).unwrap().len() > 800, format!("{made:?}"));
        check("Open finds it", events("clip").iter().any(|card| card["kind"] == "saved" && call("clips.open", &json!({ "file": card["file"] })).is_ok()));
        checks::write_log(&player, &["[FLog::Network] Sending disconnect with reason: 267"]);
        check_with("a kick is clipped, sent and deleted", soon(25.0, &|| roblox().posts.iter().any(|post| post.contains("ftypmp4") || post.contains("video/mp4"))) && until(|| files().len() == 1), format!("{:?} {}", files(), roblox().posts.len()));
        check("the card only came for the key", events("clip").iter().filter(|card| card["kind"] == "saved").count() == 1);
        let time = Instant::now();
        clipping::stop();
        check_with("it ends when it is asked to", time.elapsed() < Duration::from_secs(5), time.elapsed().as_secs_f64());
        end_players();
    }

    /// Takes the focus for a moment, so it only runs while nobody uses the PC. Only stand-ins get keys.
    pub fn anti_afk() {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let quiet = afk::trial::quiet_for();
        if quiet < 60_000 || afk::trial::blocked_now().is_some() { return check_with("nobody uses this PC", false, format!("last input {} s ago, {:?}", quiet / 1000, afk::trial::blocked_now())) }

        fresh(&[]);
        set("AntiAfk", "Enabled", "true");
        let before = players::focused();
        for _ in 0..3 { pretend::start(&pretend::player(), "roblox-player:1 -b 77 --hidden", false).unwrap(); pause(200) }
        until(|| players::all().len() == 3);
        let all = players::all();
        all[1].minimize();
        until(|| all[1].is_minimized());
        stage::send_away(&all[2]);
        check("nothing took the focus so far", players::focused() == before);

        let keys = |player: &Player| fs::read_to_string(pretend::folder().join(format!("keys-{}.txt", player.id))).unwrap_or_default().split_whitespace().map(String::from).collect::<Vec<_>>();
        let start = Instant::now();
        let done = afk::trial::round(&all);
        let took = start.elapsed().as_millis();
        pause(300);
        check_with("every window got its key", done.len() == 3 && all.iter().all(|player| keys(player).len() == 2), format!("{done:?} {:?}", all.iter().map(|player| keys(player)).collect::<Vec<_>>()));
        check_with("the focus is back", players::focused() == before, format!("{before:?} {:?}", players::focused()));
        check("the minimized one is minimized again", all[1].is_minimized());
        check("the one in the background is still there", stage::is_away(&all[2]));
        check("nothing stays see-through", all.iter().all(|player| unsafe { GetWindowLongW(player.window().unwrap(), GWL_EXSTYLE) } as u32 & WS_EX_LAYERED.0 == 0));
        check("it does not count as the person", afk::trial::quiet_for() > 60_000);
        println!("       {took} ms for three windows");
    }
    use std::path::Path;

    const PASSWORD: &str = "Pässwort ✨ 1";
    const MODES: [&str; 3] = ["plain", "windows", "password"]; // a password stays for the rest of the run

    fn open(folder: &Path) {
        paths::choose(Some(&folder.to_string_lossy())).unwrap();
        settings::load().unwrap();
        accounts::load();
        if accounts::status() == State::Locked { accounts::unlock(PASSWORD).unwrap() }
        places::load().unwrap();
        game_store::load().unwrap();
    }

    /// The finished installer (CALIBURN_SETUP) with the real places, only without the shortcut on the desktop. Removed again at the end.
    pub fn real_places() {
        use super::setup::{self, PROGRAM, Places, Wish};
        let places = Places::real();
        if setup::installed(&places).is_some() { return check("nothing is installed here yet", false) }
        let package = setup::package(std::path::Path::new(&std::env::var("CALIBURN_SETUP").unwrap())).unwrap();
        let folder = setup::usual_folder(&places);
        check("a new folder for this user", folder.ends_with(r"Programs\Caliburn Account Manager") && !folder.exists() && setup::check_folder(&folder.to_string_lossy()).unwrap() == folder);
        setup::install(&package, &Wish { folder: folder.clone(), menu: true, desktop: false, clipping: false }, &places, &|_| {}).unwrap();
        let link = places.menu.join("Caliburn Account Manager.lnk");
        check("installed there", folder.join(PROGRAM).is_file() && setup::installed(&places) == Some(folder.clone()));
        check("in the start menu", link.is_file() && shell::shortcut_target(&link).unwrap() == folder.join(PROGRAM));
        println!("  menu {}\n  desktop {}\n  key {}", places.menu.ends_with(r"Start Menu\Programs"), places.desktop.is_dir(), places.key);
        let gone = setup::remove(&folder, true, false, &places, &|_| {}).unwrap();
        check("and gone again", gone && !folder.exists() && !link.exists() && setup::installed(&places).is_none());
    }

    /// Files go both ways between this version and the .NET one, which has to be named in CALIBURN_DOTNET.
    pub fn with_dotnet() {
        let Ok(program) = std::env::var("CALIBURN_DOTNET") else { return check_with("the .NET version is there", false, "CALIBURN_DOTNET is not set") };
        let dotnet = |what: &str, folder: &Path, mode: &str| Command::new(&program).args([what, &folder.to_string_lossy(), mode]).status().is_ok_and(|status| status.success());

        for mode in MODES {
            let folder = pretend::folder().join(format!("dotnet-{mode}"));
            fs::create_dir_all(&folder).unwrap();
            check(&format!("{mode}: the .NET version writes its files"), dotnet("--make", &folder, mode));
            open(&folder);

            let saved: Value = serde_json::from_str(&fs::read_to_string(folder.join("saved.txt")).unwrap()).unwrap();
            let same = saved.items().len() == 2 && saved.items().iter().all(|saved| {
                let mine = one(&saved["UserID"].words()).to_json();
                mine.as_object().unwrap().iter().all(|(name, value)| *value == saved[name])
            });
            check(&format!("{mode}: every value of the accounts is read"), same && accounts::has_password() == (mode == "password"));
            let places = places::view();
            check_with(&format!("{mode}: games, settings and theme are read"), places["favorites"][1]["name"] == "Server" && places["favorites"][1]["state"] == "active" && places["recent"][0]["placeId"] == 1818 && game_store::view()["100"][0]["slots"][0]["note"] == "Requiem ✨"
                && settings::get("General", "SavedJobId") == "x=1; # \"quoted\"" && settings::get("General", "SavedPlaceId").is_empty() && settings::get("Watcher", "ExpectedWindowTitle") == "Röblox" && theme::load(None).unwrap()["FormsBG"] == "#123456", &places);

            // Now this version writes everything and the .NET one reads it.
            one("100").edit(|data| { data.alias = "Neu ✨ \"x\"".into(); data.description = "a\r\nb\\".into(); data.last_refresh = Moment::now(); data.set_field("Own", "ü=1"); });
            { let mut roblox = roblox(); if roblox.people.is_empty() { roblox.add(7, "Three"); } }
            let cookie = roblox().people[0].cookie.clone();
            accounts::add(&cookie, Some("p:w ß"), None).unwrap();
            accounts::save_now();
            settings::change("General", "MaxRecentGames", "12").unwrap();
            settings::change("General", "SavedPlaceId", "").unwrap();
            theme::save(&json!({ "FormsBG": "#654321" })).unwrap();
            places::rename_favorite(&places::view()["favorites"][0]["id"].words(), "Umbenannt ✨").unwrap();
            game_store::set("100", &json!([{ "id": "g", "name": "Neu", "place": "1818", "slots": [{ "id": "s", "name": "1", "note": "✨", "photos": game_store::view()["100"][0]["slots"][0]["photos"] }] }])).unwrap();
            game_store::save();

            check(&format!("{mode}: the .NET version opens them"), dotnet("--read", &folder, mode));
            let read: Value = serde_json::from_str(&fs::read_to_string(folder.join("read.json")).unwrap()).unwrap();
            check_with(&format!("{mode}: it is protected the same way"), read["state"] == if mode == "password" { "Locked" } else { "Ready" }, &read["state"]);

            let same = read["accounts"].items().len() == 3 && read["accounts"].items().iter().all(|read| {
                let account = one(&read["UserID"].words());
                let mine = account.to_json();
                let time = |read: &Value, mine: &Value| Moment::read(&read.words()) == Moment::read(&mine.words());
                ["Username", "SecurityToken", "Password", "Alias", "Description", "Group", "Fields", "BrowserTrackerID"].iter().all(|name| read[name] == mine[name]) && time(&read["last"], &mine["LastUse"]) && time(&read["refresh"], &mine["LastAttemptedRefresh"])
            });
            check(&format!("{mode}: and reads every value"), same);
            check(&format!("{mode}: places are the same"), read["places"]["favorites"] == places::view()["favorites"] && read["places"]["recent"] == places::view()["recent"]);
            check(&format!("{mode}: the game storage is the same"), read["games"] == game_store::view());
            check(&format!("{mode}: every setting is the same"), read["settings"] == settings::all());
            check(&format!("{mode}: the theme is the same"), read["theme"] == theme::load(None).unwrap());
        }

        paths::choose(Some(&pretend::folder().join("data").to_string_lossy())).unwrap();
    }

    /// Asks the real GitHub once whether there is a newer release. Shows that encrypted connections work.
    pub fn real_update_check() {
        http::answer_with(http::network);
        let result = updater::check();
        check_with("GitHub answers", result.is_ok(), format!("{result:?}"));
        println!("       {result:?}");
    }

    // The parts of Windows itself, where nobody sees them and nothing of the user is touched

    windows::core::link!("user32.dll" "system" fn CreateWindowStationW(name: *const u16, flags: u32, rights: u32, security: *const core::ffi::c_void) -> isize);
    windows::core::link!("user32.dll" "system" fn SetProcessWindowStation(station: isize) -> i32);
    windows::core::link!("user32.dll" "system" fn GetProcessWindowStation() -> isize);
    windows::core::link!("user32.dll" "system" fn CreateDesktopW(name: *const u16, device: *const u16, mode: *const core::ffi::c_void, flags: u32, rights: u32, security: *const core::ffi::c_void) -> isize);
    windows::core::link!("user32.dll" "system" fn GetUserObjectInformationW(object: isize, index: i32, info: *mut u16, room: u32, needed: *mut u32) -> i32);

    fn station_name() -> String {
        let mut name = [0u16; 256];
        unsafe { GetUserObjectInformationW(GetProcessWindowStation(), 2, name.as_mut_ptr(), 512, std::ptr::null_mut()) };
        String::from_utf16_lossy(&name).trim_end_matches('\0').into()
    }

    /// Runs this program again in a window station of its own. It has another clipboard and its windows are never shown.
    fn in_own_station(name: &str) {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
        use windows::Win32::System::Threading::*;
        const ALL: u32 = 0x1000_0000;

        let output = pretend::folder().join("output.txt");
        let file = fs::File::create(&output).unwrap();

        unsafe {
            let own = GetProcessWindowStation();
            let users_clipboard = windows::Win32::System::DataExchange::GetClipboardSequenceNumber();
            let station = CreateWindowStationW(std::ptr::null(), 0, ALL, std::ptr::null());
            assert!(station != 0 && SetProcessWindowStation(station) != 0, "no station {}", std::io::Error::last_os_error());
            let desktop = CreateDesktopW(local::wide("Checks").as_ptr(), std::ptr::null(), std::ptr::null(), 0, ALL, std::ptr::null());
            let mut place = local::wide(&format!("{}\\Checks", station_name()));
            SetProcessWindowStation(own);
            assert!(desktop != 0, "no desktop {}", std::io::Error::last_os_error());

            let handle = HANDLE(file.as_raw_handle());
            SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT).unwrap();
            let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: windows::core::PWSTR(place.as_mut_ptr()), dwFlags: STARTF_USESTDHANDLES, hStdOutput: handle, hStdError: handle, ..Default::default() };
            std::env::set_var("CALIBURN_HIDDEN", "1");
            let mut line = local::wide(&format!("\"{}\" core::tests::{name} --exact --nocapture --include-ignored", std::env::current_exe().unwrap().display()));
            let mut child = PROCESS_INFORMATION::default();
            CreateProcessW(None, Some(windows::core::PWSTR(line.as_mut_ptr())), None, None, true, CREATE_NO_WINDOW, None, None, &start, &mut child).unwrap();
            WaitForSingleObject(child.hProcess, 60_000);
            let mut code = 1;
            let _ = GetExitCodeProcess(child.hProcess, &mut code);
            if code == 259 { let _ = TerminateProcess(child.hProcess, 1); }
            println!("{}", fs::read_to_string(&output).unwrap().lines().filter(|line| line.starts_with("  ") || line.contains("panicked")).collect::<Vec<_>>().join("\n"));
            check_with("the hidden part went well", code == 0, code);
            let now = windows::Win32::System::DataExchange::GetClipboardSequenceNumber();
            check_with("the clipboard of the user was not touched", station_name() == "WinSta0" && now == users_clipboard, format!("{users_clipboard} {now} {}", station_name()));
        }
    }

    pub fn hidden_desktop() {
        if std::env::var("CALIBURN_HIDDEN").is_err() { return in_own_station("hidden_desktop") }
        if station_name() == "WinSta0" { return check_with("runs in a station of its own", false, "this would use the clipboard of the user") }

        // The clipboard
        *lock(&shell::PRETEND_CLIPBOARD) = None;
        unsafe {
            use windows::Win32::System::DataExchange::*;
            OpenClipboard(None).unwrap();
            EmptyClipboard().unwrap(); // the one of this station, which can still be there from the last run
            CloseClipboard().unwrap();
        }
        check("an empty clipboard", shell::paste().unwrap().is_empty());
        shell::copy("ünïcode ✨\r\nline").unwrap();
        check("copies and pastes", shell::paste().unwrap() == "ünïcode ✨\r\nline");
        shell::copy("next").unwrap();
        check("replaces what was there", shell::paste().unwrap() == "next");

        // Picking a file
        let folder = pretend::folder().join("pick");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("theme.ini"), "[x]\r\nFormsBG=#010203\r\n").unwrap();
        check("closing the dialog changes nothing", dialog(None, || call("theme.import", &json!({}))) == Err(String::new()));
        let values = dialog(Some(&folder.join("theme.ini")), || call("theme.import", &json!({})));
        check_with("takes the picked file", values.as_ref().is_ok_and(|values| values["FormsBG"] == "#010203"), format!("{values:?}"));

        // Starting programs. The stand-in without its name ends by itself.
        shell::start_for_real();
        let name = pretend::player();
        let mut first = pretend::start(&name, "--launch-to-tray", false).unwrap(); // copies the program
        first.kill().unwrap();
        first.wait().unwrap();
        unsafe { std::env::set_var("PRETEND_ROBLOX", "1") };
        let program = |shell: bool| shell::Program { file: pretend::folder().join(format!("{name}.exe")).to_string_lossy().into(), arguments: "\"a b\" --launch-to-tray".into(), shell, folder: Some(folder.clone()) };
        for (what, shell) in [("starts a program", false), ("starts one the way Windows opens it", true)] {
            shell::start(&program(shell)).unwrap();
            check(what, until(|| players::every().len() == 1 && players::every()[0].tray));
            players::close_all();
        }
        check("says when there is nothing to open", shell::open("C:\\nothing\\here.txt").is_err() && shell::start(&shell::Program { file: "C:\\nothing.exe".into(), ..Default::default() }).is_err());

        // The registry: this process sees a file of its own instead of the part of the user.
        unsafe {
            use windows::Win32::System::Registry::*;
            let mut hive = HKEY::default();
            RegLoadAppKeyW(&windows::core::HSTRING::from(pretend::folder().join("hive.dat").as_path()), &mut hive, KEY_ALL_ACCESS.0, 0, None).ok().unwrap();
            RegOverridePredefKey(HKEY_CURRENT_USER, Some(hive)).ok().unwrap();
            let empty = shell::user_text(r"Software\Microsoft\Windows\CurrentVersion\Run", "Caliburn Account Manager").is_none() && shell::user_number(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings", "ProxyEnable").is_none();
            check("sees an empty registry", empty);
            if !empty { return }

            let own = format!("\"{}\"", std::env::current_exe().unwrap().display());
            let key = startup_key();
            const NAME: &str = "Caliburn Account Manager";
            call("settings.startup", &json!({ "on": true })).unwrap();
            check("starts with Windows", engine::runs_at_startup() && shell::user_text(key, NAME) == Some(own.clone()));
            shell::set_user_text(key, NAME, Some("\"C:\\moved\\away.exe\"")).unwrap();
            engine::repair_startup().unwrap();
            check("repairs the entry after a move", shell::user_text(key, NAME) == Some(own));
            let other = r#""C:\Windows\notepad.exe""#;
            shell::set_user_text(key, NAME, Some(other)).unwrap();
            engine::repair_startup().unwrap();
            check("leaves the entry of another copy", shell::user_text(key, NAME).as_deref() == Some(other));
            call("settings.startup", &json!({ "on": false })).unwrap();
            check("no longer starts with Windows", !engine::runs_at_startup());
            RegOverridePredefKey(HKEY_CURRENT_USER, None).ok().unwrap();
            let _ = RegCloseKey(hive);
        }
    }

    /// Answers the next file dialog of this process: with a file, or by closing it.
    fn dialog<T: Send>(file: Option<&Path>, work: impl FnOnce() -> T + Send) -> T {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::*;
        use windows::core::{BOOL, HSTRING};

        fn class(window: HWND) -> String { let mut name = [0; 64]; let length = unsafe { GetClassNameW(window, &mut name) }; String::from_utf16_lossy(&name[..length as usize]) }
        extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL { unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) }; true.into() }

        std::thread::scope(|threads| {
            let work = threads.spawn(work);

            for _ in 0..100 {
                pause(200);
                if work.is_finished() { break }

                unsafe {
                    // Nothing counts as visible in a hidden station.
                    let mut windows: Vec<HWND> = vec![];
                    let _ = EnumWindows(Some(collect), LPARAM(&mut windows as *mut _ as isize));

                    for dialog in windows.into_iter().filter(|window| class(*window) == "#32770") {
                        let mut inside: Vec<HWND> = vec![];
                        let _ = EnumChildWindows(Some(dialog), Some(collect), LPARAM(&mut inside as *mut _ as isize));
                        let Some(edit) = inside.into_iter().find(|window| class(*window) == "Edit") else { continue };

                        pause(1000);
                        if let Some(file) = file { let text = HSTRING::from(file); SendMessageTimeoutW(edit, WM_SETTEXT, WPARAM(0), LPARAM(text.as_ptr() as isize), SMTO_ABORTIFHUNG, 2000, None); pause(200) }
                        let _ = PostMessageW(Some(dialog), WM_COMMAND, WPARAM(if file.is_some() { IDOK.0 } else { IDCANCEL.0 } as usize), LPARAM(0));
                    }
                }
            }

            if !work.is_finished() { println!("  FAIL the dialog did not close"); std::process::exit(1) }
            work.join().unwrap()
        })
    }
}
