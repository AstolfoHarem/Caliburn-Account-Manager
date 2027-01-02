//! Drawing: colours, gradients, icons, slanted titles, pictures.
pub use super::lang::{own, tr};
pub use super::tones::{is_day, rgb, rgba, sign, signa, steady};
use egui::{Color32, Context, FontFamily, FontId, Galley, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, TextureHandle, TextureId, TextureOptions, Vec2, epaint::Vertex, pos2, vec2};
use std::{cell::RefCell, collections::HashMap, sync::{Arc, Mutex}};

/// A color that is the same in every theme.
pub const fn raw(c: u32) -> Color32 { Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8) }
/// The same the way CSS writes it: 0xRRGGBBAA.
pub const fn rawa(c: u32) -> Color32 {
    let a = c & 255;
    Color32::from_rgba_premultiplied(((c >> 24) * a / 255) as u8, (((c >> 16) & 255) * a / 255) as u8, (((c >> 8) & 255) * a / 255) as u8, a as u8)
}
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 { a.lerp_to_gamma(b, t.clamp(0.0, 1.0)) }
pub fn fade(c: Color32, t: f32) -> Color32 { c.gamma_multiply(t.clamp(0.0, 1.0)) }
pub fn parse_color(text: &str) -> Color32 { u32::from_str_radix(text.trim().trim_start_matches('#'), 16).map(raw).unwrap_or(Color32::BLACK) }

macro_rules! palette {
    ($($name:ident = $day:expr;)*) => {
        #[derive(Clone, Copy, PartialEq)]
        pub struct Pal { $(pub $name: Color32,)* /// 0 = light header, 1 = dark header
            pub night: f32, /// 1 with own colours
            pub own: f32, pub square: bool, pub raised: u8, pub label_box: bool, pub heads: bool, /// Without dots, stars, glow and shadows of letters
            pub plain: bool }
        impl Pal {
            pub fn day() -> Pal { Pal { $($name: $day,)* night: 0.0, own: 0.0, square: false, raised: 0, label_box: false, heads: true, plain: false } }
            pub fn between(a: &Pal, b: &Pal, t: f32) -> Pal { Pal { $($name: mix(a.$name, b.$name, t),)* night: a.night + (b.night - a.night) * t, own: a.own + (b.own - a.own) * t, ..*b } }
        }
    };
}
palette! {
    pink = rgb(0xff95b9); rose = rgb(0xffb4cd); dim = rgb(0xcebecd); edge = rgba(0xffb7d431); wash = rgba(0xff9ec014);
    light = rgb(0xfff7fb); ink = rgb(0x1b111c); text = rgb(0xfff8fb); field = rgb(0x110c15); field_text = rgb(0xffffff);
    good = raw(0x8fe3b4); warn = raw(0xffcf87); bad = raw(0xff958f); over = rgb(0x1e111b);
    shell = rgb(0x120c14); work_a = rgb(0x1d131e); work_b = rgba(0x140d17b8); work_c = rgba(0x0e08117a); work_d = rgba(0x110b12af);
    btn_a = rgb(0x2b202c); btn_b = rgb(0x1c151f); btn_text = rgb(0xfff8fb); btn_icon = rgb(0xff95b9); box_a = rgb(0x251925); box_b = rgb(0x140e18);
    card_a = rgba(0x261b27ed); card_b = rgba(0x1a121cca); side_a = rgba(0x2b1e2af7); side_b = rgba(0x180f1bd9); side_c = rgba(0x190e19a6);
    panel_a = rgba(0x261b27d9); panel_b = rgba(0x1a121cc4); pop_a = rgb(0x2a1b29); pop_b = rgb(0x150f18); menu_a = rgb(0x2b1c29); menu_b = rgb(0x160f19);
    lib_a = rgb(0x1c121d); lib_b = rgba(0x130c16c9); tile_a = rgb(0x2e202e); tile_b = rgb(0x1e1522);
    pink_a = rgb(0xffc2d5); pink_b = rgb(0xff9ebe); pink_c = rgb(0xff79a9); label = rgb(0xf6e9f3); label_back = rgba(0);
    band_end = rgb(0xffd1e4); lib_band_end = rgb(0xff92bd); logo_a = rgb(0xffffff); logo_b = rgb(0xff98bc); title_drop = rgb(0xff94b8); tag = rgb(0xa72d5b); summary_icon = rgb(0xdc397c);
}
impl Pal {
    /// What runs. In a plain theme the accent can be grey.
    pub fn live(&self) -> Color32 { if self.plain { self.good } else { self.pink } }
    pub fn midnight() -> Pal {
        Pal { pink: rgb(0xff80b3), light: rgb(0x110b14), ink: rgb(0xfff5fa), btn_icon: rgb(0xff80b3), band_end: rgb(0x351428), lib_band_end: rgb(0x501735), logo_a: rgb(0x661234), logo_b: rgb(0xe74385), title_drop: rgb(0xdf4e91), tag: rgb(0xffb4cd), summary_icon: rgb(0xff80b3), night: 1.0, ..Pal::day() }
    }
    /// Colours the user picked. `get` returns the text saved for a name.
    pub fn custom(get: impl Fn(&str) -> String, light: (Pal, super::tones::Tones), dark: Pal) -> Pal {
        let c = |name: &str| parse_color(&get(name));
        let yes = |name: &str| get(name).eq_ignore_ascii_case("true");
        // Own colors have a dark window, so nothing in it can be made for light ground.
        let light = if light.1.is_light() { Pal { good: dark.good, warn: dark.warn, bad: dark.bad, wash: dark.wash, ..light.0 } } else { light.0 };
        let base = if yes("DarkTopBar") { dark } else { light };
        let (form, list, button, accent, field) = (c("FormsBG"), c("AccountsBG"), c("ButtonsBG"), c("ButtonsBC"), c("TextBoxesBG"));
        let pale = mix(Color32::WHITE, accent, 0.55);
        Pal {
            pink: accent, rose: mix(accent, Color32::WHITE, 0.25), dim: c("LabelsFC"), edge: fade(c("TextBoxesBC"), 0.8), text: c("FormsFG"), field, field_text: c("TextBoxesFG"),
            shell: form, work_a: fade(form, 0.92), work_b: fade(form, 0.85), work_c: fade(form, 0.78), work_d: fade(form, 0.72),
            btn_a: button, btn_b: button, box_a: button, box_b: button, btn_text: c("ButtonsFG"), btn_icon: if yes("LightImages") { accent } else { raw(0x1b111c) },
            card_a: list, card_b: list, side_a: list, side_b: list, side_c: list, panel_a: list, panel_b: list, pop_a: list, pop_b: list, menu_a: list, menu_b: list, lib_a: list, lib_b: list, tile_a: list, tile_b: list,
            pink_a: pale, pink_b: mix(pale, accent, 0.6), pink_c: accent, over: super::tones::words_on(mix(pale, accent, 0.6), raw(0x1e111b)), label: c("AccountsFG"), label_back: c("LabelsBC"),
            own: 1.0, square: get("ButtonStyle") == "System", raised: match get("ButtonStyle").as_str() { "Popup" => 1, "Standard" => 2, _ => 0 }, label_box: !yes("LabelsTransparent"), heads: yes("ShowHeaders"), ..base
        }
    }
}

