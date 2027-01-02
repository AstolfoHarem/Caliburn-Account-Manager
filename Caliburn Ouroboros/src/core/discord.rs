//! Messages for a Discord channel: what happens to the accounts, and pictures of their windows from time to time.
//! The link of the channel works like a password, so it never gets into the log.
use super::account::Account;
use super::http::{self, Request, Trouble};
use super::players::Player;
use super::tools::{Json, Later, lock, new_id, pause};
use super::{Fail, Out, live, log, problem, settings, stage, ui};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

const NAME: &str = "Caliburn Account Manager";
/// Discord takes this many messages and this many pictures at once.
const AT_ONCE: usize = 10;

/// What can be told. The names are the ones of the settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind { Opened, Joined, Lost, Rejoined, Failed, Closed }

impl Kind {
    fn title(self) -> &'static str { match self { Kind::Opened => "Started", Kind::Joined => "In a game", Kind::Lost => "Disconnected", Kind::Rejoined => "Joined again", Kind::Failed => "Gave up", Kind::Closed => "Closed" } }
    fn color(self) -> u32 { match self { Kind::Opened | Kind::Closed => 0x9A8F96, Kind::Joined => 0xFF5493, Kind::Lost => 0xFFB02E, Kind::Rejoined => 0x35C27A, Kind::Failed => 0xE8384F } }
}

static QUEUE: Mutex<Vec<Value>> = Mutex::new(Vec::new());
static SEND: Later = Later::new(|| if let Err(error) = ui::guarded(send_waiting) { log::error("Discord", &error) });
static SENDING: Mutex<()> = Mutex::new(());
/// The last report, and whether it had any window in it.
static REPORT: Mutex<(Option<Instant>, bool)> = Mutex::new((None, false));

fn on(name: &str) -> bool { settings::on("Discord", name) }

/// The link when it is one of a Discord webhook.
pub fn check(link: &str) -> Out<String> {
    let link = link.trim().trim_end_matches('/');
    if link.is_empty() { return problem("Paste the webhook link of a channel first") }
    if regex!(r"^https://(?:(?:ptb|canary)\.)?discord(?:app)?\.com/api/(?:v\d+/)?webhooks/\d{5,25}/[\w\-]{20,}$").is_match(link) { Ok(link.into()) } else { problem("This is not a Discord webhook link") }
}

fn hook() -> Option<String> { check(&settings::get("Discord", "Webhook")).ok() }

/// Names and game titles are shown the way they are written.
fn plain(text: &str) -> String { regex!(r"([\\*_~`|>#\[\]])").replace_all(text, r"\$1").into_owned() }

pub fn tell(kind: Kind, account: &Account, text: String) {
    if !on(&format!("{kind:?}")) || hook().is_none() { return }
    let mut queue = lock(&QUEUE);
    if queue.len() >= 200 { queue.remove(0); }
    queue.push(json!({ "author": { "name": live::shown(account) }, "title": kind.title(), "description": plain(&text), "color": kind.color(), "timestamp": chrono::Utc::now().to_rfc3339() }));
    drop(queue);
    SEND.after(1200);
}

pub enum Answer { Sent, Wait(f64), /** It took too long, so the line is slow */ Slow, Refused(String) }

/// A file that goes along with a message.
struct File<'a> { name: String, kind: &'static str, data: &'a [u8] }

/// Sends one message with pictures.
fn post(hook: &str, message: Value, pictures: &[Vec<u8>]) -> Answer { post_files(hook, message, &pictures.iter().enumerate().map(|(index, data)| File { name: format!("window{index}.jpg"), kind: "image/jpeg", data }).collect::<Vec<_>>()) }

fn post_files(hook: &str, mut message: Value, files: &[File]) -> Answer {
    message["username"] = NAME.into();
    message["allowed_mentions"] = json!({ "parse": [] });

    let (kind, body) = if files.is_empty() { ("application/json".to_string(), message.to_string().into_bytes()) } else {
        let edge = format!("caliburn{}", new_id());
        let mut body = format!("--{edge}\r\nContent-Disposition: form-data; name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{message}\r\n").into_bytes();
        for (index, File { name, kind, data }) in files.iter().enumerate() {
            body.extend(format!("--{edge}\r\nContent-Disposition: form-data; name=\"files[{index}]\"; filename=\"{name}\"\r\nContent-Type: {kind}\r\n\r\n").bytes());
            body.extend(*data);
            body.extend(b"\r\n");
        }
        body.extend(format!("--{edge}--\r\n").bytes());
        (format!("multipart/form-data; boundary={edge}"), body)
    };

    let request = Request { method: "POST", url: format!("{hook}?wait=true"), headers: vec![("User-Agent", "CaliburnAccountManager".into()), ("Content-Type", kind)], body: Some(body) };
    match http::answer(&request) {
        Ok(answer) if (200..300).contains(&answer.status) => Answer::Sent,
        Ok(answer) if answer.status == 429 => Answer::Wait(serde_json::from_slice::<Value>(&answer.body).ok().and_then(|body| body["retry_after"].real()).unwrap_or(5.0).clamp(0.5, 600.0)),
        Ok(answer) if answer.status >= 500 => Answer::Wait(30.0),
        Ok(answer) if matches!(answer.status, 401 | 403 | 404) => Answer::Refused("Discord does not know this webhook anymore".into()),
        Ok(answer) => Answer::Refused(format!("Discord answered {}", answer.status)),
        Err(Trouble::Slow) => Answer::Slow,
        Err(Trouble::Offline(_)) => Answer::Wait(30.0),
    }
}

