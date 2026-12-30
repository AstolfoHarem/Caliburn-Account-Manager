//! Colors of themes. Every fixed color in the window is written as it looks in Astolfo and moved from there: pink ones like the accent, dark and grey ones like the background.
use super::paint::{Pal, raw, rawa};
use egui::Color32;
use serde_json::Value;
use std::{cell::RefCell, collections::HashMap, hash::{BuildHasherDefault, Hasher}};

/// The accent of the light and of the dark side of Astolfo, and its background.
const LIGHT: u32 = 0xff95b9;
const DARK: u32 = 0xff80b3;
const BASE: u32 = 0x1d131e;
const PANEL: u32 = 0x261b27;

/// Lightness, and how much red and blue, the way eyes see it (Oklab).
#[derive(Clone, Copy, PartialEq, Debug)]
struct Seen { l: f32, a: f32, b: f32 }
impl Seen {
    fn of(c: u32) -> Seen {
        let part = |shift: u32| { let x = (c >> shift & 255) as f32 / 255.0; if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } };
        let (r, g, b) = (part(16), part(8), part(0));
        let l = (0.41222147 * r + 0.53633254 * g + 0.05144599 * b).cbrt();
        let m = (0.2119035 * r + 0.6806995 * g + 0.10739696 * b).cbrt();
        let s = (0.08830246 * r + 0.28171884 * g + 0.6299787 * b).cbrt();
        Seen { l: 0.21045426 * l + 0.7936178 * m - 0.004072047 * s, a: 1.9779985 * l - 2.4285922 * m + 0.4505937 * s, b: 0.025904037 * l + 0.78277177 * m - 0.80867577 * s }
    }
    fn size(self) -> f32 { self.a.hypot(self.b) }
    fn exact(self) -> [f32; 3] {
        let l = (self.l + 0.39633778 * self.a + 0.21580376 * self.b).powi(3);
        let m = (self.l - 0.10556135 * self.a - 0.06385417 * self.b).powi(3);
        let s = (self.l - 0.08948418 * self.a - 1.2914855 * self.b).powi(3);
        [4.0767417 * l - 3.3077116 * m + 0.23096994 * s, -1.268438 * l + 2.6097574 * m - 0.34131938 * s, -0.0041960863 * l - 0.7034186 * m + 1.7076147 * s]
    }
    /// The nearest color a screen can show: as light, but less strong.
    fn color(mut self) -> u32 {
        self.l = self.l.clamp(0.0, 1.0);
        let fits = |x: Seen| x.exact().iter().all(|part| (-0.0005..=1.0005).contains(part));
        if !fits(self) {
            let (mut low, mut high) = (0.0f32, 1.0f32);
            for _ in 0..9 { let t = (low + high) / 2.0; if fits(Seen { a: self.a * t, b: self.b * t, ..self }) { low = t } else { high = t } }
            (self.a, self.b) = (self.a * low, self.b * low)
        }
        self.exact().iter().fold(0, |all, part| { let x = part.clamp(0.0, 1.0); let x = if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }; all << 8 | (x * 255.0).round() as u32 })
    }
}

/// Moves one color to another, and everything around it the same way.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Move { from: f32, to: f32, a: f32, b: f32 }
const STAY: Move = Move { from: 0.5, to: 0.5, a: 1.0, b: 0.0 };
impl Move {
    fn new(from: Seen, to: Seen) -> Move {
        // Turning and growing in one step: to / from, as complex numbers.
        let whole = from.size().powi(2).max(1e-9);
        Move { from: from.l, to: to.l, a: (to.a * from.a + to.b * from.b) / whole, b: (to.b * from.a - to.a * from.b) / whole }
    }
    fn apply(&self, x: Seen) -> Seen {
        let l = if x.l <= self.from { x.l * self.to / self.from } else { self.to + (x.l - self.from) * (1.0 - self.to) / (1.0 - self.from) };
        Seen { l, a: x.a * self.a - x.b * self.b, b: x.a * self.b + x.b * self.a }
    }
}