// Shared look: palette, icon atlas, pictures. Lives on the window's thread.

pub struct Look {
    pub pal: Pal,
    atlas: TextureHandle,
    cells: HashMap<(usize, u16, bool, u8), Rect>,
    shelf: [usize; 3], // x, y, height of the row being filled
    dots: TextureId,
    round: TextureId,
    _keep: Vec<TextureHandle>,
    /// Nothing for a picture that a theme does not have
    pub art: HashMap<&'static str, Option<Art>>,
    /// The ones from before, while a new theme fades in
    pub old: HashMap<&'static str, Option<Art>>,
    pub swap: f32,
}
/// A picture of a theme. `place` = how wide a background is and which part of it is seen. `inside` = from the program, not from a file.
pub struct Art { pub texture: TextureHandle, pub place: [Option<f32>; 3], pub inside: bool, /** Pictures with the same source share a texture. */ pub source: String }
thread_local!(static LOOK: RefCell<Option<Look>> = const { RefCell::new(None) });
const ATLAS: usize = 1024;

pub fn look<R>(f: impl FnOnce(&mut Look) -> R) -> R { LOOK.with(|l| f(l.borrow_mut().as_mut().expect("look is set up first"))) }
pub fn pal() -> Pal { look(|l| l.pal) }

/// Fonts for other scripts, only opened when a text needs them: the letters, the key, and the files Windows may have.
type Script = (&'static [(u32, u32)], &'static str, &'static [&'static str]);
const SCRIPTS: [Script; 5] = [
    (&[(0x2E80, 0x3130), (0x31F0, 0x3200), (0x3400, 0xA000), (0xF900, 0xFB00), (0xFF00, 0xFFF0)], "japanese", &["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"]),
    (&[(0x3100, 0x3130), (0x3400, 0xA000), (0xF900, 0xFB00), (0x20000, 0x32000)], "chinese", &["msyh.ttc", "simsun.ttc"]),
    (&[(0x1100, 0x1200), (0x3130, 0x3190), (0xA960, 0xA980), (0xAC00, 0xD800)], "korean", &["malgun.ttf"]),
    (&[(0x0E00, 0x0F00)], "thai", &["LeelawUI.ttf", "tahoma.ttf"]),
    (&[(0x0900, 0x0E00)], "indian", &["Nirmala.ttc", "Nirmala.ttf"]),
];
thread_local!(static FONTS: std::cell::RefCell<(egui::FontDefinitions, u32, u32)> = std::cell::RefCell::new((egui::FontDefinitions::empty(), 0, 0)));

/// Notes which scripts a text uses. `more_fonts` brings them for the next picture.
pub fn read_letters(text: &str) {
    if text.is_ascii() { return }
    for x in text.chars().map(|x| x as u32).filter(|x| *x >= 0x0900) {
        for (i, (ranges, ..)) in SCRIPTS.iter().enumerate() { if ranges.iter().any(|r| x >= r.0 && x < r.1) { FONTS.with_borrow_mut(|f| f.2 |= 1 << i) } }
    }
}
pub fn more_fonts(ctx: &Context) {
    FONTS.with_borrow_mut(|(fonts, have, want)| {
        if *want & !*have == 0 { return }
        *have |= *want;
        for (i, (_, key, files)) in SCRIPTS.iter().enumerate() {
            if *have & 1 << i == 0 || fonts.font_data.contains_key(*key) { continue }
            if let Some(data) = files.iter().find_map(|n| windows_font(n)) { fonts.font_data.insert((*key).into(), Arc::new(egui::FontData::from_static(data))); }
        }
        // Always in the same order, so a name does not change its letters later.
        for list in fonts.families.values_mut() {
            list.retain(|k| !SCRIPTS.iter().any(|s| s.1 == k));
            list.extend(SCRIPTS.iter().map(|s| s.1.to_owned()).filter(|k| fonts.font_data.contains_key(k)));
        }
        ctx.set_fonts(fonts.clone());
        ctx.request_repaint()
    })
}
/// A font file of Windows. Every one is only opened once and stays for as long as the app runs, because every card on the screen has its own letters.
fn windows_font(name: &str) -> Option<&'static [u8]> {
    static OPEN: Mutex<Vec<(String, &'static [u8])>> = Mutex::new(vec![]);
    let mut open = crate::core::tools::lock(&OPEN);
    if let Some(known) = open.iter().find(|known| known.0 == name) { return Some(known.1) }
    let font = map_font(name)?;
    open.push((name.into(), font));
    Some(font)
}
/// It is only mapped, so parts that are never used take no memory.
fn map_font(name: &str) -> Option<&'static [u8]> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Foundation::HANDLE, System::Memory::{CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READONLY}};
    let file = std::fs::File::open(format!("{}\\Fonts\\{name}", std::env::var("WINDIR").unwrap_or("C:\\Windows".into()))).ok()?;
    let size = file.metadata().ok()?.len() as usize;
    unsafe {
        let map = CreateFileMappingW(HANDLE(file.as_raw_handle()), None, PAGE_READONLY, 0, 0, None).ok()?;
        let view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
        // The view stays for as long as the app runs, so the mapping can be let go.
        _ = windows::Win32::Foundation::CloseHandle(map);
        if view.Value.is_null() || size == 0 { return None }
        Some(std::slice::from_raw_parts(view.Value as *const u8, size))
    }
}