fn send_waiting() -> Out {
    let _one = lock(&SENDING);

    loop {
        let Some(hook) = hook() else { lock(&QUEUE).clear(); return Ok(()) };
        let part: Vec<Value> = { let mut queue = lock(&QUEUE); let count = queue.len().min(AT_ONCE); queue.drain(..count).collect() };
        if part.is_empty() { return Ok(()) }

        match post(&hook, json!({ "embeds": &part }), &[]) {
            Answer::Sent => {}
            answer @ (Answer::Wait(_) | Answer::Slow) => { let seconds = if let Answer::Wait(seconds) = answer { seconds } else { 30.0 }; lock(&QUEUE).splice(..0, part); SEND.after((seconds * 1000.0) as u64); return Ok(()) }
            Answer::Refused(text) => { lock(&QUEUE).clear(); refused(&hook, &text); return Ok(()) }
        }
    }
}

/// Says it once for each link.
fn refused(hook: &str, text: &str) {
    static TOLD: Mutex<String> = Mutex::new(String::new());
    log::warn(&format!("Discord: {text}"));
    if std::mem::replace(&mut *lock(&TOLD), hook.into()) != hook { ui::toast("bad", text, Some("Discord")) }
}

/// Sends right away and tells whether it arrived.
fn send_now(message: Value, pictures: &[Vec<u8>]) -> Out {
    let hook = check(&settings::get("Discord", "Webhook"))?;
    let _one = lock(&SENDING);

    for _ in 0..3 {
        match post(&hook, message.clone(), pictures) {
            Answer::Sent => return Ok(()),
            Answer::Wait(seconds) if seconds <= 10.0 => pause((seconds * 1000.0) as u64),
            Answer::Wait(30.0) | Answer::Slow => return problem("No connection to Discord"),
            Answer::Wait(_) => return problem("Discord is limiting messages. Try again in a few minutes"),
            Answer::Refused(text) => return problem(text),
        }
    }
    problem("Discord is limiting messages. Try again in a minute")
}

/// Sends a clip. Without a link there is nobody to send it to.
pub fn clip(data: Vec<u8>, name: &str, account: Option<&Account>, reason: &str, game: &str) -> Answer {
    let Some(hook) = hook() else { return Answer::Refused("Add a webhook first".into()) };
    // Names of games can have signs in them that would end the name of the file.
    let name: String = name.chars().filter(|letter| !letter.is_control() && !matches!(letter, '"' | '\\')).collect();
    let mut card = json!({ "title": "Clip", "description": format!("{}\n{}", plain(reason), plain(game)), "color": Kind::Lost.color(), "timestamp": chrono::Utc::now().to_rfc3339() });
    if let Some(account) = account { card["author"] = json!({ "name": live::shown(account) }) }
    post_files(&hook, json!({ "embeds": [card] }), &[File { name, kind: "video/mp4", data: &data }])
}

pub fn test() -> Out { send_now(json!({ "embeds": [{ "title": "It works", "description": "Messages from the account manager arrive here.", "color": Kind::Joined.color() }] }), &[]) }

// The report

/// Called every second. Sends the report when its time has come.
pub fn tick() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    let mut last = lock(&REPORT);
    if !on("Report") && !on("Pictures") || hook().is_none() { last.0 = None; return }

    let time = Duration::from_secs_f64(settings::number("Discord", "Minutes", 1.0, 10_080.0) * 60.0);
    if last.0.get_or_insert_with(Instant::now).elapsed() < time || BUSY.swap(true, Ordering::AcqRel) { return }
    last.0 = Some(Instant::now());

    ui::background("Discord", || {
        let result = ui::guarded(|| report(false));
        BUSY.store(false, Ordering::Release);
        match result { Err(Fail::Problem(text)) => { log::warn(&format!("Discord: {text}")); Ok(()) } other => other }
    });
}

