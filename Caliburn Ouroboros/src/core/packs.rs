//! Themes: a folder in `Themes` each, with pictures and a `theme.ini` for the colors. Astolfo is also inside the program, so there is always one. The others come next to it.
use super::ini::Ini;
use super::tools::lock;
use super::{Out, paths, problem, settings};
use image::{DynamicImage, RgbaImage, imageops};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

pub const FIRST: &str = "Astolfo";
const COLORS: &str = "theme.ini";
const FOLDER: &str = "Themes";
const KINDS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
/// A bigger file is not opened, a bigger picture is not read.
const LARGEST: u64 = 40 << 20;
const WIDEST: u32 = 12_000;
/// Pictures are kept at most this wide or high.
const KEPT: u32 = 1600;

macro_rules! art { ($($name:literal)*) => { [$(($name, include_bytes!(concat!("../../themes/Astolfo/", $name, ".png")))),*] } }
/// The pictures of a theme, and how they look in Astolfo.
pub static ART: [(&str, &[u8]); 10] = art!("Background-Light" "Background-Dark" "Banner-Light" "Banner-Dark" "Loading-Light" "Loading-Dark" "Chibi" "Face" "Spark" "Icon");

/// These can have another picture for the dark side. It is only there when the theme has one.
pub const DARK: [&str; 2] = ["Chibi-Dark", "Face-Dark"];
/// Every name a picture can have.
fn known_picture(stem: &str) -> bool {
    let (kind, one) = side(stem).unwrap_or((stem, ""));
    let kind = ART.iter().map(|art| side(art.0).map_or(art.0, |side| side.0)).find(|known| known.eq_ignore_ascii_case(kind));
    kind.is_some_and(|kind| one.is_empty() || !matches!(kind, "Spark" | "Icon") && (one.eq_ignore_ascii_case("Light") || one.eq_ignore_ascii_case("Dark")))
}