/// Everything draws itself. Only scroll bars and marked text take their colours from here.
pub fn bars(ctx: &Context) {
    ctx.all_styles_mut(|s| {
        let bar = &mut s.spacing.scroll;
        (bar.floating, bar.foreground_color, bar.bar_width, bar.floating_width, bar.floating_allocated_width, bar.bar_outer_margin, bar.handle_min_length) = (true, false, 8.0, 5.0, 0.0, 3.0, 28.0);
        (bar.dormant_handle_opacity, bar.active_handle_opacity, bar.interact_handle_opacity) = (0.75, 0.85, 1.0);
        (bar.dormant_background_opacity, bar.active_background_opacity, bar.interact_background_opacity) = (0.0, 0.0, 0.0);
        bar.fade.strength = 0.0;
        for (state, color) in [(&mut s.visuals.widgets.inactive, 0x99546d), (&mut s.visuals.widgets.hovered, 0xc9708f), (&mut s.visuals.widgets.active, 0xff8db4)] { state.bg_fill = rgb(color); state.corner_radius = egui::CornerRadius::same(4) }
        s.visuals.selection.bg_fill = rgba(0xff6fa078);
        s.visuals.selection.stroke.color = rgb(0xffffff);
        s.visuals.text_cursor.stroke = egui::Stroke::new(1.5, rgb(0xff9dc0));
    });
}

pub fn install(ctx: &Context) {
    // One family per weight, all from the same two files.
    let mut fonts = egui::FontDefinitions::empty();
    let mut add = |name: String, data: &'static [u8], weight: f32| {
        let mut font = egui::FontData::from_static(data);
        font.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", weight)]);
        fonts.font_data.insert(name.clone(), Arc::new(font));
        fonts.families.insert(FontFamily::Name(name.clone().into()), vec![name, format!("w{}", weight as u16), "fallback".into(), "symbols".into()]);
    };
    for w in WEIGHTS { add(format!("o{w}"), include_bytes!("../../assets/outfit.ttf"), w as f32) }
    for w in [700u16, 800, 900] { add(format!("x{w}"), include_bytes!("../../assets/exo-2.ttf"), w as f32) }
    // Other letters come from fonts Windows has, in the same weight. Windows 10 has one file per weight.
    for w in WEIGHTS.into_iter().chain([800, 900]) {
        let soft = windows_font("SegUIVar.ttf").filter(|_| w < 800);
        let data = soft.or_else(|| windows_font(match w { 0..540 => "segoeui.ttf", 540..670 => "seguisb.ttf", 670..800 => "segoeuib.ttf", _ => "seguibl.ttf" })).unwrap_or(include_bytes!("../../assets/outfit.ttf"));
        let mut font = egui::FontData::from_static(data);
        if soft.is_some() { font.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", w as f32)]) }
        fonts.font_data.insert(format!("w{w}"), Arc::new(font));
    }
    fonts.font_data.insert("w700".into(), fonts.font_data["w735"].clone());
    for (key, names) in [("fallback", &["segoeui.ttf", "arial.ttf"][..]), ("symbols", &["seguisym.ttf", "segoeui.ttf"][..]), ("code", &["consola.ttf", "cour.ttf"][..])] {
        fonts.font_data.insert(key.into(), Arc::new(egui::FontData::from_static(names.iter().find_map(|n| windows_font(n)).unwrap_or(include_bytes!("../../assets/outfit.ttf")))));
    }
    fonts.families.insert(FontFamily::Monospace, vec!["code".into(), "fallback".into()]);
    fonts.families.insert(FontFamily::Proportional, vec!["o500".into(), "fallback".into(), "symbols".into()]);
    FONTS.with_borrow_mut(|f| f.0 = fonts.clone());
    ctx.set_fonts(fonts);
    bars(ctx);
    let smooth = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
    let tile = |n: usize, f: &dyn Fn(f32) -> f32| {
        let pixels = (0..n * n).map(|i| { let (x, y) = ((i % n) as f32 + 0.5 - n as f32 / 2.0, (i / n) as f32 + 0.5 - n as f32 / 2.0); Color32::from_white_alpha((f((x * x + y * y).sqrt() / n as f32 * 2.0).clamp(0.0, 1.0) * 255.0) as u8) }).collect();
        egui::ColorImage::new([n, n], pixels)
    };
    // A dot of 1 to 1.3 pixels in a tile of 5
    let dots = ctx.load_texture("dots", tile(32, &|d| (0.52 - d) / 0.12), TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..smooth });
    let round = ctx.load_texture("round", tile(128, &|d| 1.0 - d), TextureOptions::LINEAR);
    let atlas = ctx.load_texture("icons", egui::ColorImage::filled([ATLAS, ATLAS], Color32::TRANSPARENT), TextureOptions::LINEAR);
    LOOK.with(|l| *l.borrow_mut() = Some(Look { pal: Pal::day(), atlas, cells: HashMap::new(), shelf: [1, 1, 0], dots: dots.id(), round: round.id(), _keep: vec![dots, round], art: HashMap::new(), old: HashMap::new(), swap: 1.0 }));
}

