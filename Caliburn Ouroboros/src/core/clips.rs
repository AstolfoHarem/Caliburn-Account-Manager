//! The saved clips, for the gallery: what is in their folder, how long each one is, which game it shows, renaming and deleting them.
use super::programs::{self, Game};
use super::tools::{Json, lock, pause, same_text};
use super::{Out, clipping, log, paths, problem, shell};
use serde_json::{Map, Value, json};
use std::fs::{File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

/// A clip in the folder. Nothing outside of it is ever touched.
pub fn known(file: &str) -> Out<PathBuf> {
    let path = PathBuf::from(file);
    if path.parent() != Some(&paths::clips()) || !is_video(&path) || !path.is_file() { return problem("This clip is gone") }
    Ok(path)
}
fn is_video(file: &Path) -> bool { file.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("mp4")) }

/// The name of a file as the recorder gives it: the game, then the time.
pub const NAMED: &str = r"^(.+) \d{4}-\d\d-\d\d \d\d-\d\d-\d\d(?: \(\d+\))?$";

// What a clip shows

/// Instead of a program, because its folder changes with every version.
pub const ROBLOX: &str = "roblox";
/// What the file of a clip doesn't say: the program it shows, how that is called, and a tag. For Roblox that is the game inside of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts { pub program: String, pub game: String, pub tag: String }
impl Facts {
    pub fn roblox(game: &str) -> Facts { Facts { program: ROBLOX.into(), game: "Roblox".into(), tag: tag_of(game) } }
    pub fn other(program: &Path, name: &str) -> Facts { Facts { program: program.to_string_lossy().into(), game: name.into(), tag: String::new() } }
    fn read(v: &Value) -> Facts { Facts { program: v["program"].words(), game: v["game"].words(), tag: v["tag"].words() } }
    fn write(&self) -> Value { json!({ "program": self.program, "game": self.game, "tag": self.tag }) }
    /// For clips nothing was written down about, like those from another PC.
    fn guess(name: &str, games: &[Game]) -> Facts {
        let Some(found) = regex!(NAMED).captures(name) else { return Facts::default() };
        match games.iter().find(|game| same_text(&game.name, &found[1])) { Some(game) => Facts::other(&game.file, &game.name), None => Facts::roblox(&found[1]) }
    }
}
/// The name of a game without what changes every week: "[UPDATE 5] Blox Fruits" is always Blox Fruits.
fn tag_of(game: &str) -> String {
    if game == "Roblox" { return String::new() }
    let tidy = |text: &str| text.chars().filter(|sign| sign.is_alphanumeric() || sign.is_whitespace() || sign.is_ascii_punctuation() || "’–".contains(*sign)).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ").trim_matches(|sign: char| " -–|:,.~*".contains(sign)).chars().take(60).collect::<String>();
    let short = regex!(r"\[[^\]]*\]|\([^)]*\)|\{[^}]*\}|【[^】]*】").replace_all(game, " ");
    [tidy(&short), tidy(game)].into_iter().find(|name| name.chars().any(char::is_alphanumeric)).unwrap_or_default()
}

static BOOK: Mutex<()> = Mutex::new(());
/// More than these are only kept while their clip is there.
const MANY: usize = 3000;
/// The same file under another name still has its size and its time.
fn mark(about: &Metadata) -> String { format!("{} {}", about.len(), time(about)) }
fn time(about: &Metadata) -> i64 { about.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_millis() as i64) }
fn read(book: &Path) -> Map<String, Value> { std::fs::read(book).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default() }