/// A light window: what is dark in Astolfo is light here, and the other way round. `from` is as light as the color that becomes the ground, `strong` as light as the accent.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Day { from: f32, strong: f32, ground: Seen, accent: f32 }
impl Day {
    /// Dark words on light ground
    const WORDS: f32 = 0.21;
    fn turn(&self, x: Seen, colorful: Seen, much: f32) -> Seen {
        // Shadows stay dark.
        if x.l < 0.135 { return x }
        // What is deeper than the ground gets a little darker, and so does what stands out.
        if x.l <= self.from { return Seen { l: self.ground.l - (self.from - x.l) * 0.5, ..self.ground } }
        let part = |from: f32, to: f32| ((x.l - from) / (to - from)).clamp(0.0, 1.0);
        let grey = self.ground.l + (Day::WORDS - self.ground.l) * part(self.from, 1.0);
        let color = self.ground.l + (self.accent - self.ground.l) * part(self.from, self.strong).powi(2) + (Day::WORDS.min(self.accent) - self.accent) * part(self.strong, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * much;
        Seen { l: mix(grey, color), a: mix(self.ground.a, colorful.a), b: mix(self.ground.b, colorful.b) }
    }
}

/// How the colors of Astolfo become the ones of a theme.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Tones { accent: Move, base: Move, day: Option<Day> }
pub const NONE: Tones = Tones { accent: STAY, base: STAY, day: None };
impl Tones {
    fn new(from: u32, accent: u32, background: Option<u32>) -> Tones {
        if from == accent && background.is_none() { return NONE }
        let (old, mut new) = (Seen::of(from), Seen::of(accent));
        // The accent is also used for words on dark ground, so it can't be too dark.
        new.l = new.l.max(0.68);
        let base = Seen::of(BASE);
        let ground = match background {
            // The window is dark in every theme, light words stand on it.
            Some(color) => { let x = Seen::of(color); Seen { l: x.l.min(0.33), ..x } }
            None => { let strength = (new.size() / old.size()).min(1.2) * base.size() / new.size().max(1e-4); Seen { l: base.l, a: new.a * strength, b: new.b * strength } }
        };
        Tones { accent: if from == accent { STAY } else { Move::new(old, new) }, base: Move::new(base, ground), day: None }
    }
    /// The same for a window with this light ground.
    fn light(self, accent: u32, ground: u32) -> Tones { Tones { day: Some(Day { from: Seen::of(BASE).l, strong: Seen::of(LIGHT).l, ground: Seen::of(ground), accent: Seen::of(accent).l.min(0.55) }), ..self } }
    pub fn is_light(&self) -> bool { self.day.is_some() }
    /// Colors that mean something keep their color, but have to be darker on light ground.
    fn sign(&self, c: u32) -> u32 { if self.day.is_some() { let x = Seen::of(c); Seen { l: x.l.min(0.5), a: x.a * 1.25, b: x.b * 1.25 }.color() } else { c } }
    fn apply(&self, c: u32) -> u32 {
        if *self == NONE { return c }
        let x = Seen::of(c);
        let strong = ((x.size() - 0.035) / 0.035).clamp(0.0, 1.0);
        let (one, other) = (self.base.apply(x), self.accent.apply(x));
        if let Some(day) = &self.day { return day.turn(x, other, strong).color() }
        // Nearly black stays that way, it is only used for shadows.
        let one = if x.l < 0.13 { x } else { one };
        let mix = |a: f32, b: f32| a + (b - a) * strong;
        Seen { l: mix(one.l, other.l), a: mix(one.a, other.a), b: mix(one.b, other.b) }.color()
    }
}

/// Colors are looked up a lot, and one step is enough to spread them.
#[derive(Default)]
struct Quick(u64);
impl Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) { for byte in bytes { self.write_u32(*byte as u32) } }
    fn write_u32(&mut self, x: u32) { self.0 = (self.0 ^ x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(26) }
    fn finish(&self) -> u64 { self.0 }
}
type Known<T> = HashMap<u32, T, BuildHasherDefault<Quick>>;
/// `known` has where a color comes from and where it goes. `left` has what was shown when a fade was interrupted.
struct Now { from: Tones, to: Tones, t: f32, known: Known<[u32; 2]>, left: Known<u32> }
impl Now { fn new(from: Tones, to: Tones, t: f32) -> Now { Now { from, to, t, known: Known::default(), left: Known::default() } } }
thread_local!(static NOW: RefCell<Now> = RefCell::new(Now::new(NONE, NONE, 1.0)));
fn between([from, to]: [u32; 2], t: f32) -> u32 {
    if t >= 1.0 { return to }
    [16, 8, 0].iter().fold(0, |all, shift| { let part = |x: u32| (x >> shift & 255) as f32; all << 8 | (part(from) + (part(to) - part(from)) * t).round() as u32 })
}

