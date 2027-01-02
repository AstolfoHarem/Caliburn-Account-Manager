//! The languages of the app. Texts are written in English everywhere and translated when they are drawn.
//!
//! A file in `assets/lang` holds one text per line: English, a tab, the translation. `{n}` stands for a number, `{}` for a name that
//! stays as it is, `{t}` for a piece with a translation of its own. A digit in the braces tells which piece of the English text it is,
//! for languages with another order. Russian counts with three forms: for 1, for 2 to 4, and for more.
windows::core::link!("kernel32.dll" "system" fn GetUserDefaultUILanguage() -> u16);

use std::{borrow::Cow, cell::RefCell, collections::HashMap, rc::Rc};

/// Code, own name, texts, and the number Windows has for it.
type Known = (&'static str, &'static str, &'static str, u16);
pub const LANGUAGES: [Known; 7] = [
    ("en", "English", "", 0x09), ("es", "Español", include_str!("../../assets/lang/es.txt"), 0x0A), ("pt", "Português (Brasil)", include_str!("../../assets/lang/pt.txt"), 0x16),
    ("fr", "Français", include_str!("../../assets/lang/fr.txt"), 0x0C), ("de", "Deutsch", include_str!("../../assets/lang/de.txt"), 0x07),
    ("ru", "Русский", include_str!("../../assets/lang/ru.txt"), 0x19), ("id", "Bahasa Indonesia", include_str!("../../assets/lang/id.txt"), 0x21),
];
/// Stands before a text of the user, like the name of a group, that must not be translated.
const OWN: char = '\u{2060}';
pub fn own(text: &str) -> String { format!("{OWN}{text}") }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind { Name, Number, Text }
/// A text with changing pieces: what stands around them, and the same for each form of the translation, with the numbers of the pieces.
struct Pattern { around: Vec<&'static str>, kinds: Vec<Kind>, forms: Vec<Vec<(&'static str, Option<usize>)>> }
#[derive(Default)]
struct Table { code: &'static str, whole: HashMap<&'static str, &'static str>, patterns: Vec<Pattern>, seen: HashMap<String, Rc<str>> }
thread_local!(static NOW: RefCell<Table> = RefCell::new(Table { code: "en", ..Default::default() }));

/// Splits a text at its placeholders. Each comes with its kind and, when it has one, its number.
fn pieces(text: &'static str) -> Vec<(&'static str, Option<(Kind, Option<usize>)>)> {
    let (mut out, mut rest) = (vec![], text);
    while let Some(a) = rest.find('{') {
        let Some(b) = rest[a..].find('}').map(|b| a + b) else { break };
        let name = &rest[a + 1..b];
        let digit = name.trim_start_matches(['n', 't']).parse::<usize>().ok().map(|d| d - 1);
        out.push((&rest[..a], Some((if name.starts_with('n') { Kind::Number } else if name.starts_with('t') { Kind::Text } else { Kind::Name }, digit))));
        rest = &rest[b + 1..]
    }
    out.push((rest, None));
    out
}
impl Pattern {
    fn read(english: &'static str, other: &'static str) -> Pattern {
        let from = pieces(english);
        Pattern {
            around: from.iter().map(|x| x.0).collect(), kinds: from.iter().filter_map(|x| x.1.map(|k| k.0)).collect(),
            forms: other.split('|').map(|form| pieces(form).into_iter().enumerate().map(|(i, (text, piece))| (text, piece.map(|(_, digit)| digit.unwrap_or(i)))).collect()).collect(),
        }
    }
    /// The pieces of a text that fits.
    fn pieces<'a>(&self, text: &'a str) -> Option<Vec<&'a str>> {
        let mut rest = text.strip_prefix(self.around[0])?;
        let mut out = Vec::with_capacity(self.kinds.len());
        for (i, kind) in self.kinds.iter().enumerate() {
            let after = self.around[i + 1];
            let end = if i + 1 == self.kinds.len() { rest.len().checked_sub(after.len()).filter(|end| rest.is_char_boundary(*end) && rest[*end..] == *after)? } else { rest.find(after)? };
            let piece = &rest[..end];
            if piece.is_empty() || *kind == Kind::Number && !is_number(piece) { return None }
            out.push(piece);
            rest = &rest[end + after.len()..]
        }
        Some(out)
    }
}
fn is_number(text: &str) -> bool { let t = text.trim_end_matches(['K', 'M', 'B']); t.starts_with(|c: char| c.is_ascii_digit()) && t.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',')) }
/// Which form goes with a number, for languages with three.
fn form(number: &str) -> usize {
    let Ok(n) = number.replace(',', "").parse::<u64>() else { return if number.contains('.') { 1 } else { 2 } };
    match (n % 10, n % 100) { (1, x) if x != 11 => 0, (2..=4, x) if !(12..=14).contains(&x) => 1, _ => 2 }
}
impl Table {
    fn new(code: &str) -> Table {
        let known = LANGUAGES.iter().find(|l| l.0 == code).unwrap_or(&LANGUAGES[0]);
        let mut table = Table { code: known.0, ..Default::default() };
        for (english, other) in known.2.lines().filter_map(|l| l.split_once('\t')) { if english.contains('{') { table.patterns.push(Pattern::read(english, other)) } else { table.whole.insert(english, other); } }
        // The most exact one comes first.
        table.patterns.sort_by_key(|p| std::cmp::Reverse(p.around.iter().map(|x| x.len()).sum::<usize>()));
        table
    }
    fn find(&self, text: &str) -> Option<String> {
        if let Some(found) = self.whole.get(text) { return Some((*found).to_owned()) }
        for p in &self.patterns {
            let Some(parts) = p.pieces(text) else { continue };
            let number = p.kinds.iter().position(|k| *k == Kind::Number);
            let form = &p.forms[if p.forms.len() == 3 { form(number.map_or("", |i| parts[i])) } else { 0 }];
            return Some(form.iter().fold(String::new(), |mut out, (text, piece)| {
                out += text;
                if let Some(i) = piece { out += &if p.kinds[*i] == Kind::Text { self.part(parts[*i]) } else { parts[*i].to_owned() } }
                out
            }))
        }
        // Lists and texts with something added. One part that is known is enough.
        ["\n", " · ", ": ", ". ", ", "].iter().find_map(|between| {
            if !text.contains(between) { return None }
            let parts: Vec<Option<String>> = text.split(between).map(|x| self.find(x)).collect();
            if parts.iter().all(Option::is_none) { return None }
            Some(text.split(between).zip(parts).map(|(x, new)| new.unwrap_or(x.to_owned())).collect::<Vec<_>>().join(between))
        })
    }
    /// A piece inside a text. It may stand there with a small letter.
    fn part(&self, text: &str) -> String { self.find(text).or_else(|| self.find(&big(text))).unwrap_or(text.to_owned()) }
}
fn big(text: &str) -> String { let mut all = text.chars(); all.next().map_or(String::new(), |first| first.to_uppercase().chain(all).collect()) }