/// Writes down what a clip shows.
pub fn note(file: &Path, facts: &Facts) { if let Err(error) = note_in(file, facts, &paths::clip_facts()) { log::warn(&format!("Clips: {error}")) } }
fn note_in(file: &Path, facts: &Facts, book: &Path) -> Out {
    let about = file.metadata()?;
    let _one = lock(&BOOK);
    // When it can't be read right now it must not be written either, or everything else in it would be gone.
    let old = (0..20).find_map(|_| match std::fs::read(book) { Err(error) if error.kind() != std::io::ErrorKind::NotFound => { pause(50); None } old => Some(old.unwrap_or_default()) });
    let Some(old) = old else { return problem("The list of clips is in use") };
    let mut all: Map<String, Value> = serde_json::from_slice(&old).unwrap_or_default();
    if all.insert(mark(&about), facts.write()).is_some_and(|before| before == facts.write()) { return Ok(()) }
    if all.len() > MANY {
        let there: std::collections::HashSet<String> = std::fs::read_dir(file.parent().unwrap_or(Path::new(""))).into_iter().flatten().flatten().filter_map(|entry| Some(mark(&entry.metadata().ok()?))).collect();
        all.retain(|mark, _| there.contains(mark))
    }
    paths::write_safely(book, serde_json::to_string(&all)?.as_bytes())
}
/// Every video of the recorder in a folder with its size, also renamed ones. Other videos are not meant.
pub fn made(folder: &Path, book: &Path) -> Vec<(PathBuf, u64)> {
    let all = read(book);
    let ours = |file: &Path, about: &Metadata| file.file_stem().is_some_and(|name| regex!(NAMED).is_match(&name.to_string_lossy())) || all.contains_key(&mark(about));
    std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|file| is_video(file)).filter_map(|file| { let about = file.metadata().ok().filter(Metadata::is_file)?; ours(&file, &about).then(|| (file, about.len())) }).collect()
}

/// Every video in the folder, the newest first. Also ones that got another name.
pub fn list() -> Value { list_in(&paths::clips(), &paths::clip_facts(), &programs::added()) }
pub fn list_in(folder: &Path, book: &Path, games: &[Game]) -> Value {
    let facts = read(book);
    let mut all: Vec<(i64, Value)> = std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|entry| {
        let (file, about) = (entry.path(), entry.metadata().ok()?);
        if !about.is_file() || !is_video(&file) { return None }
        let name = file.file_stem()?.to_string_lossy().into_owned();
        let facts = facts.get(&mark(&about)).map_or_else(|| Facts::guess(&name, games), Facts::read);
        // A game that was renamed in the list has its new name here too.
        let game = games.iter().find(|game| same_text(&game.file.to_string_lossy(), &facts.program)).map_or(facts.game, |game| game.name.clone());
        Some((time(&about), json!({ "file": file, "name": name, "program": facts.program, "game": game, "tag": facts.tag, "size": about.len(), "seconds": seconds(&file) })))
    }).collect();
    all.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
    all.into_iter().map(|(_, clip)| clip).collect()
}

/// How long a video is. An MP4 file says so in a small part of its own, so the rest isn't read.
fn seconds(file: &Path) -> Option<f64> {
    let mut file = File::open(file).ok()?;
    let (mut at, mut end) = (0, file.metadata().ok()?.len());
    // Boxes one after the other: their size, their name, what is in them
    for _ in 0..200 {
        if at + 8 > end { return None }
        let mut head = [0u8; 16];
        file.seek(SeekFrom::Start(at)).ok()?;
        let read = file.read(&mut head).ok()?;
        if read < 8 { return None }
        let (size, inside) = match u32::from_be_bytes(head[..4].try_into().ok()?) as u64 { 0 => (end - at, 8), 1 => (u64::from_be_bytes(head[8..].try_into().ok()?), 16), size => (size, 8) };
        if size < inside { return None }
        match &head[4..8] {
            b"moov" => { end = end.min(at.checked_add(size)?); at += inside }
            b"mvhd" => {
                let mut about = [0u8; 32];
                file.seek(SeekFrom::Start(at + inside)).ok()?;
                file.read_exact(&mut about).ok()?;
                let number = |at: usize| u32::from_be_bytes([about[at], about[at + 1], about[at + 2], about[at + 3]]) as u64;
                let (scale, long) = if about[0] == 1 { (number(20), number(24) << 32 | number(28)) } else { (number(12), number(16)) };
                return (scale > 0 && long > 0).then(|| long as f64 / scale as f64)
            }
            _ => at = at.checked_add(size)?,
        }
    }
    None
}