/// Uses these tones from now on. Between 0 and 1 the first ones fade into the second. Returns whether anything changed.
pub fn choose(from: Tones, to: Tones, t: f32) -> bool {
    NOW.with_borrow_mut(|now| {
        let t = if from == to { 1.0 } else { t };
        if (now.from, now.to, now.t) == (from, to, t) || t >= 1.0 && now.t >= 1.0 && now.to == to { return false }
        if (now.from, now.to) == (from, to) { now.t = t } else {
            let left = if now.t < 1.0 && t < 1.0 { now.known.iter().map(|(c, way)| (*c, between(*way, now.t))).collect() } else { Known::default() };
            *now = Now { left, ..Now::new(from, to, t) }
        }
        if t >= 1.0 { now.left.clear() }
        true
    })
}
/// A fixed color in the theme that is used now.
pub fn tone(c: u32) -> u32 {
    NOW.with_borrow_mut(|now| {
        if now.to == NONE && now.left.is_empty() && (now.t >= 1.0 || now.from == NONE) { return c }
        let Now { from, to, t, known, left } = now;
        between(*known.entry(c).or_insert_with(|| [left.get(&c).copied().unwrap_or_else(|| from.apply(c)), to.apply(c)]), *t)
    })
}
/// How far the window is on its way to light ground.
fn daylight() -> f32 { NOW.with_borrow(|now| { let part = |tones: &Tones| if tones.is_light() { 1.0 } else { 0.0 }; part(&now.from) + (part(&now.to) - part(&now.from)) * now.t }) }
/// Whether words are dark on light ground now.
pub fn is_day() -> bool { daylight() > 0.5 }
fn each(c: u32, change: impl Fn(&Tones, u32) -> u32) -> u32 { let (from, to, t) = NOW.with_borrow(|now| (now.from, now.to, now.t)); between([change(&from, c), change(&to, c)], t) }
/// Red, green and the like: as they are, or dark enough for light ground.
pub fn sign(c: u32) -> Color32 { if daylight() == 0.0 { raw(c) } else { raw(each(c, Tones::sign)) } }
/// The same, 0xRRGGBBAA.
pub fn signa(c: u32) -> Color32 { if daylight() == 0.0 { rawa(c) } else { rawa(each(c >> 8, Tones::sign) << 8 | c & 255) } }
/// A color of the theme that light ground does not turn around.
pub fn steady(c: u32) -> Color32 { if daylight() == 0.0 { rgb(c) } else { raw(each(c, |tones, c| Tones { day: None, ..*tones }.apply(c))) } }

fn with<R>(tones: Tones, work: impl FnOnce() -> R) -> R {
    let before = NOW.replace(Now::new(tones, tones, 1.0));
    let result = work();
    NOW.set(before);
    result
}

fn bright(c: Color32) -> f32 { let part = |x: u8| { let x = x as f32 / 255.0; if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } }; 0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b()) }
/// How well words can be read, from 1 to 21.
pub fn contrast(a: Color32, b: Color32) -> f32 { let (a, b) = (bright(a), bright(b)); (a.max(b) + 0.05) / (a.min(b) + 0.05) }
/// The dark color when it can be read well enough, else white.
pub fn words_on(ground: Color32, dark: Color32) -> Color32 { if contrast(ground, dark) >= 4.5 || contrast(ground, dark) >= contrast(ground, Color32::WHITE) { dark } else { Color32::WHITE } }