/// Turns picture bytes into pixels. `largest` keeps big pictures from filling the memory.
pub fn decode(bytes: &[u8], largest: u32) -> Option<egui::ColorImage> {
    let mut picture = image::load_from_memory(bytes).ok()?;
    if picture.width().max(picture.height()) > largest { picture = picture.thumbnail(largest, largest) }
    let picture = picture.into_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], picture.as_raw()))
}
pub fn upload(ctx: &Context, name: &str, picture: egui::ColorImage) -> TextureHandle {
    ctx.load_texture(name, picture, TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR })
}
/// A picture of the theme.
pub fn art(name: &str) -> Option<(TextureId, Vec2)> {
    // The small figure and the face can have another picture for the dark side.
    look(|l| (l.pal.night > 0.5).then(|| match name { "Chibi" => "Chibi-Dark", "Face" => "Face-Dark", _ => name }).and_then(|dark| l.art.get(dark)?.as_ref()).or_else(|| l.art.get(name)?.as_ref()).map(|a| (a.texture.id(), a.texture.size_vec2())))
}
/// The same with how strong it is drawn: the one from before leaves while the new one comes.
pub fn arts(name: &str) -> Vec<(TextureId, Vec2, f32, [Option<f32>; 3])> {
    look(|l| [(&l.old, 1.0 - l.swap), (&l.art, l.swap)].into_iter().filter(|x| x.1 > 0.0).filter_map(|(all, t)| all.get(name)?.as_ref().map(|a| (a.texture.id(), a.texture.size_vec2(), t, a.place))).collect())
}
pub fn pixels(picture: &image::RgbaImage) -> egui::ColorImage { egui::ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], picture.as_raw()) }

// Text

thread_local!(static TEXT: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) });
/// Makes all text bigger or smaller, for windows that are scaled without their text.
pub fn text_size(factor: f32) { TEXT.set(factor) }
const WEIGHTS: [u16; 7] = [430, 500, 540, 575, 620, 670, 735];
/// Outfit in a weight.
pub fn outfit(size: f32, weight: u16) -> FontId {
    let w = WEIGHTS.into_iter().min_by_key(|w| w.abs_diff(weight)).unwrap_or(500);
    FontId::new(size * TEXT.get(), FontFamily::Name(format!("o{w}").into()))
}
pub fn code(size: f32) -> FontId { FontId::new(size * TEXT.get(), FontFamily::Monospace) }
pub fn exo(size: f32, weight: u16) -> FontId { FontId::new(size * TEXT.get(), FontFamily::Name(format!("x{weight}").into())) }

/// One line of text, cut with … when it is wider than `width`.
pub fn line(p: &Painter, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let text = tr(text);
    read_letters(&text);
    let mut job = egui::text::LayoutJob::simple_singleline(text.into_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    p.layout_job(job)
}
pub fn width(p: &Painter, text: &str, font: FontId) -> f32 { p.layout_no_wrap(tr(text).into_owned(), font, Color32::WHITE).size().x }
/// Text in the middle of the height of a rectangle, from its left edge. Returns where it ends.
pub fn text_in(p: &Painter, r: Rect, text: &str, font: FontId, color: Color32) -> f32 {
    let g = line(p, text, font, color, r.width());
    let at = pos2(r.left(), r.center().y - g.size().y / 2.0);
    let end = r.left() + g.size().x;
    p.galley(at, g, color);
    end
}
pub fn text_mid(p: &Painter, r: Rect, text: &str, font: FontId, color: Color32) {
    let g = line(p, text, font, color, r.width());
    p.galley(r.center() - g.size() / 2.0, g, color);
}
pub fn text_right(p: &Painter, r: Rect, text: &str, font: FontId, color: Color32) -> f32 {
    let g = line(p, text, font, color, r.width());
    let x = r.right() - g.size().x;
    p.galley(pos2(x, r.center().y - g.size().y / 2.0), g, color);
    x
}
pub fn text_center(p: &Painter, r: Rect, text: &str, font: FontId, color: Color32) {
    let g = line(p, text, font, color, r.width());
    p.galley(r.center() - g.size() / 2.0, g, color);
}
/// Several lines from a corner. Returns the height.
pub fn text_block(p: &Painter, at: Pos2, width: f32, text: &str, font: FontId, color: Color32) -> f32 {
    let text = tr(text);
    read_letters(&text);
    let g = p.layout(text.into_owned(), font, color, width);
    let h = g.size().y;
    p.galley(at, g, color);
    h
}
pub fn block_height(p: &Painter, width: f32, text: &str, font: FontId) -> f32 { p.layout(tr(text).into_owned(), font, Color32::WHITE, width).size().y }

/// Text and lines that are turned and slanted around one point.
#[derive(Clone, Copy)]
pub struct Slant { pub pivot: Pos2, pub skew: f32, pub turn: f32 }
impl Slant {
    pub fn place(&self, q: Pos2) -> Pos2 {
        let d = q - self.pivot;
        let (sin, cos) = self.turn.to_radians().sin_cos();
        let d = vec2(d.x * cos - d.y * sin, d.x * sin + d.y * cos);
        self.pivot + vec2(d.x + self.skew.to_radians().tan() * d.y, d.y)
    }
    /// Draws text with hard shadows, the first one on top.
    pub fn text(&self, p: &Painter, at: Pos2, g: &Galley, color: Color32, shadows: &[(f32, f32, Color32)]) {
        let atlas = p.fonts(|f| f.font_image_resolution());
        let scale = vec2(1.0 / atlas[0] as f32, 1.0 / atlas[1] as f32);
        let draw = |dx: f32, dy: f32, color: Color32| {
            let mut mesh = Mesh::default();
            for row in &g.rows {
                let base = mesh.vertices.len() as u32;
                let m = &row.visuals.mesh;
                mesh.vertices.extend(m.vertices.iter().map(|v| Vertex { pos: self.place(at + row.pos.to_vec2() + v.pos.to_vec2()) + vec2(dx, dy), uv: (v.uv.to_vec2() * scale).to_pos2(), color }));
                mesh.indices.extend(m.indices.iter().map(|i| base + i));
            }
            p.add(mesh);
        };
        for (dx, dy, c) in shadows.iter().rev() { draw(*dx, *dy, *c) }
        draw(0.0, 0.0, color);
    }
    pub fn bar(&self, p: &Painter, r: Rect, color: Color32) {
        p.add(Shape::convex_polygon([r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].map(|q| self.place(q)).to_vec(), color, Stroke::NONE));
    }
}
/// Title text in one or more lines, with its letters closer together.
pub fn title(p: &Painter, text: &str, font: FontId, spacing: f32, width: f32, rows: usize) -> Arc<Galley> {
    let text = tr(text);
    read_letters(&text);
    let mut job = egui::text::LayoutJob::default();
    job.append(&text, 0.0, egui::text::TextFormat { font_id: font, color: Color32::WHITE, extra_letter_spacing: spacing, ..Default::default() });
    job.wrap = egui::text::TextWrapping { max_width: width.max(1.0), max_rows: rows, break_anywhere: rows == 1, ..Default::default() };
    p.layout_job(job)
}

// Shapes

/// Outline of a rounded rectangle, clockwise from the top left.
fn outline(r: Rect, radius: f32, ppp: f32) -> Vec<Pos2> {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    if radius < 0.3 { return vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()] }
    let n = ((radius * ppp).sqrt() * 1.9).ceil().clamp(3.0, 20.0) as usize;
    let mut out = Vec::with_capacity(4 * n + 4);
    for (corner, start) in [(r.left_top() + vec2(radius, radius), 180.0f32), (r.right_top() + vec2(-radius, radius), 270.0), (r.right_bottom() - vec2(radius, radius), 0.0), (r.left_bottom() + vec2(radius, -radius), 90.0)] {
        for i in 0..=n { out.push(corner + Vec2::angled((start + 90.0 * i as f32 / n as f32).to_radians()) * radius) }
    }
    out
}