/// A moment of a clip as a picture.
pub fn cover(name: &str) -> Out<Vec<u8>> { shell::picture(&known(&paths::clips().join(name).to_string_lossy())?, 480, 270, false) }

/// Gives a clip another name and tag. Returns where it is now.
pub fn rename(file: &str, name: &str, tag: &str) -> Out<Value> { rename_in(&known(file)?, name, tag, &paths::clip_facts(), &programs::added()) }
pub fn rename_in(old: &Path, name: &str, tag: &str, book: &Path, games: &[Game]) -> Out<Value> {
    let name = clean(name);
    if name.is_empty() { return problem("Enter a name") }
    let before = old.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let mut facts = read(book).get(&mark(&old.metadata()?)).map_or_else(|| Facts::guess(&before, games), Facts::read);
    facts.tag = tag.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();

    let mut new = old.to_path_buf();
    if name != before {
        // Only other capital letters are still the same file.
        let free = |file: &PathBuf| !file.exists() || same_text(&file.to_string_lossy(), &old.to_string_lossy());
        new = (1..).map(|i| old.with_file_name(if i == 1 { format!("{name}.mp4") } else { format!("{name} ({i}).mp4") })).find(free).unwrap_or_default();
        // The player or a virus scanner can hold it for a moment.
        let mut done = std::fs::rename(old, &new);
        for _ in 0..15 { if done.is_ok() || !old.exists() { break } pause(100); done = std::fs::rename(old, &new) }
        if done.is_err() { return problem("This clip could not be renamed") }
        clipping::renamed(old, &new);
    }
    if let Err(error) = note_in(&new, &facts, book) { log::warn(&format!("Clips: {error}")) }
    Ok(json!({ "file": new }))
}
/// Puts an edited video into the folder, with everything that was known about the clip it was made of. `instead` = it takes the place of that clip, which goes to the recycle bin.
pub fn keep(new: &Path, of: &Path, instead: bool) -> Out<Value> { keep_in(new, of, instead, &paths::clip_facts(), &programs::added()) }
pub fn keep_in(new: &Path, of: &Path, instead: bool, book: &Path, games: &[Game]) -> Out<Value> {
    let name = of.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let (about, all) = (of.metadata().ok(), read(book));
    let facts = about.as_ref().and_then(|about| all.get(&mark(about))).map_or_else(|| Facts::guess(&name, games), Facts::read);
    let moved = |from: &Path, to: &Path| { let mut done = std::fs::rename(from, to); for _ in 0..if cfg!(test) { 30 } else { 100 } { if done.is_ok() || !from.exists() { break } pause(100); done = std::fs::rename(from, to) } done };

    // It gets a name of its own first. Whatever happens after that, both of them are there.
    let short = regex!(r" \(\d+\)$").replace(&name, "");
    let mut file = (2..).map(|i| of.with_file_name(format!("{short} ({i}).mp4"))).find(|file| !file.exists()).unwrap_or_default();
    moved(new, &file)?;
    let mut done = false;
    if instead {
        // In the gallery it stays where the clip was.
        if let Some(time) = about.and_then(|about| about.modified().ok()) { let _ = File::options().write(true).open(&file).and_then(|file| file.set_modified(time)); }
        for attempt in 0..30 { if !of.exists() { break } if attempt > 0 { pause(100) } recycle(&[of.to_path_buf()]) }
        done = !of.exists() && moved(&file, of).is_ok();
        if done { file = of.to_path_buf() }
    }
    if let Err(error) = note_in(&file, &facts, book) { log::warn(&format!("Clips: {error}")) }
    Ok(json!({ "file": file, "instead": done }))
}

/// A name Windows takes.
fn clean(name: &str) -> String {
    let name: String = name.chars().map(|sign| if sign.is_control() || "<>:\"/\\|?*".contains(sign) { ' ' } else { sign }).collect();
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect();
    let name = name.trim_matches(['.', ' ']);
    // These mean devices, whatever comes after them.
    if regex!(r"(?i)^(con|prn|aux|nul|com\d|lpt\d)(\.|$)").is_match(name) { format!("{name}_") } else { name.into() }
}