/// A theme that comes with the app: its name, how big each picture is, and its `theme.ini`. The pictures themselves are not part of the program.
type Ours = (&'static str, &'static [(&'static str, usize)], &'static str);
macro_rules! ours {
    ($theme:literal) => { ours!($theme "Background-Light" "Background-Dark" "Banner-Light" "Banner-Dark" "Loading-Light" "Loading-Dark" "Chibi" "Face" "Spark" "Icon") };
    ($theme:literal $($art:literal)+) => { ($theme, &[$((concat!($art, ".png"), include_bytes!(concat!("../../themes/", $theme, "/", $art, ".png")).len())),+], include_str!(concat!("../../themes/", $theme, "/theme.ini"))) };
}
pub static OURS: [Ours; 5] = [ours!("Astolfo"), ours!("Giselle"), ours!("Juuzou"), ours!("Makima"), ours!("Minimalistic" "Chibi-Light" "Chibi-Dark" "Face-Light" "Face-Dark" "Icon")];

/// The colors a theme can set. The window works out the ones that are missing.
pub const NAMES: [&str; 14] = ["Accent", "Background", "Panel", "Field", "Text", "Faded", "Button", "ButtonText", "Header", "HeaderEnd", "HeaderText", "Good", "Warning", "Bad"];

/// Where a theme is. When nothing can be saved next to the program, the themes that came with it are still there.
pub fn folder(name: &str) -> PathBuf {
    let own = paths::themes().join(name);
    let beside = beside().map(|folder| folder.join(name));
    match beside { Some(beside) if !own.is_dir() && beside.is_dir() => beside, _ => own }
}
fn beside() -> Option<PathBuf> { let folder = paths::app().join(FOLDER); (folder != paths::themes()).then_some(folder) }

/// A name that is one plain folder and nothing else.
fn plain(name: &str) -> bool {
    let first = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&&*first) || first.len() == 4 && (first.starts_with("COM") || first.starts_with("LPT"));
    !name.is_empty() && name.chars().count() <= 40 && !device && !name.starts_with([' ', '.']) && !name.ends_with([' ', '.']) && !name.contains(|x: char| x.is_control() || r#"/\:*?"<>|"#.contains(x))
}

/// The themes in the folder, Astolfo first.
pub fn list() -> Vec<String> {
    let mut names: Vec<String> = [Some(paths::themes()), beside()].into_iter().flatten().flat_map(fs::read_dir).flatten().flatten().filter(|entry| entry.path().is_dir()).filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| plain(name) && !name.eq_ignore_ascii_case(FIRST) && is_theme(name)).take(300).collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup_by_key(|name| name.to_lowercase());
    names.insert(0, FIRST.into());
    names
}
fn is_theme(name: &str) -> bool { folder(name).join(COLORS).is_file() || has_pictures(name) }
/// The star alone does not count.
fn has_pictures(name: &str) -> bool { ["Background", "Banner", "Loading", "Chibi", "Face", "Icon"].iter().any(|kind| ["", "-Light", "-Dark"].iter().any(|side| known_picture(&format!("{kind}{side}")) && file(name, &format!("{kind}{side}")).is_some())) }
/// Whether the loading screen has a picture. Without one it shows the small figure.
pub fn has_loading(name: &str) -> bool { name == FIRST || !has_pictures(name) || find(name, "Loading-Light").is_some() }

/// The theme that is used now. One that is gone counts as Astolfo.
pub fn chosen() -> String {
    let name = settings::get("Interface", "Pack");
    if plain(&name) && is_theme(&name) { name } else { FIRST.into() }
}

// Colors

/// What `theme.ini` says for light or dark, without checking it.
fn values(name: &str, side: &str) -> Vec<(String, String)> {
    let file = folder(name).join(COLORS);
    let text = if fs::metadata(&file).is_ok_and(|about| about.len() < 1 << 20) { paths::read_text(&file).unwrap_or_default() } else if name == FIRST { EXAMPLE.into() } else { return vec![] };
    // Lines above the first section count for both.
    let mut ini = Ini::read(&format!("[Top]\n{text}"));
    ["Top", "Both", side].into_iter().flat_map(|part| ini.section(part).pairs().to_vec()).collect()
}

/// The colors as RRGGBB, and how the background picture lies.
fn read(name: &str, side: &str) -> Value {
    let mut found = Map::new();
    for (key, value) in values(name, side) {
        if let Some(color) = NAMES.iter().find(|color| color.eq_ignore_ascii_case(&key)) {
            let value = value.trim_start_matches('#').to_ascii_uppercase();
            if regex!("^[0-9A-F]{6}$").is_match(&value) { found.insert(color.to_string(), value.into()); }
        } else if let Some(place) = ["BackgroundZoom", "BackgroundX", "BackgroundY"].iter().find(|place| place.eq_ignore_ascii_case(&key)) {
            if let Some(number) = value.trim_end_matches('%').trim().parse::<f64>().ok().filter(|number| number.is_finite()) { found.insert(place.to_string(), number.clamp(0.0, 1000.0).into()); }
        } else if let Some(word) = ["Logo", "Plain"].iter().find(|word| word.eq_ignore_ascii_case(&key)) {
            found.insert(word.to_string(), ["yes", "true", "1", "on"].contains(&&*value.to_ascii_lowercase()).into());
        }
    }
    Value::Object(found)
}

/// Everything the window needs besides the pictures. `stamp` changes with every file.
pub fn view(name: &str) -> Value {
    let (mut light, mut dark) = (read(name, "Light"), read(name, "Dark"));
    if light["Accent"].is_null() || dark["Accent"].is_null() {
        let color = main_color(name);
        for part in [&mut light, &mut dark] { if part["Accent"].is_null() && let Some(color) = &color { part["Accent"] = color.clone().into() } }
    }
    json!({ "name": name, "light": light, "dark": dark, "odd": odd(name), "stamp": stamp(name) })
}
/// Files with the name of a picture that can't be read.
fn odd(name: &str) -> Vec<String> {
    use std::io::Read;
    let readable = |file: &Path| {
        let mut start = vec![];
        fs::File::open(file).is_ok_and(|file| file.take(64).read_to_end(&mut start).is_ok()) && image::guess_format(&start).is_ok_and(|format| format.reading_enabled()) && file.extension().is_some_and(|kind| KINDS.iter().any(|known| kind.eq_ignore_ascii_case(known)))
    };
    let mut names: Vec<String> = fs::read_dir(folder(name)).into_iter().flatten().flatten().take(500).map(|entry| entry.path()).filter(|file| file.is_file() && file.file_stem().is_some_and(|stem| known_picture(&stem.to_string_lossy())) && !readable(file)).map(|file| paths::file_name(&file)).collect();
    names.sort();
    names
}

/// A file that is still the one that came with the app. For Astolfo nothing has to be read then, and writing the folder changes nothing.
fn untouched(theme: &str, file: &Path, size: u64) -> bool {
    let name = paths::file_name(file);
    let Some((_, pictures, colors)) = OURS.iter().find(|ours| ours.0.eq_ignore_ascii_case(theme)) else { return false };
    // The explanation in it can be from another version.
    let said = |text: &str| text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with(';')).collect::<Vec<_>>().join("\n");
    if name.eq_ignore_ascii_case(COLORS) { return size < 1 << 20 && paths::read_text(file).is_ok_and(|text| said(&text) == said(colors)) }
    pictures.iter().any(|(picture, wanted)| *wanted as u64 == size && name == *picture)
}
fn stamp(name: &str) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    let mut files: Vec<_> = fs::read_dir(folder(name)).into_iter().flatten().flatten().take(500).filter_map(|entry| { let about = entry.metadata().ok()?; Some((entry.file_name(), about.len(), about.modified().ok())) }).filter(|(file, size, _)| name != FIRST || !untouched(FIRST, &folder(name).join(file), *size)).collect();
    files.sort();
    files.hash(&mut hash);
    format!("{name} {:x}", hash.finish())
}