/// Where the colour of a CSS linear-gradient(angle, …) stands at a point.
fn along(r: Rect, degrees: f32) -> impl Fn(Pos2) -> f32 {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let length = (r.width() * sin).abs() + (r.height() * cos).abs();
    move |q| ((q - r.center()).x * sin - (q - r.center()).y * cos) / length.max(0.01) + 0.5
}
fn color_at(stops: &[(f32, Color32)], t: f32) -> Color32 {
    let Some(i) = stops.iter().position(|s| s.0 >= t) else { return stops[stops.len() - 1].1 };
    if i == 0 { return stops[0].1 }
    let (a, b) = (stops[i - 1], stops[i]);
    if b.0 - a.0 < 1e-5 { return b.1 }
    let t = (t - a.0) / (b.0 - a.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(a.1.r(), b.1.r()), m(a.1.g(), b.1.g()), m(a.1.b(), b.1.b()), m(a.1.a(), b.1.a()))
}

/// Fills a rounded rectangle with a gradient. With a picture the gradient tints it.
fn fill(p: &Painter, r: Rect, radius: f32, space: Rect, degrees: f32, stops: &[(f32, Color32)], picture: Option<(TextureId, &dyn Fn(Pos2) -> Pos2)>) {
    if !r.is_positive() || !p.clip_rect().intersects(r) { return }
    let ppp = p.pixels_per_point();
    let at = along(space, degrees);
    let half = 0.5 / ppp;
    // Points are added where a stop crosses the outline, so every piece between two stops is a plain gradient.
    let cut = |points: Vec<Pos2>| {
        let mut out = Vec::with_capacity(points.len() + 8);
        for (i, a) in points.iter().enumerate() {
            let b = points[(i + 1) % points.len()];
            out.push(*a);
            let (ta, tb) = (at(*a), at(b));
            let mut crossings: Vec<f32> = stops.iter().map(|s| (s.0 - ta) / (tb - ta)).filter(|x| x.is_finite() && *x > 0.001 && *x < 0.999).collect();
            crossings.sort_by(f32::total_cmp);
            out.extend(crossings.into_iter().map(|x| *a + (b - *a) * x));
        }
        out
    };
    let inner = cut(outline(r.shrink(half), (radius - half).max(0.0), ppp));
    let mut mesh = Mesh::with_texture(picture.as_ref().map_or(TextureId::default(), |x| x.0));
    let uv = |q: Pos2| picture.as_ref().map_or(egui::epaint::WHITE_UV, |x| (x.1)(q));
    let mut limits = vec![f32::NEG_INFINITY];
    limits.extend(stops.iter().map(|s| s.0));
    limits.push(f32::INFINITY);
    for w in limits.windows(2) {
        let piece = clip(&clip(&inner, &at, w[0], true), &at, w[1], false);
        if piece.len() < 3 { continue }
        let middle = ((w[0].max(-9.0)) + (w[1].min(9.0))) / 2.0;
        let base = mesh.vertices.len() as u32;
        for q in &piece {
            let t = at(*q);
            // Two stops at one place: take the side this piece is on.
            let c = color_at(stops, t + (middle - t).signum() * 1e-4);
            mesh.vertices.push(Vertex { pos: *q, uv: uv(*q), color: c });
        }
        for i in 1..piece.len() as u32 - 1 { mesh.add_triangle(base, base + i, base + i + 1) }
    }
    // A soft edge of one pixel
    let c = r.center();
    let base = mesh.vertices.len() as u32;
    let n = inner.len() as u32;
    for q in &inner {
        let color = color_at(stops, at(*q));
        let flat = pos2(q.x.clamp(r.left() + radius, (r.right() - radius).max(r.left() + radius)), q.y.clamp(r.top() + radius, (r.bottom() - radius).max(r.top() + radius)));
        let mut out = (*q - flat).normalized();
        if radius < 0.3 || out == Vec2::ZERO { out = vec2(if q.x < c.x { -1.0 } else { 1.0 }, if q.y < c.y { -1.0 } else { 1.0 }) }
        mesh.vertices.push(Vertex { pos: *q, uv: uv(*q), color });
        mesh.vertices.push(Vertex { pos: *q + out * (2.0 * half), uv: uv(*q), color: Color32::TRANSPARENT });
    }
    for i in 0..n {
        let (a, b) = (base + 2 * i, base + 2 * ((i + 1) % n));
        mesh.add_triangle(a, a + 1, b);
        mesh.add_triangle(b, a + 1, b + 1);
    }
    p.add(mesh);
}
/// Cuts a convex shape along a line of the gradient.
fn clip(points: &[Pos2], at: &impl Fn(Pos2) -> f32, limit: f32, above: bool) -> Vec<Pos2> {
    if !limit.is_finite() { return points.to_vec() }
    let inside = |t: f32| if above { t >= limit } else { t <= limit };
    let mut out = Vec::with_capacity(points.len() + 2);
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let (ta, tb) = (at(*a), at(b));
        if inside(ta) { out.push(*a) }
        if inside(ta) != inside(tb) { out.push(*a + (b - *a) * ((limit - ta) / (tb - ta))) }
    }
    out
}