/// Changes the language. Empty means the one Windows uses.
pub fn choose(code: &str) {
    let code = if code.is_empty() { of_windows() } else { code };
    NOW.with_borrow_mut(|now| if now.code != code { *now = Table::new(code) })
}
fn of_windows() -> &'static str {
    let number = unsafe { GetUserDefaultUILanguage() } & 0x3FF;
    LANGUAGES.iter().find(|l| l.3 == number).map_or("en", |l| l.0)
}
/// A text in the language of the app.
pub fn tr(text: &str) -> Cow<'_, str> {
    if let Some(rest) = text.strip_prefix(OWN) && !rest.contains(OWN) { return Cow::Borrowed(rest) }
    let new = NOW.with_borrow_mut(|now| {
        if now.code == "en" || text.len() < 2 { return None }
        if let Some(seen) = now.seen.get(text) { return Some(seen.to_string()) }
        let found = now.find(text);
        #[cfg(debug_assertions)]
        if found.is_none() { note_missing(text) }
        if now.seen.len() > 4000 { now.seen.clear() }
        now.seen.insert(text.to_owned(), found.as_deref().unwrap_or(text).into());
        found
    });
    match new { Some(x) if x.contains(OWN) => Cow::Owned(x.replace(OWN, "")), Some(x) => Cow::Owned(x), None if text.contains(OWN) => Cow::Owned(text.replace(OWN, "")), None => Cow::Borrowed(text) }
}
/// Whether a text, or what it is called in the language of the app, has these letters. Both are small already.
pub fn has(text: &str, letters: &str) -> bool { text.to_lowercase().contains(letters) || tr(text).to_lowercase().contains(letters) }