impl Pal {
    /// The colors of a theme, for its light or its dark side.
    pub fn theme(pack: &Value, dark: bool) -> (Pal, Tones) {
        let side = &pack[if dark { "dark" } else { "light" }];
        let get = |name: &str| side[name].as_str().and_then(|text| u32::from_str_radix(text, 16).ok());
        let old = if dark { DARK } else { LIGHT };
        let accent = get("Accent").unwrap_or(old);
        let tones = Tones::new(old, accent, get("Background"));
        // Only the light side can have light ground.
        let ground = get("Background").filter(|color| !dark && Seen::of(*color).l >= 0.8);
        let tones = match ground { Some(ground) => tones.light(accent, ground), None => tones };
        let whole = |tones: Tones| with(tones, || if dark { Pal::midnight() } else { Pal::day() });
        let mut p = whole(tones);
        if tones.is_light() {
            let q = whole(Tones { day: None, ..tones });
            (p.light, p.ink, p.band_end, p.lib_band_end, p.logo_a, p.logo_b, p.title_drop, p.tag, p.summary_icon) = (q.light, q.ink, q.band_end, q.lib_band_end, q.logo_a, q.logo_b, q.title_drop, q.tag, q.summary_icon);
            (p.good, p.warn, p.bad, p.over) = with(tones, || (sign(0x8fe3b4), sign(0xffcf87), sign(0xff958f), raw(0x1e111b)))
        }

        // Buttons show the accent as it is.
        let button = get("Button").unwrap_or(accent);
        let plain = side["Plain"] == true;
        if button != old || tones.is_light() {
            let exact = Move::new(Seen::of(old), Seen::of(button));
            let part = |c: u32| raw(exact.apply(Seen::of(c)).color());
            (p.pink_a, p.pink_b, p.pink_c) = (part(0xffc2d5), part(0xff9ebe), part(0xff79a9));
            p.over = words_on(raw(button), p.over);
            // White words need a darker start.
            if p.over == Color32::WHITE && !plain { p.pink_a = super::paint::mix(p.pink_a, p.pink_c, 0.5); p.pink_b = super::paint::mix(p.pink_b, p.pink_c, 0.5) }
        }
        if plain { p.plain = true; (p.pink_a, p.pink_b, p.pink_c) = (raw(button), raw(button), raw(button)) }
        if let Some(panel) = get("Panel").map(Seen::of) {
            let day = tones.day.map(|day| Day { from: Seen::of(PANEL).l, ground: Seen { l: panel.l.max(0.85), ..panel }, ..day });
            let q = whole(Tones { base: Move::new(Seen::of(PANEL), Seen { l: panel.l.min(0.4), ..panel }), day, ..tones });
            (p.card_a, p.card_b, p.side_a, p.side_b, p.side_c, p.panel_a, p.panel_b) = (q.card_a, q.card_b, q.side_a, q.side_b, q.side_c, q.panel_a, q.panel_b);
            (p.pop_a, p.pop_b, p.menu_a, p.menu_b, p.lib_a, p.lib_b, p.tile_a, p.tile_b) = (q.pop_a, q.pop_b, q.menu_a, q.menu_b, q.lib_a, q.lib_b, q.tile_a, q.tile_b);
        }
        for (name, places) in [("Text", &mut [&mut p.text, &mut p.btn_text, &mut p.label][..]), ("Faded", &mut [&mut p.dim]), ("Field", &mut [&mut p.field]), ("ButtonText", &mut [&mut p.over]),
            ("Header", &mut [&mut p.light]), ("HeaderEnd", &mut [&mut p.band_end]), ("HeaderText", &mut [&mut p.ink]), ("Good", &mut [&mut p.good]), ("Warning", &mut [&mut p.warn]), ("Bad", &mut [&mut p.bad])] {
            if let Some(color) = get(name) { for place in places { **place = raw(color) } }
        }
        if plain { p.lib_band_end = p.band_end }
        // Everything on the header is made for the ground of the window.
        if tones.is_light() { for color in [&mut p.light, &mut p.band_end, &mut p.lib_band_end] { let x = Seen::of((color.r() as u32) << 16 | (color.g() as u32) << 8 | color.b() as u32); if x.l < 0.86 { *color = raw(Seen { l: 0.86, ..x }.color()) } } }
        // A header without a color for its words
        if (get("HeaderText").is_none() || tones.is_light()) && contrast(p.light, p.ink) < 4.5 { p.ink = if bright(p.light) > 0.18 { raw(0x1b111c) } else { raw(0xfff5fa) } }
        (p, tones)
    }
    /// With own colors only the accent moves what has no color of its own.
    pub fn own_tones(accent: &str) -> Tones { u32::from_str_radix(accent.trim().trim_start_matches('#'), 16).map_or(NONE, |accent| Tones { base: STAY, ..Tones::new(LIGHT, accent, None) }) }
}

/// Recolors a picture that is drawn in pink, like the star.
pub fn paint_over(picture: &mut image::RgbaImage, tones: Tones) {
    if tones == NONE { return }
    let mut known = HashMap::new();
    for pixel in picture.pixels_mut() {
        let [r, g, b, _] = pixel.0;
        let new = *known.entry([r, g, b]).or_insert_with(|| tones.apply((r as u32) << 16 | (g as u32) << 8 | b as u32));
        (pixel.0[0], pixel.0[1], pixel.0[2]) = ((new >> 16) as u8, (new >> 8) as u8, new as u8)
    }
}