/// The color that is most of a theme's picture, for a theme that names none.
fn main_color(name: &str) -> Option<String> {
    static KNOWN: Mutex<(String, Option<String>)> = Mutex::new((String::new(), None));
    let stamp = stamp(name);
    { let known = lock(&KNOWN); if known.0 == stamp { return known.1.clone() } }
    let small = ["Chibi", "Face", "Background-Light", "Background-Dark"].iter().find_map(|art| {
        let picture = find(name, art).and_then(|file| open(&file));
        if name == FIRST { picture.or_else(|| inside(art).map(DynamicImage::ImageRgba8)) } else { picture }
    }).map(|picture| picture.thumbnail(96, 96).into_rgba8());
    let color = small.and_then(|picture| strongest(&picture));
    *lock(&KNOWN) = (stamp, color.clone());
    color
}
fn strongest(picture: &RgbaImage) -> Option<String> {
    // Strong colors count more. Neighbors on the color wheel belong together.
    let mut parts = [[0f32; 4]; 24];
    for [r, g, b, a] in picture.pixels().map(|pixel| pixel.0) {
        let (high, low) = (r.max(g).max(b) as f32, r.min(g).min(b) as f32);
        let strong = if high > 0.0 { (high - low) / high } else { 0.0 };
        if a < 128 || high < 70.0 || strong < 0.28 { continue }
        let (r, g, b, wide) = (r as f32, g as f32, b as f32, high - low);
        let hue = if high == r { (g - b) / wide } else if high == g { 2.0 + (b - r) / wide } else { 4.0 + (r - g) / wide };
        let part = &mut parts[(hue.rem_euclid(6.0) * 4.0) as usize % 24];
        let weight = strong * strong * high;
        for (sum, value) in part.iter_mut().zip([r, g, b, 1.0]) { *sum += value * weight }
    }
    let near = |i: usize, k: usize| parts[(i + 23) % 24][k] * 0.5 + parts[i][k] + parts[(i + 1) % 24][k] * 0.5;
    let best = (0..24).max_by(|a, b| near(*a, 3).total_cmp(&near(*b, 3)))?;
    let weight = near(best, 3);
    // A few colored dots do not make a color.
    if weight < picture.pixels().len() as f32 * 2.0 { return None }
    Some([0, 1, 2].map(|k| format!("{:02X}", (near(best, k) / weight).round() as u8)).concat())
}

// Pictures