pub fn gradient(p: &Painter, r: Rect, radius: f32, degrees: f32, stops: &[(f32, Color32)]) { fill(p, r, radius, r, degrees, stops, None) }
pub fn blend(p: &Painter, r: Rect, radius: f32, degrees: f32, a: Color32, b: Color32) {
    if a == b { p.rect_filled(r, radius, a); } else { gradient(p, r, radius, degrees, &[(0.0, a), (1.0, b)]) }
}
/// The small dots on pink buttons and in the header.
pub fn dots(p: &Painter, r: Rect, radius: f32, tile: f32, degrees: f32, stops: &[(f32, Color32)]) { dots_in(p, r, radius, r, tile, degrees, stops) }
/// Dots whose fading belongs to another place than the one they are cut to.
pub fn dots_in(p: &Painter, r: Rect, radius: f32, space: Rect, tile: f32, degrees: f32, stops: &[(f32, Color32)]) {
    let (texture, plain) = look(|l| (l.dots, l.pal.plain));
    if plain { return }
    let corner = space.right_top();
    fill(p, r, radius, space, degrees, stops, Some((texture, &|q| ((q - corner) / tile).to_pos2())))
}
/// A picture inside a rounded rectangle, tinted by a gradient. `place` is where the whole picture lies.
pub fn picture_mask(p: &Painter, r: Rect, radius: f32, texture: TextureId, place: Rect, degrees: f32, stops: &[(f32, Color32)]) {
    fill(&p.with_clip_rect(place.intersect(p.clip_rect())), r, radius, r, degrees, stops, Some((texture, &|q| pos2((q.x - place.left()) / place.width(), (q.y - place.top()) / place.height()))))
}
pub fn picture(p: &Painter, r: Rect, radius: f32, texture: TextureId, tint: Color32) {
    fill(p, r, radius, r, 0.0, &[(0.0, tint), (1.0, tint)], Some((texture, &|q| pos2((q.x - r.left()) / r.width(), (q.y - r.top()) / r.height()))))
}
/// Like object-fit: cover.
pub fn cover(p: &Painter, r: Rect, radius: f32, texture: TextureId, size: Vec2, tint: Color32) {
    let scale = (r.width() / size.x).max(r.height() / size.y);
    let place = Rect::from_center_size(r.center(), size * scale);
    fill(p, r, radius, r, 0.0, &[(0.0, tint), (1.0, tint)], Some((texture, &|q| pos2((q.x - place.left()) / place.width(), (q.y - place.top()) / place.height()))))
}
/// A picture turned around its middle.
pub fn turned(p: &Painter, center: Pos2, size: Vec2, texture: TextureId, uv: Rect, angle: f32, tint: Color32) {
    let mut mesh = Mesh::with_texture(texture);
    mesh.add_rect_with_uv(Rect::from_center_size(center, size), uv, tint);
    if angle != 0.0 { mesh.rotate(egui::emath::Rot2::from_angle(angle), center) }
    p.add(mesh);
}
pub const WHOLE: Rect = Rect { min: Pos2 { x: 0.0, y: 0.0 }, max: Pos2 { x: 1.0, y: 1.0 } };
/// A round glow that fades to the outside.
pub fn glow(p: &Painter, center: Pos2, size: Vec2, color: Color32) { let t = look(|l| l.round); turned(p, center, size, t, WHOLE, 0.0, color) }
pub fn border(p: &Painter, r: Rect, radius: f32, width: f32, color: Color32) { p.rect_stroke(r, radius, Stroke::new(width, color), StrokeKind::Inside); }
pub fn shadow(p: &Painter, r: Rect, radius: f32, down: f32, blur: f32, color: Color32) {
    // On light ground a shadow needs much less.
    let color = if is_day() { fade(color, 0.35) } else { color };
    p.add(egui::epaint::RectShape::filled(r.translate(vec2(0.0, down)).expand(blur * 0.1), radius + blur * 0.1, color).with_blur_width(blur));
}
pub fn dashed(p: &Painter, r: Rect, radius: f32, color: Color32) {
    let mut points = outline(r.shrink(0.75), radius, p.pixels_per_point());
    points.push(points[0]);
    p.extend(Shape::dashed_line(&points, Stroke::new(1.5, color), 5.0, 4.0));
}
/// A dot with the glow of something that is running. `beat` 0..1
pub fn dot(p: &Painter, center: Pos2, color: Color32, live: bool, beat: f32) {
    if live { glow(p, center, Vec2::splat(30.0), fade(rgb(0xff6d9e), 0.45 * beat)) }
    p.circle_filled(center, 3.5 * if live { 1.0 + 0.12 * beat } else { 1.0 }, color);
}

// Icons: drawn from the same paths as before, once for every size.

include!("icons.rs");

fn icon_index(name: &str) -> usize { ICONS.iter().position(|i| i.0 == name).unwrap_or(0) }