/// A fixed color that belongs to the theme.
pub fn rgb(c: u32) -> Color32 { raw(tone(c)) }
/// The same, 0xRRGGBBAA.
pub fn rgba(c: u32) -> Color32 { rawa(tone(c >> 8) << 8 | c & 255) }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pack(light: Value) -> Value { json!({"name": "x", "light": light, "dark": light}) }

    #[test]
    fn astolfo_stays_as_it_was() {
        // Its own colors change nothing, not even by one step.
        let own = json!({"light": {"Accent": "FF95B9", "Header": "FFF7FB", "HeaderEnd": "FFD1E4", "HeaderText": "1B111C"}, "dark": {"Accent": "FF80B3", "Header": "110B14", "HeaderEnd": "351428", "HeaderText": "FFF5FA"}});
        assert!(Pal::theme(&own, false) == (Pal::day(), NONE) && Pal::theme(&own, true) == (Pal::midnight(), NONE));
        assert!(Pal::theme(&json!({}), false) == (Pal::day(), NONE));
        assert_eq!(rgb(0xec4e8d), raw(0xec4e8d));
        // There and back is the same color.
        for c in [0u32, 0xffffff, 0xff95b9, 0x1d131e, 0x00ff00, 0x0000ff, 0x7f7f80] { assert_eq!(Seen::of(c).color(), c, "{c:06x}") }
    }

    #[test]
    fn words_can_be_read_in_every_color() {
        for accent in ["C8102E", "000000", "FFFFFF", "0033FF", "22AA44", "FFD400", "6A0DAD", "3A3A3A", "00FFFF", "FF7A00", "5B2A2A"] {
            for dark in [false, true] {
                for background in [None, Some("000000"), Some("FFFFFF"), Some("101830"), Some("550000")] {
                    let mut side = json!({"Accent": accent});
                    if let Some(b) = background { side["Background"] = json!(b) }
                    let (p, tones) = Pal::theme(&pack(side), dark);
                    let near = |a: Color32, b: Color32, least: f32, what: &str| assert!(contrast(a, b) >= least, "{accent} {background:?} dark={dark}: {what} {:.1}", contrast(a, b));
                    near(p.text, p.shell, 7.0, "text");
                    near(p.dim, p.shell, 4.5, "faded text");
                    near(p.pink, p.shell, 4.0, "accent");
                    near(p.over, p.pink_b, 3.4, "button text");
                    near(p.ink, p.light, 4.5, "header text");
                    near(p.field_text, p.field, 7.0, "field text");
                    // Fixed colors of rows and hints
                    let grey = raw(tones.apply(0x948295));
                    near(grey, p.shell, 3.0, "grey");
                }
            }
        }
    }

    #[test]
    fn only_a_light_side_makes_a_light_window() {
        let side = json!({"Accent": "18181B", "Background": "F4F4F5"});
        let (p, day) = Pal::theme(&pack(side.clone()), false);
        assert!(day.is_light() && bright(p.shell) > 0.8 && bright(p.text) < 0.05);
        let (q, night) = Pal::theme(&pack(side), true);
        assert!(!night.is_light() && bright(q.shell) < 0.1 && bright(q.text) > 0.7);
        for background in ["101830", "9A9AA0"] { assert!(!Pal::theme(&pack(json!({"Accent": "18181B", "Background": background})), false).1.is_light()) }
        // Words, hints and signs of the window can be read. A white glow and the theme's own color stay as they are.
        with(day, || {
            let near = |c: Color32, least: f32| assert!(contrast(c, p.shell) >= least, "{c:?} {:.1}", contrast(c, p.shell));
            near(rgb(0xffffff), 7.0);
            for c in [p.good, p.warn, p.bad, sign(0xff91ad), sign(0xff958f), sign(0xdcc0ff), sign(0xffe2b4)] { near(c, 3.0) }
            assert!(is_day() && signa(0x8fe3b426).a() == 0x26);
        });
        assert!(!is_day() && sign(0xff91ad) == raw(0xff91ad) && signa(0x8fe3b426) == rawa(0x8fe3b426) && steady(0xf55291) == rgb(0xf55291));
        // Fading there goes through both.
        choose(NONE, day, 0.0);
        assert!(!is_day() && sign(0xff91ad) == raw(0xff91ad));
        choose(NONE, day, 0.9);
        assert!(is_day());
        choose(NONE, NONE, 1.0);
        assert!(!is_day());
    }

    #[test]
    fn own_colors_can_be_read_with_a_light_theme() {
        let colors = json!({"light": {"Accent": "18181B", "Background": "F4F4F5", "Header": "FFFFFF", "Plain": true}, "dark": {"Accent": "E4E4E7", "Background": "18181B", "Plain": true}});
        for own in ["#1E141F", "#2B202C"] {
            let get = |name: &str| if name.ends_with("BG") { own.to_string() } else if name.ends_with("FG") || name.ends_with("FC") { "#FFF8FB".into() } else { "#FF95B9".to_string() };
            let dark = Pal::theme(&colors, true).0;
            let p = Pal::custom(get, Pal::theme(&colors, false), dark);
            assert!(p.plain && contrast(p.ink, p.light) > 7.0 && contrast(p.btn_text, p.btn_b) > 7.0 && contrast(p.text, p.shell) > 7.0);
            assert!([p.good, p.warn, p.bad] == [dark.good, dark.warn, dark.bad]);
        }
    }

    #[test]
    fn a_theme_can_say_every_color() {
        let names = ["Text", "Faded", "Field", "Header", "HeaderEnd", "HeaderText", "Good", "Warning", "Bad", "ButtonText"];
        let mut side = json!({"Accent": "3366FF"});
        for (i, name) in names.iter().enumerate() { side[*name] = json!(format!("0{i}1122")) }
        let (p, _) = Pal::theme(&pack(side), false);
        assert_eq!([p.text, p.dim, p.field, p.light, p.band_end, p.ink, p.good, p.warn, p.bad, p.over].map(|c| c.r() as usize), std::array::from_fn(|i| i));
        // The first names are for groups of colors.
        let blue = |c: Color32| c.b() > c.r();
        let (q, _) = Pal::theme(&pack(json!({"Accent": "3366FF", "Panel": "102040"})), false);
        assert!(blue(q.pink) && blue(q.pink_b) && blue(q.card_a) && blue(q.menu_a));
        let (green, _) = Pal::theme(&pack(json!({"Button": "22AA44"})), false);
        assert!(green.pink == Pal::day().pink && green.pink_b.g() > green.pink_b.r());
        assert_eq!(crate::core::packs::NAMES.iter().filter(|name| !names.contains(name)).copied().collect::<Vec<_>>(), ["Accent", "Background", "Panel", "Button"]);
    }

    #[test]
    fn a_theme_fades_in() {
        let (_, blue) = Pal::theme(&pack(json!({"Accent": "3366FF"})), false);
        assert!(choose(NONE, blue, 0.0) && rgb(0xff95b9) == raw(0xff95b9));
        assert!(choose(NONE, blue, 0.5));
        let half = rgb(0xff95b9);
        assert!(choose(NONE, blue, 1.0) && !choose(NONE, blue, 1.0));
        let whole = rgb(0xff95b9);
        assert!(whole.b() > whole.r() && half.r() > whole.r() && half.r() < 255);
        assert_eq!(rgba(0x00000088), rawa(0x00000088));
        assert!(choose(blue, NONE, 1.0) && rgb(0xff95b9) == raw(0xff95b9));
        // Another one in the middle of it goes on from the colors that are shown, also back to the first.
        let (_, red) = Pal::theme(&pack(json!({"Accent": "C8102E"})), false);
        for next in [red, NONE] {
            assert!(choose(NONE, blue, 0.0) && rgb(0x9c7d8b) == raw(0x9c7d8b) && choose(NONE, blue, 0.4));
            let shown = [0xff95b9, 0x9c7d8b, 0x1d131e].map(rgb);
            assert!(choose(blue, next, 0.0) && choose(blue, next, 0.0001) && [0xff95b9, 0x9c7d8b, 0x1d131e].map(rgb) == shown);
            assert!(choose(blue, next, 1.0) && !choose(blue, next, 1.0) && NOW.with_borrow(|now| now.left.is_empty()));
            assert_eq!(rgb(0xff95b9), with(next, || rgb(0xff95b9)));
            choose(NONE, NONE, 1.0);
        }
    }
}