/// Every window with what it does, and a picture of it. Without any window it is only sent when somebody asked for it, or once.
pub fn report(asked: bool) -> Out {
    let pictures = on("Pictures");
    let lines = live::lines();
    let had = std::mem::replace(&mut lock(&REPORT).1, !lines.is_empty());
    if lines.is_empty() && !had && !asked { return Ok(()) }
    if lines.is_empty() { return send_now(json!({ "embeds": [{ "title": "No Roblox is open", "color": Kind::Closed.color() }] }), &[]) }

    for (index, part) in lines.chunks(AT_ONCE).enumerate() {
        let (mut photos, mut text, mut embeds): (Vec<Vec<u8>>, Vec<String>, Vec<Value>) = (vec![], vec![], vec![]);

        for (player, line) in part {
            let photo = if !pictures { None } else if player.is_minimized() { stage::peek(player, || photo(player)) } else { photo(player) };
            // A window with a picture has its line next to the picture.
            let Some(photo) = photo else { text.push(plain(line) + if !pictures { "" } else if player.is_minimized() { " (minimized, no picture)" } else { " (no picture)" }); continue };
            embeds.push(json!({ "description": plain(line), "color": Kind::Joined.color(), "image": { "url": format!("attachment://window{}.jpg", photos.len()) } }));
            photos.push(photo);
        }

        let title = if index == 0 { format!("{} open", ui::plural(lines.len(), "window")) } else { String::new() };
        // A list, or the pictures with their own lines and the rest above them.
        if photos.len() < part.len() || !pictures { embeds.insert(0, json!({ "title": title, "description": text.join("\n"), "color": Kind::Joined.color() })) }
        embeds.truncate(AT_ONCE);
        send_now(json!({ "embeds": embeds }), &photos)?;
    }
    Ok(())
}

/// What a window shows, also when other windows lie over it. A minimized one shows nothing, so it is opened for that.
fn photo(player: &Player) -> Option<Vec<u8>> {
    const INSIDE_AND_EVERYTHING: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(1 | 2);
    if player.is_minimized() { return None }
    let window = player.window().filter(|window| stage::answers(*window))?;

    unsafe {
        let mut area = RECT::default();
        GetClientRect(window, &mut area).ok()?;
        let (wide, high) = (area.right, area.bottom);
        if wide < 16 || high < 16 { return None }

        let screen = GetDC(None);
        let canvas = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: wide, biHeight: -high, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(canvas), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let mut pixels = None;

        if let Ok(bitmap) = bitmap {
            let before = SelectObject(canvas, bitmap.into());
            if PrintWindow(window, canvas, INSIDE_AND_EVERYTHING).as_bool() {
                let _ = GdiFlush();
                let all = std::slice::from_raw_parts(bits as *const u8, wide as usize * high as usize * 4);
                pixels = Some(all.chunks_exact(4).flat_map(|pixel| [pixel[2], pixel[1], pixel[0]]).collect::<Vec<u8>>());
            }
            SelectObject(canvas, before);
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(canvas);
        ReleaseDC(None, screen);

        // Black all over means that Windows had nothing to give.
        let pixels = pixels.filter(|pixels| pixels.iter().any(|value| *value > 8))?;
        let mut picture = image::RgbImage::from_raw(wide as u32, high as u32, pixels)?;
        if wide > 1280 { picture = image::imageops::thumbnail(&picture, 1280, (high as u32 * 1280 / wide as u32).max(1)) }
        let mut file = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 82).encode_image(&picture).ok()?;
        Some(file)
    }
}

/// Gives the last messages a moment to get out before the app closes.
pub fn end() {
    if lock(&QUEUE).is_empty() { return }
    let sending = std::thread::spawn(|| { let _ = ui::guarded(send_waiting); });
    let until = Instant::now() + Duration::from_secs(2);
    while !sending.is_finished() && Instant::now() < until { pause(20) }
}

#[cfg(test)]
#[test]
fn links() {
    let token = "a".repeat(60);
    for host in ["discord.com", "ptb.discord.com", "canary.discord.com", "discordapp.com"] { assert!(check(&format!(" https://{host}/api/webhooks/123456789012345678/{token} ")).is_ok()) }
    for wrong in [format!("http://discord.com/api/webhooks/123456789012345678/{token}"), format!("https://discord.com.example.org/api/webhooks/123456789012345678/{token}"), format!("https://example.org/?https://discord.com/api/webhooks/123456789012345678/{token}"), "https://discord.com/channels/1/2".into(), String::new()] { assert!(check(&wrong).is_err(), "{wrong}") }
    assert_eq!(plain("my_name*"), r"my\_name\*");
}