/// Follows an SVG path and returns its lines as points.
fn follow(path: &str) -> Vec<Vec<Pos2>> {
    let mut numbers = Vec::new();
    let mut tokens: Vec<(char, Vec<f32>)> = Vec::new();
    let bytes = path.as_bytes();
    let mut i = 0;
    let mut arc_flags = false;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c.is_ascii_alphabetic() {
            if let Some(last) = tokens.last_mut() { last.1 = std::mem::take(&mut numbers) }
            tokens.push((c, vec![]));
            arc_flags = c.eq_ignore_ascii_case(&'a');
            i += 1;
        } else if c == '-' || c == '.' || c.is_ascii_digit() {
            let start = i;
            if arc_flags && matches!(numbers.len() % 7, 3 | 4) { i += 1 } else {
                if c == '-' { i += 1 }
                let mut dot = false;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.' && !dot) { dot |= bytes[i] == b'.'; i += 1 }
            }
            numbers.push(path[start..i].parse().unwrap_or(0.0));
        } else { i += 1 }
    }
    if let Some(last) = tokens.last_mut() { last.1 = numbers }

    let mut lines: Vec<Vec<Pos2>> = Vec::new();
    let (mut at, mut start, mut control) = (Pos2::ZERO, Pos2::ZERO, None::<Pos2>);
    for (command, values) in tokens {
        let relative = command.is_ascii_lowercase();
        let base = |at: Pos2| if relative { at.to_vec2() } else { Vec2::ZERO };
        let take = match command.to_ascii_uppercase() { 'M' | 'L' | 'T' => 2, 'H' | 'V' => 1, 'Q' | 'S' => 4, 'C' => 6, 'A' => 7, _ => 0 };
        if take == 0 { if let Some(l) = lines.last_mut() { l.push(start) } at = start; control = None; continue }
        for (k, v) in values.chunks_exact(take).enumerate() {
            let point = |i: usize| pos2(v[i], v[i + 1]) + base(at);
            let mut next_control = None;
            if lines.is_empty() || command.eq_ignore_ascii_case(&'M') && k == 0 { let q = point(0); lines.push(vec![q]); at = q; start = q; control = None; continue }
            if lines.last().is_some_and(|l| l.last() != Some(&at)) { lines.push(vec![at]) }
            let out = lines.last_mut().expect("started");
            match command.to_ascii_uppercase() {
                'H' => { at.x = v[0] + if relative { at.x } else { 0.0 }; out.push(at) }
                'V' => { at.y = v[0] + if relative { at.y } else { 0.0 }; out.push(at) }
                'Q' | 'T' => {
                    let (c, end) = if take == 4 { (point(0), point(2)) } else { (control.map_or(at, |c| at + (at - c)), point(0)) };
                    for i in 1..=14 { let t = i as f32 / 14.0; let u = 1.0 - t; out.push(((at.to_vec2() * u * u) + c.to_vec2() * 2.0 * u * t + end.to_vec2() * t * t).to_pos2()) }
                    at = end;
                    next_control = Some(c);
                }
                'C' => { let (a, b, end) = (point(0), point(2), point(4)); for i in 1..=16 { let t = i as f32 / 16.0; let u = 1.0 - t; out.push((at.to_vec2() * u * u * u + a.to_vec2() * 3.0 * u * u * t + b.to_vec2() * 3.0 * u * t * t + end.to_vec2() * t * t * t).to_pos2()) } at = end }
                'A' => { let end = pos2(v[5], v[6]) + base(at); arc(out, at, end, v[0], v[1], v[3] != 0.0, v[4] != 0.0); at = end }
                _ => { at = point(0); out.push(at) }
            }
            control = next_control;
        }
    }
    lines
}
fn arc(out: &mut Vec<Pos2>, a: Pos2, b: Pos2, rx: f32, ry: f32, large: bool, sweep: bool) {
    let d = (a - b) / 2.0;
    let (mut rx, mut ry) = (rx.abs().max(1e-4), ry.abs().max(1e-4));
    let fit = (d.x / rx).powi(2) + (d.y / ry).powi(2);
    if fit > 1.0 { rx *= fit.sqrt(); ry *= fit.sqrt() }
    let low = (rx * d.y).powi(2) + (ry * d.x).powi(2);
    let k = (((rx * ry).powi(2) - low) / low.max(1e-9)).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let c = vec2(k * rx * d.y / ry, -k * ry * d.x / rx);
    let middle = a + (b - a) / 2.0 + c;
    let angle = |v: Vec2| (v.y / ry).atan2(v.x / rx);
    let from = angle(a - middle);
    let mut turn = angle(b - middle) - from;
    if sweep && turn <= 0.0 { turn += std::f32::consts::TAU } else if !sweep && turn >= 0.0 { turn -= std::f32::consts::TAU }
    let n = (turn.abs() * 7.0).ceil().max(3.0) as usize;
    for i in 1..=n { let (s, co) = (from + turn * i as f32 / n as f32).sin_cos(); out.push(middle + vec2(co * rx, s * ry)) }
}

/// Coverage of every pixel, from its distance to the lines. Round ends and corners come for free.
fn raster((name, path): (&str, &str), px: usize, filled: bool, thick: f32) -> Vec<f32> {
    let lines = follow(path);
    let scale = px as f32 / if name == "logo" { 28.0 } else { 24.0 };
    let half = thick * scale / 2.0;
    let size = px + 2;
    let mut out = vec![0.0; size * size];
    for y in 0..size { for x in 0..size {
        let q = pos2((x as f32 - 0.5) / scale, (y as f32 - 0.5) / scale);
        let (mut best, mut wind) = (f32::MAX, 0);
        for l in &lines {
            for w in l.windows(2) {
                let (a, d) = (w[0], w[1] - w[0]);
                let t = if d.length_sq() < 1e-9 { 0.0 } else { ((q - a).dot(d) / d.length_sq()).clamp(0.0, 1.0) };
                best = best.min((q - a - d * t).length_sq());
            }
            if filled && l.len() > 2 {
                for i in 0..l.len() {
                    let (a, b) = (l[i], l[(i + 1) % l.len()]);
                    if (a.y <= q.y) != (b.y <= q.y) { let side = (b.x - a.x) * (q.y - a.y) - (q.x - a.x) * (b.y - a.y); if b.y > a.y && side > 0.0 { wind += 1 } else if b.y <= a.y && side < 0.0 { wind -= 1 } }
                }
            }
        }
        let distance = best.sqrt() * scale;
        let edge = if filled && wind != 0 { 1.0 } else { (half + 0.5 - distance).clamp(0.0, 1.0) * half.min(0.5) * 2.0 };
        out[y * size + x] = edge;
    } }
    out
}