/// "Banner-Dark" is a Banner, and for the dark side.
fn side(art: &str) -> Option<(&str, &str)> { art.split_once('-') }
fn file(name: &str, art: &str) -> Option<PathBuf> { let folder = folder(name); KINDS.iter().map(|kind| folder.join(format!("{art}.{kind}"))).find(|file| file.is_file()) }

/// The file for a picture, or the one that takes its place.
fn find(name: &str, art: &str) -> Option<PathBuf> {
    if DARK.contains(&art) { return file(name, art) }
    if name == FIRST {
        let file = file(name, art).or_else(|| file(name, side(art)?.0)).or_else(|| file(name, &format!("{art}-Light")))?;
        let size = fs::metadata(&file).ok()?.len();
        return (!untouched(FIRST, &file, size)).then_some(file)
    }
    const WIDE: [&str; 3] = ["Background", "Loading", "Banner"];
    let wide = |kinds: [&'static str; 3], one: &str| {
        let other = if one == "Light" { "Dark" } else { "Light" };
        kinds.into_iter().find_map(|kind| file(name, &format!("{kind}-{one}")).or_else(|| file(name, kind)).or_else(|| file(name, &format!("{kind}-{other}"))))
    };
    let small = |kinds: [&'static str; 3]| kinds.into_iter().find_map(|kind| file(name, kind).or_else(|| file(name, &format!("{kind}-Light"))).or_else(|| file(name, &format!("{kind}-Dark")))).or_else(|| wide(WIDE, "Light"));
    match (side(art), art) {
        (Some(("Background", one)), _) => wide(WIDE, one),
        (Some(("Loading", one)), _) => wide(["Loading", "Background", "Banner"], one),
        (Some((_, one)), _) => wide(["Banner", "Background", "Loading"], one),
        (None, "Chibi") => small(["Chibi", "Face", "Icon"]),
        (None, "Face") => small(["Face", "Chibi", "Icon"]),
        (None, "Icon") => small(["Icon", "Chibi", "Face"]),
        _ => file(name, art),
    }
}

/// One picture can stand in for many. While a theme is loaded, every file is read once.
type Opened = HashMap<PathBuf, Arc<OnceLock<Option<DynamicImage>>>>;
static OPENED: Mutex<Option<Opened>> = Mutex::new(None);
pub fn remember() { *lock(&OPENED) = Some(HashMap::new()) }
pub fn forget() { *lock(&OPENED) = None }
fn open(file: &Path) -> Option<DynamicImage> {
    let known = lock(&OPENED).as_mut().map(|all| all.entry(file.to_owned()).or_default().clone());
    match known { Some(known) => known.get_or_init(|| read_picture(file)).clone(), None => read_picture(file) }
}
fn read_picture(file: &Path) -> Option<DynamicImage> {
    if fs::metadata(file).ok()?.len() > LARGEST { return None }
    let mut reader = image::ImageReader::open(file).ok()?.with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(WIDEST), Some(WIDEST), Some(512 << 20));
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    Some(if picture.width().max(picture.height()) > KEPT { picture.thumbnail(KEPT, KEPT) } else { picture })
}
fn inside(art: &str) -> Option<RgbaImage> {
    let picture = image::load_from_memory(ART.iter().find(|entry| entry.0 == art)?.1).ok()?;
    Some(if picture.width().max(picture.height()) > KEPT { picture.thumbnail(KEPT, KEPT) } else { picture }.into_rgba8())
}

/// A picture of a theme, and whether it is the one from inside the program. A theme without any pictures shows the ones of Astolfo.
pub fn picture(name: &str, art: &str) -> Option<(RgbaImage, bool)> {
    if let Some(picture) = find(name, art).and_then(|file| open(&file)) { return Some((fit(art, picture.into_rgba8()), false)) }
    // The star has the shape of the app, everything else would show Astolfo in another theme.
    if name == FIRST || art == "Spark" || !has_pictures(name) { inside(art).map(|picture| (picture, true)) } else { None }
}