/// Opens the folder with this clip selected.
pub fn show(file: &str) -> Out {
    let file = known(file)?;
    shell::start(&shell::Program { file: "explorer.exe".into(), arguments: format!("/select,\"{}\"", file.display()), ..Default::default() })
}

/// Moves clips into the recycle bin. Returns how many could not be moved.
pub fn delete(files: &[Value]) -> Out<Value> {
    let mut left: Vec<PathBuf> = files.iter().filter_map(|file| known(&file.words()).ok()).collect();
    // The player or a virus scanner can hold one for a moment.
    for attempt in 0..15 {
        if left.is_empty() { break }
        if attempt > 0 { pause(100) }
        recycle(&left);
        left.retain(|file| file.exists());
    }
    Ok(left.len().into())
}

/// Checks must not fill somebody's recycle bin.
#[cfg(test)]
fn recycle(files: &[PathBuf]) { for file in files { let _ = std::fs::remove_file(file); } }
#[cfg(not(test))]
fn recycle(files: &[PathBuf]) {
    #[cfg(any(debug_assertions, feature = "checks"))]
    if paths::own_roblox() { for file in files { let _ = std::fs::remove_file(file); } return }
    shell::recycle(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn part(name: &[u8; 4], inside: &[u8]) -> Vec<u8> { [&(inside.len() as u32 + 8).to_be_bytes()[..], name, inside].concat() }
    fn length(data: &[u8]) -> Option<f64> {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let file = std::env::temp_dir().join(format!("caliburn length {} {}.mp4", std::process::id(), COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::write(&file, data).unwrap();
        let long = seconds(&file);
        std::fs::remove_file(&file).unwrap();
        long
    }
    #[test]
    fn tags_games() {
        for (game, tag) in [("Blox Fruits", "Blox Fruits"), ("[UPDATE 5] 🍉 Blox Fruits", "Blox Fruits"), ("Grow a Garden 🌶️ [EASTER]", "Grow a Garden"), ("(UPD) Anime Vanguards!", "Anime Vanguards!"), ("[🔥]", ""), ("[Alpha]", "[Alpha]"), ("Roblox", ""), ("Пример 2", "Пример 2"), ("- Deepwoken: Verse 2 |", "Deepwoken: Verse 2")] { assert_eq!(tag_of(game), tag, "{game}") }
    }
    /// Nothing is ever lost: the new one is there before the old one goes.
    #[test]
    fn keeps_edited_videos() {
        let folder = std::env::temp_dir().join(format!("caliburn keep {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (book, clip, new) = (folder.join("book.json"), folder.join("Best win.mp4"), folder.join("Edit 2027-01-02 03-00-00.unfinished"));
        let facts = Facts { program: ROBLOX.into(), game: "Roblox".into(), tag: "Jailbreak".into() };
        let time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000);
        std::fs::write(&clip, "old").unwrap();
        File::options().write(true).open(&clip).unwrap().set_modified(time).unwrap();
        note_in(&clip, &facts, &book).unwrap();
        let known = |file: &Path| read(&book).get(&mark(&file.metadata().unwrap())).map(Facts::read);
        let keep = |of: &Path, text: &str, instead: bool| { std::fs::write(&new, text).unwrap(); let kept = keep_in(&new, of, instead, &book, &[]).unwrap(); assert!(!new.exists()); (PathBuf::from(kept["file"].words()), kept["instead"] == true) };

        let (second, instead) = keep(&clip, "first edit", false);
        assert_eq!((second.file_name().unwrap().to_str().unwrap(), instead, known(&second)), ("Best win (2).mp4", false, Some(facts.clone())), "a new one with the same game and tag");
        assert_eq!(std::fs::read_to_string(&clip).unwrap(), "old");
        assert!(second.metadata().unwrap().modified().unwrap() > time, "it is the newest");
        assert_eq!(keep(&second, "x", false).0.file_name().unwrap(), "Best win (3).mp4", "the numbers go on");

        assert_eq!(keep(&clip, "second edit", true), (clip.clone(), true));
        assert_eq!((std::fs::read_to_string(&clip).unwrap().as_str(), known(&clip), clip.metadata().unwrap().modified().unwrap()), ("second edit", Some(facts.clone()), time), "instead of the old one, at its place");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 4);

        // Somebody deleted the clip meanwhile.
        std::fs::remove_file(&clip).unwrap();
        assert_eq!(keep(&clip, "third edit", true), (clip.clone(), true));
        // Somebody holds it. Then the new one is kept beside it.
        use std::os::windows::fs::OpenOptionsExt;
        let held = File::options().read(true).share_mode(3).open(&clip).unwrap();
        let (beside, instead) = keep(&clip, "fourth edit", true);
        assert!(!instead && beside.file_name().unwrap() == "Best win (4).mp4" && std::fs::read_to_string(&beside).unwrap() == "fourth edit");
        drop(held);
        assert_eq!(std::fs::read_to_string(&clip).unwrap(), "third edit");
        std::fs::remove_dir_all(folder).unwrap();
    }
    /// When the list can't be read for a moment, nothing of it is lost.
    #[test]
    fn keeps_the_list() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = std::env::temp_dir().join(format!("caliburn list {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (book, one, two) = (folder.join("book.json"), folder.join("one.mp4"), folder.join("two.mp4"));
        for (file, text) in [(&one, "1"), (&two, "22")] { std::fs::write(file, text).unwrap() }
        note_in(&one, &Facts::roblox("Jailbreak"), &book).unwrap();
        let held = File::options().read(true).share_mode(0).open(&book).unwrap();
        assert!(note_in(&two, &Facts::roblox("Arsenal"), &book).is_err());
        drop(held);
        note_in(&two, &Facts::roblox("Arsenal"), &book).unwrap();
        assert_eq!(read(&book).len(), 2);
        std::fs::remove_dir_all(folder).unwrap();
    }
    #[test]
    fn names_for_windows() {
        for (name, file) in [("Best win", "Best win"), (" a  b. ", "a b"), (r"..\..\x", "x"), ("a/b:c?", "a b c"), ("nul", "nul_"), ("com1.mp4", "com1.mp4_"), ("console", "console"), (" . ", "")] { assert_eq!(clean(name), file, "{name}") }
    }
    #[test]
    fn reads_the_length() {
        let old = |scale: u32, long: u32| part(b"mvhd", &[&[0u8; 12][..], &scale.to_be_bytes(), &long.to_be_bytes(), &[0; 80]].concat());
        let new = part(b"mvhd", &[&[1, 0, 0, 0][..], &[0; 16], &1000u32.to_be_bytes(), &90_500u64.to_be_bytes(), &[0; 80]].concat());
        let (kind, video) = (part(b"ftyp", b"isom0000"), part(b"mdat", &[7; 5000]));
        assert_eq!(length(&[&kind[..], &video, &part(b"moov", &old(600, 18_000))].concat()), Some(30.0), "at the end");
        assert_eq!(length(&[&kind[..], &part(b"moov", &[part(b"free", b"xx"), new].concat()), &video].concat()), Some(90.5), "at the start, the newer kind");
        let large = [&1u32.to_be_bytes()[..], b"mdat", &5016u64.to_be_bytes(), &[7; 5000]].concat();
        assert_eq!(length(&[&large[..], &part(b"moov", &old(1000, 5000))].concat()), Some(5.0), "after a large part");
        for broken in [&b""[..], b"abc", &[0; 40], &kind, &video[..900], &part(b"moov", &old(0, 5)), &part(b"moov", &[]), &[0, 0, 0, 3, b'm', b'd', b'a', b't', 0, 0]] { assert_eq!(length(broken), None, "{broken:?}") }
    }
}