/// Writes down what has no translation yet, for the pictures of the example window.
#[cfg(debug_assertions)]
fn note_missing(text: &str) {
    use std::io::Write;
    let Ok(file) = std::env::var("CALIBURN_MISSING") else { return };
    if !text.contains(OWN) && text.chars().any(char::is_alphabetic) && let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(file) { _ = writeln!(file, "{}", text.replace('\n', "\\n")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(text: &'static str) -> Vec<Kind> { let mut all: Vec<Kind> = pieces(text).into_iter().filter_map(|x| x.1.map(|k| k.0)).collect(); all.sort_by_key(|k| *k as u8); all }
    #[test]
    fn languages_are_complete() {
        let all: Vec<Vec<(&str, &str)>> = LANGUAGES[1..].iter().map(|l| l.2.lines().map(|line| line.split_once('\t').expect(line)).collect()).collect();
        let first: Vec<&str> = all[0].iter().map(|x| x.0).collect();
        assert!(first.len() > 1000);
        for (language, lines) in LANGUAGES[1..].iter().zip(&all) {
            assert_eq!(lines.iter().map(|x| x.0).collect::<Vec<_>>(), first, "{} has other texts than {}", language.0, LANGUAGES[1].0);
            let table = Table::new(language.0);
            for (english, other) in lines {
                assert!(!other.trim().is_empty() && other.trim() == *other, "{}: {english}", language.0);
                for form in if english.contains('{') { other.split('|').collect() } else { vec![*other] } { assert_eq!(placeholders(english), placeholders(form), "{}: {english} => {form}", language.0) }
                // Every text finds its own translation and not the one of a similar text.
                let example = |text: &'static str| pieces(text).into_iter().map(|(text, piece)| text.to_owned() + piece.map_or("", |(kind, _)| if kind == Kind::Number { "7" } else { "Zz" })).collect::<String>();
                let form = if english.contains('{') { other.split('|').next_back().unwrap() } else { other };
                assert_eq!(table.find(&example(english)).as_deref(), Some(&*example(form)), "{}", language.0);
            }
        }
    }
    #[test]
    fn texts_with_pieces() {
        let t = |code: &'static str, whole: &[(&'static str, &'static str)]| {
            let mut t = Table { code, ..Default::default() };
            for (a, b) in whole { if a.contains('{') { t.patterns.push(Pattern::read(a, b)) } else { t.whole.insert(a, b); } }
            t.patterns.sort_by_key(|p| std::cmp::Reverse(p.around.iter().map(|x| x.len()).sum::<usize>()));
            t
        };
        let de = t("de", &[("Settings", "Einstellungen"), ("New password", "Neues Passwort"), ("{n} accounts", "{n} Konten"), ("1 account", "1 Konto"), ("{t} removed", "{t} entfernt"), ("Enter {t}", "Fehlt: {t}"), ("Joined {}", "{} beigetreten"), ("{} and its {t} will be removed from {}.", "{t2} und {1} werden von {3} entfernt."), ("just joined", "gerade beigetreten"), ("{n} s", "{n} s")]);
        let find = |text: &str| de.find(text);
        assert_eq!(find("Settings").as_deref(), Some("Einstellungen"));
        assert_eq!(find("1,204 accounts").as_deref(), Some("1,204 Konten"));
        assert_eq!(find("3 accounts removed").as_deref(), Some("3 Konten entfernt"));
        assert_eq!(find("Enter new password").as_deref(), Some("Fehlt: Neues Passwort"));
        assert_eq!(find("Joined Settings").as_deref(), Some("Settings beigetreten"));
        assert_eq!(find("AUT and its 1 account will be removed from Rin.").as_deref(), Some("1 Konto und AUT werden von Rin entfernt."));
        assert_eq!(find("A Universal Time · just joined").as_deref(), Some("A Universal Time · gerade beigetreten"));
        assert_eq!(find("my accounts"), None);
        assert_eq!(find("Something else"), None);
        let ru = t("ru", &[("{n} accounts", "{n} аккаунт|{n} аккаунта|{n} аккаунтов")]);
        for (n, word) in [("2", "аккаунта"), ("5", "аккаунтов"), ("11", "аккаунтов"), ("12", "аккаунтов"), ("21", "аккаунт"), ("1,002", "аккаунта"), ("0", "аккаунтов")] { assert_eq!(ru.find(&format!("{n} accounts")), Some(format!("{n} {word}"))) }
    }
    /// Messages that are put together from a count and a word. No English word may stay in them.
    #[test]
    fn counts_are_translated() {
        let messages = ["# account* expired", "# window* will close, also those not started here.", "# account*", "# day* ago", "# month* ago", "# window* closed", "# window* in the background", "# window* minimized", "# window* arranged",
            "# log* opened", "# cookie* did not work", "# account* added", "3 of # account* added", "# login* updated", "# favorite game*", "# account* removed", "# account* back", "# account* not changed", "# friend request* sent",
            "# user* unblocked", "# expired account* will be skipped.", "# account* without a saved game will be skipped.", "# account* did not start", "# account* started", "Stopped. # account* started", "Forget the saved game of # account*?", "# item*", "# server* not checked",
            "# server* can't be joined", "# duplicate* removed", "# server*, 12 players", "Loading… # server*", "Searched # server*", "# recent game*", "# place*", "# item* missing", "# game*", "# slot*", "# account* will lose this tag.",
            "@Zed moved. Sent # account*", "# account* start again, the next one in 5 s", "Relaunched # account* at 12:30", "# window* at 12:30", "2 windows, 1 without a window", "The login and # stored game* will be removed from this app."];
        let mut wrong = vec![];
        for language in &LANGUAGES[1..] {
            let table = Table::new(language.0);
            for message in messages { for n in [1, 3, 5] {
                let whole = message.replace('#', &n.to_string()).replace('*', if n == 1 { "" } else { "s" });
                let found = table.find(&whole).unwrap_or_default();
                let left = found.split(|c: char| !c.is_alphabetic()).any(|word| ["account", "accounts", "window", "windows", "expired", "started", "added", "removed", "server", "servers", "will", "the", "sent", "next", "closed", "days", "ago", "logs", "game", "games", "places", "open", "at", "of", "items", "players", "opened", "missing", "updated", "without", "back", "work", "background", "slots", "recent"].contains(&word));
                let shared = match language.0 { "de" => ["accounts", "account", "server", "slots", "items", "will"].as_slice(), "id" => &["server", "game"], "fr" | "pt" | "es" => &["slots"], _ => &[] };
                if found.is_empty() || (left && !found.split(|c: char| !c.is_alphabetic()).all(|word| shared.contains(&word) || !message.replace(['#', '*'], "").split(|c: char| !c.is_alphabetic()).any(|w| w.len() > 2 && w == word))) { wrong.push(format!("{}: {whole} => {found}", language.0)) }
            } }
        }
        assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    }
    /// Everything the window for proxies says has its own translation.
    #[test]
    fn proxies_are_translated() {
        let written = include_str!("proxies.rs");
        let texts = regex::Regex::new(r#""((?:[A-Z][A-Za-z ,]*|\{\})[^"]*)""#).unwrap();
        let shown = texts.captures_iter(written).map(|text| text[1].to_owned()).filter(|text| !["{}", "#", "Browser"].contains(&text.as_str()));
        let all: Vec<String> = shown.chain(["Proxy list", "No proxy list could be loaded", "There is no proxy in this text", "proxies.txt could not be read"].map(String::from)).map(|text| text.replace("{}", "7")).collect();
        assert!(all.len() > 40 && all.iter().any(|text| text == "7 of 7 tested"), "{all:?}");
        for language in &LANGUAGES[1..] {
            let table = Table::new(language.0);
            let missing: Vec<&String> = all.iter().filter(|text| table.find(text).is_none()).collect();
            assert!(missing.is_empty(), "{}: {missing:?}", language.0)
        }
    }
    #[test]
    fn themes_are_translated() {
        for language in &LANGUAGES[1..] {
            let table = Table::new(language.0);
            for text in ["Theme", "Mode", "Light", "Dark", "Own colors", "New theme", "Open folder", "Open theme folder", "Create", "Name", "Pictures not shown", "Enter a name", "This name can't be used", "This theme already exists", "This theme is gone"] { assert!(table.find(text).is_some(), "{}: {text}", language.0) }
        }
    }
    #[test]
    fn clips_are_translated() {
        for language in &LANGUAGES[1..] {
            let table = Table::new(language.0);
            for text in ["Saving clip", "Sending clip", "The clip was not saved", "Add Ons", "Clipping", "Clips", "Saved clips", "All games", "Tags", "Tag", "Rename", "Rename clip", "Rename game", "Renamed", "Enter a name", "This clip could not be renamed", "Hotkey", "Press 1 or 2 keys", "Clip length", "Clip quality", "Clip FPS", "Audio", "Game audio", "System audio", "Microphone", "Auto Clipping", "Auto clip events", "Kicks", "Idle kicks", "Disconnects", "Server shutdowns", "Crashes", "Rejoins", "Auto length", "Auto quality", "Send to webhook", "Auto Delete", "After sending", "Game clips", "Gallery", "Other games", "Experimental", "This program can't be added", "1 clip", "7 clips", "No clips yet", "Show in folder", "Mute", "Unmute", "Pause", "Next clip", "Previous clip", "Back 5 seconds", "Forward 5 seconds", "Full screen", "Exit full screen", "This clip can't be played here", "Open with Windows", "Delete this clip?", "Delete 7 clips?", "It goes to the Recycle Bin.", "They go to the Recycle Bin.", "1 clip could not be deleted", "7 clips could not be deleted", "Add game", "Browse", "Select all", "7 selected", "Play", "Open folder", "Speed", "Nothing found", "Loading", "Remove", "Delete clips too", "Your clips are deleted. This cannot be undone.", "Accounts, settings, game storage and clips are deleted. This cannot be undone.", "Uninstall Caliburn Clipping?", "Your clips stay.", "Caliburn Clipping is installed", "Caliburn Clipping is uninstalled", "Clipping is on", "Clip saved", "Nothing to clip yet", "The clip was not saved", "This clip is gone", "The microphone can't be recorded", "The system audio can't be recorded", "This PC can't record clips", "Clipping stopped working", "This add-on is not signed by the maker of the app, so it was not installed", "It is being installed already", "The add-on is still in use. Try again", "Install Caliburn Clipping again", "Add a webhook first", "The download did not work. Try again later"] { assert!(table.find(text).is_some(), "{}: {text}", language.0) }
        }
    }
    #[test]
    fn window_size_is_translated() {
        for language in &LANGUAGES[1..] {
            let table = Table::new(language.0);
            for text in ["Roblox window size", "Width and height", "Auto", "Custom"] { assert!(table.find(text).is_some(), "{}: {text}", language.0) }
        }
    }
    #[test]
    fn cleanup_is_translated() {
        for language in &LANGUAGES[1..] {
            let table = Table::new(language.0);
            for text in ["Roblox cleanup", "Clean up", "Cache", "Old versions", "Logs and crash reports", "Login browsers", "Roblox is open", "Nothing is selected", "412 MB", "3.7 GB", "3.7 GB freed", "412 MB freed"] {
                let found = table.find(text);
                assert!(found.as_ref().is_some_and(|found| !found.contains("freed")), "{}: {text} => {found:?}", language.0)
            }
        }
    }
    #[test]
    fn names_stay() {
        NOW.with_borrow_mut(|now| { *now = Table { code: "de", ..Default::default() }; now.whole.insert("Main", "Haupt"); now.patterns.push(Pattern::read("Joined {}", "{} beigetreten")) });
        assert_eq!(tr("Main"), "Haupt");
        assert_eq!(tr(&own("Main")), "Main");
        assert_eq!(tr(&format!("Joined {}", own("Main"))), "Main beigetreten");
        assert_eq!(tr(&format!("{} x", own("Main"))), "Main x");
        NOW.with_borrow_mut(|now| *now = Table { code: "en", ..Default::default() });
        assert_eq!(tr(&own("Main")), "Main");
    }
}