/// Two pictures of a theme with the same source look the same and only have to be kept once.
pub fn source(name: &str, art: &str) -> String {
    let shape = match side(art).map_or(art, |side| side.0) { "Banner" => "Banner", "Spark" => "Spark", "Face" => "Face", "Chibi" | "Icon" => "Chibi", _ => "" };
    match find(name, art) { Some(file) => format!("{shape} {}", file.display()), None => art.to_owned() }
}

/// Gives a picture the shape its place needs.
fn fit(art: &str, picture: RgbaImage) -> RgbaImage {
    let (w, h) = picture.dimensions();
    if w == 0 || h == 0 { return picture }
    match side(art).map_or(art, |side| side.0) {
        "Banner" => banner(picture),
        "Spark" => small(padded(picture), 128),
        "Face" => small(square(&picture), 256),
        // A cut-out figure stays whole, a full picture becomes round.
        "Chibi" | "Icon" => if clear(&picture) { small(padded(picture), 256) } else { round(small(square(&picture), 256)) },
        _ => picture,
    }
}
fn small(picture: RgbaImage, largest: u32) -> RgbaImage { if picture.width() > largest { imageops::resize(&picture, largest, largest, imageops::FilterType::CatmullRom) } else { picture } }
/// Whether something can be seen through at the corners.
fn clear(picture: &RgbaImage) -> bool { let (w, h) = (picture.width() - 1, picture.height() - 1); [(0, 0), (w, 0), (0, h), (w, h)].iter().any(|(x, y)| picture.get_pixel(*x, *y).0[3] < 128) }
fn padded(picture: RgbaImage) -> RgbaImage {
    let (w, h) = picture.dimensions();
    if w == h { return picture }
    let mut whole = RgbaImage::new(w.max(h), w.max(h));
    let (x, y) = ((w.max(h) - w) / 2, (w.max(h) - h) / 2);
    imageops::replace(&mut whole, &picture, x as i64, y as i64);
    whole
}
/// The middle. Of a high picture the upper part, where the face is.
fn square(picture: &RgbaImage) -> RgbaImage {
    let (w, h) = picture.dimensions();
    let s = w.min(h);
    imageops::crop_imm(picture, (w - s) / 2, (h - s) / 6, s, s).to_image()
}
fn round(mut picture: RgbaImage) -> RgbaImage {
    let half = picture.width() as f32 / 2.0;
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        let far = ((x as f32 + 0.5 - half).powi(2) + (y as f32 + 0.5 - half).powi(2)).sqrt();
        pixel.0[3] = (pixel.0[3] as f32 * (half - far + 0.5).clamp(0.0, 1.0)) as u8;
    }
    picture
}
/// Banners are long and stand on the right. A shorter picture keeps its size there and fades out to the left.
fn banner(picture: RgbaImage) -> RgbaImage {
    const LONG: f32 = 840.0 / 214.0;
    const SHORT: f32 = 2.2;
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    if w / h >= LONG - 0.3 { return picture }
    let picture = if w / h < SHORT { let part = w / SHORT; imageops::crop_imm(&picture, 0, ((h - part) * 0.2) as u32, picture.width(), (part as u32).max(1)).to_image() } else { picture };
    let high = picture.height().clamp(1, 320);
    let wide = ((picture.width() as f32 * high as f32 / picture.height() as f32) as u32).max(1);
    let mut picture = if picture.height() == high { picture } else { imageops::resize(&picture, wide, high, imageops::FilterType::CatmullRom) };
    let soft = picture.width() as f32 * 0.38;
    for (x, _, pixel) in picture.enumerate_pixels_mut() { let t = (x as f32 / soft).min(1.0); pixel.0[3] = (pixel.0[3] as f32 * t * t * (3.0 - 2.0 * t)) as u8 }
    let mut whole = RgbaImage::new(((high as f32 * LONG) as u32).max(picture.width()), high);
    let x = whole.width() - picture.width();
    imageops::replace(&mut whole, &picture, x as i64, 0);
    whole
}