#[derive(Clone, Copy)]
pub struct Mark { pub name: &'static str, pub size: f32, pub color: Color32, pub fill: bool, pub thick: f32, pub angle: f32, pub scale: f32 }
impl Mark {
    pub fn new(name: &'static str, size: f32, color: Color32) -> Mark { Mark { name, size, color, fill: false, thick: 1.9, angle: 0.0, scale: 1.0 } }
    pub fn fill(self, yes: bool) -> Mark { Mark { fill: yes, ..self } }
    pub fn thick(self, thick: f32) -> Mark { Mark { thick, ..self } }
    pub fn turn(self, degrees: f32) -> Mark { Mark { angle: degrees.to_radians(), ..self } }
    pub fn grow(self, scale: f32) -> Mark { Mark { scale, ..self } }
    pub fn draw(self, p: &Painter, center: Pos2) {
        let ppp = p.pixels_per_point();
        // Icons that are drawn bigger than normal are made bigger, so they stay sharp.
        let px = ((self.size * ppp).round() as usize).clamp(4, 200);
        let index = icon_index(self.name);
        let (texture, uv) = look(|l| {
            let key = (index, px as u16, self.fill, (self.thick * 10.0) as u8);
            if let Some(r) = l.cells.get(&key) { return (l.atlas.id(), *r) }
            let size = px + 2;
            if l.shelf[0] + size + 1 > ATLAS { l.shelf = [1, l.shelf[1] + l.shelf[2] + 1, 0] }
            if l.shelf[1] + size + 1 > ATLAS { l.cells.clear(); l.shelf = [1, 1, 0] }
            let (x, y) = (l.shelf[0], l.shelf[1]);
            l.shelf[0] += size + 1;
            l.shelf[2] = l.shelf[2].max(size);
            let pixels = raster(ICONS[index], px, self.fill, self.thick).into_iter().map(|a| Color32::from_white_alpha((a * 255.0).round() as u8)).collect();
            l.atlas.set_partial([x, y], egui::ColorImage::new([size, size], pixels), TextureOptions::LINEAR);
            let r = Rect::from_min_size(pos2(x as f32, y as f32) / ATLAS as f32, Vec2::splat(size as f32 / ATLAS as f32));
            l.cells.insert(key, r);
            (l.atlas.id(), r)
        });
        let size = (px + 2) as f32 / ppp;
        let mut middle = center;
        if self.angle == 0.0 && self.scale == 1.0 { let corner = center - Vec2::splat(size / 2.0); middle = pos2((corner.x * ppp).round() / ppp, (corner.y * ppp).round() / ppp) + Vec2::splat(size / 2.0) }
        turned(p, middle, Vec2::splat(size * self.scale), texture, uv, self.angle, self.color);
    }
}
pub fn mark(p: &Painter, center: Pos2, name: &'static str, size: f32, color: Color32) { Mark::new(name, size, color).draw(p, center) }

/// Draws something bigger, smaller or moved, and fades it. Clicks still use the normal place.
pub fn moved<R>(ui: &mut egui::Ui, center: Pos2, scale: f32, shift: Vec2, draw: impl FnOnce(&mut egui::Ui) -> R) -> R {
    if (scale - 1.0).abs() < 0.0005 && shift.length_sq() < 0.0004 { return draw(ui) }
    let start = ui.painter().add(Shape::Noop);
    let out = draw(ui);
    let end = ui.painter().add(Shape::Noop);
    let t = egui::emath::TSTransform::new(center.to_vec2() * (1.0 - scale) + shift, scale);
    ui.ctx().graphics_mut(|g| g.entry(ui.layer_id()).transform_range(start, end, t));
    out
}
/// Like `moved`, with its own size for each direction.
pub fn squashed<R>(ui: &mut egui::Ui, center: Pos2, sx: f32, sy: f32, shift: Vec2, draw: impl FnOnce(&mut egui::Ui) -> R) -> R {
    if (sx - sy).abs() < 0.002 { return moved(ui, center, sx, shift, draw) }
    let start = ui.painter().add(Shape::Noop);
    let out = draw(ui);
    let end = ui.painter().add(Shape::Noop);
    let place = |q: Pos2| pos2(center.x + (q.x - center.x) * sx + shift.x, center.y + (q.y - center.y) * sy + shift.y);
    let atlas = ui.painter().fonts(|f| f.font_image_resolution());
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for i in start.0..end.0 {
            list.mutate_shape(egui::layers::ShapeIdx(i), |s| { s.clip_rect = Rect::from_min_max(place(s.clip_rect.min), place(s.clip_rect.max)); squash(&mut s.shape, &place, sx.min(sy), atlas) })
        }
    });
    out
}
fn squash(shape: &mut Shape, place: &impl Fn(Pos2) -> Pos2, size: f32, atlas: [usize; 2]) {
    match shape {
        Shape::Vec(all) => all.iter_mut().for_each(|s| squash(s, place, size, atlas)),
        Shape::Mesh(m) => Arc::make_mut(m).vertices.iter_mut().for_each(|v| v.pos = place(v.pos)),
        Shape::Rect(r) => { r.rect = Rect::from_min_max(place(r.rect.min), place(r.rect.max)); r.corner_radius *= size; r.blur_width *= size }
        Shape::Circle(c) => { c.center = place(c.center); c.radius *= size }
        Shape::LineSegment { points, .. } => points.iter_mut().for_each(|q| *q = place(*q)),
        Shape::Path(path) => path.points.iter_mut().for_each(|q| *q = place(*q)),
        Shape::Text(t) => {
            let mut mesh = Mesh::default();
            for row in &t.galley.rows {
                let base = mesh.vertices.len() as u32;
                let m = &row.visuals.mesh;
                mesh.vertices.extend(m.vertices.iter().map(|v| {
                    let mut color = t.override_text_color.unwrap_or(if v.color == Color32::PLACEHOLDER { t.fallback_color } else { v.color });
                    if t.opacity_factor < 1.0 { color = color.gamma_multiply(t.opacity_factor) }
                    Vertex { pos: place(t.pos + row.pos.to_vec2() + v.pos.to_vec2()), uv: pos2(v.uv.x / atlas[0] as f32, v.uv.y / atlas[1] as f32), color }
                }));
                mesh.indices.extend(m.indices.iter().map(|i| base + i));
            }
            *shape = Shape::mesh(mesh)
        }
        _ => {}
    }
}

#[cfg(test)]
#[test]
fn a_font_is_only_opened_once() { assert!(std::ptr::eq(windows_font("segoeui.ttf").expect("Windows has it"), windows_font("segoeui.ttf").unwrap())) }