/// A small picture of a theme for the list. The address is "theme:", its stamp, which starts with the name.
pub fn sample(stamp: &str) -> Option<Vec<u8>> {
    let mut bytes = std::io::Cursor::new(vec![]);
    let name = stamp.rsplit_once(' ')?.0;
    if name != FIRST && !(plain(name) && is_theme(name)) { return None }
    small(picture(name, "Face")?.0, 96).write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    Some(bytes.into_inner())
}

// The folder

/// `theme.ini` of Astolfo, which explains itself.
const EXAMPLE: &str = include_str!("../../themes/Astolfo/theme.ini");
fn lines(text: &str) -> String { text.replace("\r\n", "\n").replace('\n', "\r\n") }
/// The same explanation for a new theme. Its colors come from the pictures until one is written down.
fn template(name: &str) -> String {
    let help = EXAMPLE.split("[Both]").next().unwrap_or("").split_once('\n').map_or("", |parts| parts.1);
    lines(&format!("; {name}\n{help}[Both]\nAccent=\n\n[Light]\n\n[Dark]\n"))
}

/// Puts Astolfo into the folder, as an example to copy. Files that are there stay as they are.
pub fn prepare() -> Out {
    let folder = paths::themes().join(FIRST);
    if folder.is_dir() { return Ok(()) }
    fs::create_dir_all(&folder)?;
    for (art, bytes) in ART { paths::write_safely(&folder.join(format!("{art}.png")), bytes)? }
    paths::write_safely(&folder.join(COLORS), lines(EXAMPLE).as_bytes())
}

/// For installing and updating: whether a file belongs to a theme that somebody changed or made. Such a theme stays as it is.
pub fn stays(app: &Path, file: &Path) -> bool {
    let parts: Vec<String> = file.iter().map(|part| part.to_string_lossy().into_owned()).collect();
    let [top, theme, _] = &parts[..] else { return false };
    top.eq_ignore_ascii_case(FOLDER) && fs::read_dir(app.join(top).join(theme)).into_iter().flatten().flatten().any(|entry| !entry.metadata().is_ok_and(|about| about.is_file() && untouched(theme, &entry.path(), about.len())))
}
/// How much room the themes need that come next to the program.
pub fn size() -> u64 { OURS[1..].iter().flat_map(|ours| ours.1).map(|picture| picture.1 as u64).sum() }
/// For removing the app: deletes the themes that came with it. Changed files stay.
pub fn remove_ours(app: &Path) {
    let themes = app.join(FOLDER);
    for (theme, ..) in OURS {
        let folder = themes.join(theme);
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() { if entry.metadata().is_ok_and(|about| about.is_file() && untouched(theme, &entry.path(), about.len())) { let _ = fs::remove_file(entry.path()); } }
        // Only works when nothing is left inside.
        let _ = fs::remove_dir(&folder);
    }
    let _ = fs::remove_dir(&themes);
}

/// A new theme with its folder. The pictures are up to the person.
pub fn create(name: &str) -> Out<String> {
    let name = name.trim();
    if name.is_empty() { return problem("Enter a name") }
    if !plain(name) { return problem("This name can't be used") }
    if folder(name).exists() || name.eq_ignore_ascii_case(FIRST) { return problem("This theme already exists") }
    fs::create_dir_all(folder(name))?;
    paths::write_safely(&folder(name).join(COLORS), template(name).as_bytes())?;
    Ok(name.into())
}

/// The names and what the chosen one looks like.
pub fn all() -> Value { json!({ "themes": list().iter().map(|name| json!({ "name": name, "stamp": stamp(name) })).collect::<Vec<_>>(), "pack": view(&chosen()) }) }
/// Only for a name from the list.
pub fn one(name: &str) -> Out<Value> { if name == FIRST || plain(name) && is_theme(name) { Ok(view(name)) } else { problem("This theme is gone") } }

#[cfg(test)]
pub mod checks {
    use super::*;
    use super::super::tools::Json;
    pub fn names_explained() -> bool { EXAMPLE.contains(&format!("; Colors: {}", NAMES.join(", "))) }
    pub fn allowed(name: &str) -> bool { plain(name) }
    pub fn color(picture: &RgbaImage) -> Option<String> { strongest(picture) }
    pub fn has(value: &Value, side: &str, name: &str) -> String { value[side][name].words() }
}
