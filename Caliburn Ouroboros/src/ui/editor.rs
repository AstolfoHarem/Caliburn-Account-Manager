//! The simple editor for clips: cutting, joining, speed, volumes, another shape and texts. What it will look like is shown all the time, and nothing is changed until it is saved.
use super::{app::*, clips::{SPEEDS, clock, cover_of, name_of}, kit::*, lang::{own, tr}, layers::{Dialog, Layer}, menu::{Menu, Opt, ROW}, motion, paint::*, player::Screen, raster::Canvas, sound};
use crate::core::editor::{Editor, Words};
use egui::{Color32, CursorIcon, Id, Key, Modifiers, Painter, Pos2, Rect, Sense, TextureHandle, Ui, Vec2, pos2, vec2};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, sync::mpsc::Receiver};

/// The sounds as the add-on calls them, and as they are called here. The last one is for clips that only have one for everything.
const VOICES: [(&str, &str); 4] = [("Game", "Game audio"), ("System", "System audio"), ("Microphone", "Microphone"), ("Sound", "Volume")];
const SHAPES: [(&str, f32, f32); 4] = [("Original", 0.0, 0.0), ("16:9", 16.0, 9.0), ("9:16", 9.0, 16.0), ("1:1", 1.0, 1.0)];
const COLORS: [u32; 7] = [0xffffff, 0x141118, 0xff5f9e, 0xffd84a, 0xff4b4b, 0x4aa8ff, 0x4fe08a];
/// A piece is never shorter than this, in seconds of its clip.
const LEAST: f64 = 0.1;

#[derive(Clone, PartialEq, Debug)]
struct Piece { key: u64, file: String, from: f64, until: f64, speed: f64, /// 1 fills the picture
    zoom: f32, /// Which part is seen then, from 0 to 1
    at: [f32; 2], loud: [f32; 4] }
impl Piece { fn long(&self) -> f64 { (self.until - self.from).max(0.0) / self.speed } }
/// A text: where its middle is, and how high a line of it is compared to the picture
#[derive(Clone, PartialEq, Debug)]
struct Line { key: u64, text: String, at: [f32; 2], size: f32, color: u32, from: f64, until: f64 }
/// Everything that can be undone
#[derive(Clone, PartialEq, Debug, Default)]
struct Cutting { pieces: Vec<Piece>, lines: Vec<Line>, shape: usize }
impl Cutting {
    fn long(&self) -> f64 { self.pieces.iter().map(Piece::long).sum() }
    fn starts(&self) -> Vec<f64> { let mut at = 0.0; let mut all = vec![0.0]; for piece in &self.pieces { at += piece.long(); all.push(at) } all }
    /// Which piece is shown at this moment
    fn piece_at(&self, time: f64) -> Option<usize> { let starts = self.starts(); starts[1..].iter().position(|end| time < *end).or(self.pieces.len().checked_sub(1)) }
}
/// A clip that is used
struct Source { size: [f32; 2], fps: u32, seconds: f64, voices: Vec<usize>, small: Vec<Option<TextureHandle>> }

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Pick { #[default] None, Piece(u64), Line(u64) }
#[derive(Clone, PartialEq, Debug)]
enum Hold { /// The moment that is shown
    Head { played: bool }, Trim { key: u64, left: bool, was: Piece, start: f64 }, /// `off` = how far from its start it was taken
    Piece { key: u64, off: f64, moved: bool, to: usize }, Line { key: u64, side: i8, was: Line }, Crop { key: Option<u64>, was: Vec<Piece> }, Text { key: u64, was: [f32; 2] } }
/// What the mouse holds. `long` = how long everything was, because the scale stays while something is held.
#[derive(Clone, PartialEq, Debug)]
struct Drag { what: Hold, from: Pos2, long: f64, number: u64 }

#[derive(Default)]
pub struct Desk {
    engine: Option<Editor>, file: String, sources: HashMap<String, Source>, now: Cutting, first: Cutting, past: Vec<Cutting>, future: Vec<Cutting>, /// What was changed last, and when
    last: (String, f64), pick: Pick, time: f64, plays: bool, /// The last moment it told, and when that was
    heard: (f64, f64), /// The last thing it was asked for
    wish: u64, sent: Value, view: Value, /// How much of the line is seen, and from when on
    zoom: f64, from: f64, drag: Option<Drag>, count: u64, /// Clips that are still looked at
    adding: Vec<String>, making: Option<f32>, instead: bool, drawn: Option<Receiver<Vec<Words>>>, high: u32, seen: bool, /// The box of a new text is typed in right away
    focus: bool, /// When it broke the last time
    broke: Option<f64>, /// It is being closed
    over: bool, todo: Vec<Todo>, #[cfg(test)] told: Vec<Value>,
}
/// What is done after it was drawn
#[derive(Clone, PartialEq, Debug)]
enum Todo { Close, Save, Stop }

impl Desk {
    fn tell(&mut self, what: Value) { if let Some(engine) = &self.engine { engine.tell(&what) } #[cfg(test)] self.told.push(what) }
    fn key(&mut self) -> u64 { self.count += 1; self.count }
    fn changed(&self) -> bool { self.now != self.first }
    /// Which moment it is now. Between two news it goes on by itself.
    fn moment(&self) -> f64 { if self.plays { (self.heard.0 + (motion::now() - self.heard.1).clamp(0.0, 0.4)).min(self.now.long()) } else { self.time } }
    fn seek(&mut self, time: f64) {
        self.time = time.clamp(0.0, self.now.long());
        self.wish += 1;
        self.heard = (self.time, motion::now());
        let (time, wish) = (self.time, self.wish);
        self.tell(json!({ "do": "seek", "time": time, "wish": wish }))
    }
    fn play(&mut self, on: bool) {
        if on == self.plays || on && self.making.is_some() { return }
        self.time = self.moment();
        if on && self.time >= self.now.long() - 0.02 { self.time = 0.0 }
        self.plays = on;
        self.wish += 1;
        self.heard = (self.time, motion::now() + 0.1);
        let (time, wish) = (self.time, self.wish);
        if on { self.tell(json!({ "do": "seek", "time": time, "wish": wish })) }
        self.tell(json!({ "do": "play", "on": on, "wish": wish }));
        // It stops a moment later than the button was pressed.
        if !on { self.tell(json!({ "do": "seek", "time": time, "wish": wish })) }
    }

    /// Changes something that can be undone. The same change right after counts as one. With a # it is one for as long as it takes.
    fn change(&mut self, what: &str, change: impl FnOnce(&mut Cutting)) {
        let before = self.now.clone();
        change(&mut self.now);
        if self.now == before { return }
        let now = motion::now();
        let same = !what.is_empty() && self.last.0 == what && (what.starts_with('#') || now - self.last.1 < 1.0);
        if !same { self.past.push(before); if self.past.len() > 200 { self.past.remove(0); } }
        self.future.clear();
        self.last = (what.into(), now);
        self.tidy()
    }
    fn tidy(&mut self) {
        let gone = match self.pick { Pick::None => false, Pick::Piece(key) => !self.now.pieces.iter().any(|piece| piece.key == key), Pick::Line(key) => !self.now.lines.iter().any(|line| line.key == key) };
        if gone { self.pick = Pick::None }
        self.time = self.time.min(self.now.long())
    }
    fn undo(&mut self, back: bool) -> bool {
        let Some(other) = (if back { self.past.pop() } else { self.future.pop() }) else { return false };
        self.time = self.moment();
        let now = std::mem::replace(&mut self.now, other);
        if back { self.future.push(now) } else { self.past.push(now) }
        self.last = Default::default();
        self.tidy();
        true
    }

    fn piece(&self) -> Option<usize> { if let Pick::Piece(key) = self.pick { self.now.pieces.iter().position(|piece| piece.key == key) } else { None } }
    fn line(&self) -> Option<usize> { if let Pick::Line(key) = self.pick { self.now.lines.iter().position(|line| line.key == key) } else { None } }
    /// The pieces a setting counts for: the picked one, or all of them.
    fn meant(&self) -> std::ops::Range<usize> { self.piece().map_or(0..self.now.pieces.len(), |i| i..i + 1) }

    fn source(&self, file: &str) -> Option<&Source> { self.sources.get(file) }
    /// How large the finished video is.
    fn size(&self) -> [u32; 2] {
        let [wide, high] = self.source(&self.file).map_or([1280.0, 720.0], |source| source.size);
        let (_, a, b) = SHAPES[self.now.shape];
        let even = |x: f32| ((x / 2.0).round() as u32 * 2).clamp(128, 4096);
        if a == 0.0 { return [even(wide), even(high)] }
        // As sharp as the clip is, but never so small that it looks bad on a phone.
        let by = (wide / a).min(high / b).max(720.0 / a.min(b));
        [even(a * by), even(b * by)]
    }
    /// The zoom at which all of a piece is seen.
    fn whole(&self, piece: &Piece) -> f32 {
        let ([a, b], [wide, high]) = (self.source(&piece.file).map_or([16.0, 9.0], |source| source.size), self.size().map(|x| x as f32));
        let fit = (wide / a).min(high / b) / (wide / a).max(high / b);
        if fit > 0.985 { 1.0 } else { fit }
    }
    fn plan(&self) -> Value {
        let cuts: Vec<Value> = self.now.pieces.iter().map(|piece| {
            let loud: Map<String, Value> = VOICES.iter().zip(piece.loud).map(|(voice, loud)| (voice.0.to_owned(), json!(loud))).collect();
            json!({ "file": piece.file, "from": piece.from, "until": piece.until, "speed": piece.speed, "zoom": piece.zoom, "x": piece.at[0], "y": piece.at[1], "loud": loud })
        }).collect();
        let fps = self.now.pieces.iter().filter_map(|piece| self.source(&piece.file)).map(|source| source.fps).max().unwrap_or(60).clamp(24, 60);
        let [wide, high] = self.size();
        json!({ "cuts": cuts, "wide": wide, "high": high, "fps": fps })
    }
    /// Tells what was changed since the last time.
    fn sync(&mut self) {
        if self.now.pieces.is_empty() || self.now.pieces.iter().any(|piece| !self.sources.contains_key(&piece.file)) { return }
        let plan = self.plan();
        if plan == self.sent { return }
        let cuts = |plan: &Value| plan["cuts"].as_array().map(|all| all.iter().map(|cut| [&cut["file"], &cut["from"], &cut["until"], &cut["speed"]].map(Clone::clone)).collect::<Vec<_>>());
        let mut line = json!({ "do": "plan", "plan": plan });
        if cuts(&plan) != cuts(&self.sent) {
            self.time = self.moment();
            self.wish += 1;
            self.heard = (self.time, motion::now() + 0.1);
            (line["at"], line["wish"]) = (json!(self.time), json!(self.wish));
        }
        self.sent = plan;
        self.tell(line)
    }

    // What the buttons do

    fn split(&mut self) -> bool {
        let time = self.moment();
        let Some(i) = self.now.piece_at(time) else { return false };
        let piece = &self.now.pieces[i];
        let inside = piece.from + (time - self.now.starts()[i]) * piece.speed;
        if inside - piece.from < LEAST || piece.until - inside < LEAST { return false }
        let key = self.key();
        self.change("", |now| { let mut second = now.pieces[i].clone(); (second.key, second.from) = (key, inside); now.pieces[i].until = inside; now.pieces.insert(i + 1, second) });
        // It doesn't fly in from somewhere.
        motion::put(start_id(key), time as f32);
        self.pick = Pick::Piece(key);
        true
    }
    fn can_delete(&self) -> bool { self.line().is_some() || self.piece().is_some() && self.now.pieces.len() > 1 }
    fn delete(&mut self) -> bool {
        if !self.can_delete() { return false }
        if let Some(i) = self.line() { self.change("", |now| { now.lines.remove(i); }); return true }
        let Some(i) = self.piece() else { return false };
        let (time, starts) = (self.moment(), self.now.starts());
        // The moment that is shown stays the same where that is possible.
        self.time = if time >= starts[i + 1] { time - (starts[i + 1] - starts[i]) } else { time.min(starts[i]) };
        self.heard = (self.time, motion::now());
        self.change("", |now| { now.pieces.remove(i); });
        true
    }
    fn add(&mut self, file: &str) {
        if self.source(file).is_none() { self.adding.push(file.into()); return self.tell(json!({ "do": "look", "file": file })) }
        let long = self.source(file).map_or(0.0, |source| source.seconds);
        let mut piece = Piece { key: self.key(), file: file.into(), from: 0.0, until: long, speed: 1.0, zoom: 1.0, at: [0.5; 2], loud: [1.0; 4] };
        if self.now.shape == 0 { piece.zoom = self.whole(&piece) }
        let (key, i) = (piece.key, self.piece().map_or(self.now.pieces.len(), |i| i + 1));
        let start = self.now.starts()[i];
        self.change("", |now| now.pieces.insert(i, piece));
        motion::start(Id::new(("piece in", key)));
        motion::put(start_id(key), start as f32);
        self.pick = Pick::Piece(key);
        self.play(false);
        self.sync();
        self.seek(start)
    }
    fn write(&mut self) {
        let (long, key) = (self.now.long(), self.key());
        let time = self.moment().min((long - 1.0).max(0.0));
        self.play(false);
        self.change("", |now| now.lines.push(Line { key, text: tr("Text").into_owned(), at: [0.5, 0.8], size: 0.09, color: COLORS[0], from: time, until: (time + 3.0).min(long) }));
        self.pick = Pick::Line(key);
        self.seek(time + 0.001)
    }
    fn reshape(&mut self, shape: usize) {
        if shape == self.now.shape { return }
        self.change("", |now| now.shape = shape);
        let whole: Vec<f32> = self.now.pieces.iter().map(|piece| if shape == 0 { self.whole(piece) } else { 1.0 }).collect();
        for (piece, zoom) in self.now.pieces.iter_mut().zip(whole) { (piece.zoom, piece.at) = (zoom, [0.5; 2]) }
    }
}
impl Desk {
    fn quicken(&mut self, speed: f64) {
        // The moment stays on the same picture.
        let (time, meant) = (self.moment(), self.meant());
        let spot = self.now.piece_at(time).map(|i| (i, (time - self.now.starts()[i]) * self.now.pieces[i].speed));
        self.change("", |now| for piece in &mut now.pieces[meant] { piece.speed = speed });
        if let Some((i, inside)) = spot { self.time = self.now.starts()[i] + inside / self.now.pieces[i].speed; self.heard = (self.time, motion::now()) }
    }
}
fn start_id(key: u64) -> Id { Id::new(("piece start", key)) }

// Texts

/// Draws a text with an edge around it, so that it can be read on everything. The app and the finished video use the same.
fn paint_words(p: &Painter, middle: Pos2, words: &str, size: f32, wide: f32, color: Color32, draw: bool) -> Rect {
    let mut job = egui::text::LayoutJob::simple(words.into(), egui::FontId::new(size, egui::FontFamily::Name("o735".into())), color, wide);
    job.halign = egui::Align::Center;
    let text = p.layout_job(job);
    let at = pos2(middle.x, middle.y - text.size().y / 2.0);
    let edge = (size * 0.05).max(0.6);
    if draw {
        let light = color.r() as u32 * 3 + color.g() as u32 * 6 + color.b() as u32 > 900;
        let around = if light { Color32::from_rgb(12, 9, 14) } else { Color32::from_rgb(250, 248, 252) };
        for i in 0..16 { let turn = i as f32 * std::f32::consts::TAU / 16.0; p.galley_with_override_text_color(at + Vec2::angled(turn) * edge, text.clone(), around); }
        p.galley(at, text.clone(), color);
    }
    text.rect.translate(at.to_vec2()).expand(edge + 1.0)
}
/// The same as pictures for the finished video. Takes a moment.
fn pictures(lines: &[Line], size: [u32; 2], long: f64) -> Vec<Words> {
    let ctx = egui::Context::default();
    install(&ctx);
    for line in lines { read_letters(&line.text) }
    let mut canvas = Canvas::default();
    let pass = |draw: &mut dyn FnMut(&Painter), canvas: &mut Canvas, keep: bool| {
        more_fonts(&ctx);
        let mut input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(8192.0))), max_texture_side: Some(8192), ..Default::default() };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(1.0);
        let mut output = ctx.run_ui(input, |ui| draw(&ui.ctx().layer_painter(egui::LayerId::background())));
        canvas.learn(&mut output.textures_delta);
        if keep { let high = canvas.size[1]; canvas.draw(&ctx.tessellate(output.shapes, 1.0), 1.0, 0..high) }
        canvas.forget(&mut output.textures_delta)
    };
    // New letters only count from the next time on.
    for _ in 0..2 { pass(&mut |_| {}, &mut canvas, false) }
    let (wide, high) = (size[0] as f32, size[1] as f32);
    lines.iter().filter(|line| line.from < long && !line.text.trim().is_empty()).filter_map(|line| {
        let show = |middle: Pos2, canvas: &mut Canvas, keep: bool| { let mut r = Rect::NOTHING; pass(&mut |p| r = paint_words(p, middle, &line.text, line.size * high, wide * 0.94, raw(line.color), keep), canvas, keep); r };
        let middle = pos2(wide * line.at[0], high * line.at[1]);
        let r = show(pos2(4096.0, 4096.0), &mut canvas, false).translate(middle - pos2(4096.0, 4096.0));
        let (min, max) = (pos2(r.left().floor(), r.top().floor()), pos2(r.right().ceil(), r.bottom().ceil()));
        let box_ = [((max.x - min.x) as usize).clamp(1, 8192), ((max.y - min.y) as usize).clamp(1, 8192)];
        canvas.resize(box_);
        show(middle - min.to_vec2(), &mut canvas, true);
        Some(Words { at: [min.x as i32, min.y as i32], size: box_.map(|x| x as u32), from: line.from, until: line.until.min(long + 1.0), dots: canvas.pixels.as_flattened().to_vec() })
    }).collect()
}

// Opening and closing

impl App {
    pub fn open_editor(&mut self) {
        let file = self.clips.open.clone();
        if file.is_empty() || !self.addons.clipping || self.desk.is_some() { return }
        // The app starts anew after that.
        if self.toasts.iter().any(|toast| toast.id == "update" && toast.share.is_some() && !toast.leaving) { return self.bad("Downloading update") }
        self.leave_cinema();
        self.clips.let_player_go();
        let mut desk = Desk { file: file.clone(), zoom: 1.0, ..Default::default() };
        if !self.start_engine(&mut desk) { self.bad("The editor could not be started"); return self.open_clip(&file) }
        desk.tell(json!({ "do": "look", "file": file }));
        desk.adding.push(file);
        self.desk = Some(desk);
        self.open_layer(Layer::Editor)
    }
    fn start_engine(&self, desk: &mut Desk) -> bool {
        if cfg!(test) { return true }
        let ctx = self.ctx.clone();
        desk.engine = Editor::start(move || ctx.request_repaint()).inspect_err(|error| crate::core::log::error("Editor", error)).ok();
        desk.engine.is_some()
    }
    /// What ends the editor has to wait until it is closed.
    pub fn editor_busy(&mut self) -> bool { let busy = self.desk.as_ref().is_some_and(|desk| !desk.over); if busy { self.bad("Close the editor first") } busy }
    /// Whether there is something that would be lost.
    fn edited(&self) -> bool { self.desk.as_ref().is_some_and(|desk| !desk.over && desk.changed()) }
    pub fn close_editor(&mut self) {
        let Some(desk) = &mut self.desk else { return self.close_layer(Layer::Editor) };
        if desk.making.is_some() || desk.over { return }
        desk.play(false);
        if !desk.changed() { let file = desk.file.clone(); return self.leave_editor(&file) }
        self.discard(|app| if let Some(desk) = &app.desk { let file = desk.file.clone(); app.leave_editor(&file) })
    }
    fn discard(&mut self, then: impl FnOnce(&mut App) + 'static) { self.confirm(Dialog::new("Discard changes?", "Editor").danger(), "Discard", then) }
    /// Back to the player with this clip.
    fn leave_editor(&mut self, file: &str) {
        if let Some(desk) = &mut self.desk { desk.over = true }
        self.close_layer(Layer::Editor);
        self.open_clip(file)
    }
    /// The app is about to close. With unsaved changes it asks first.
    pub fn editor_holds(&mut self) -> bool {
        // The video that was just asked for has to get on its way first. After that it is waited for.
        if self.desk.as_ref().is_some_and(|desk| !desk.over && desk.drawn.is_some()) { self.later(0.1, |app| app.leave_app()); self.ctx.request_repaint_after_secs(0.12); return true }
        if !self.edited() || self.desk.as_ref().is_some_and(|desk| desk.making.is_some()) { return false }
        if self.window.minimized() { self.window.show() }
        self.leave_pill();
        if self.top() != Some(Layer::Popup) { self.discard(|app| { if let Some(desk) = &mut app.desk { desk.over = true } app.leave_app() }) }
        true
    }
    pub fn forget_edits(&mut self) { if let Some(desk) = &mut self.desk { desk.over = true } }

    /// Once for every picture of the window, before it is drawn.
    pub fn tend_editor(&mut self, frame: &mut eframe::Frame) {
        if !self.layers.contains(&Layer::Editor) { if self.desk.take().is_some() && Screen::edited(&self.clips.screen).is_some() && let Some(screen) = &mut self.clips.screen { screen.clear(frame) } return }
        // What nobody can see doesn't play.
        if motion::asleep() || self.covered(Layer::Editor) { self.rest_editor() }
        let Some(desk) = &mut self.desk else { return };
        if let Some((size, dots)) = desk.engine.as_mut().and_then(Editor::take) { Screen::edit(&mut self.clips.screen, frame, size, dots); desk.seen = true }
        let news = desk.engine.as_ref().map(Editor::news).unwrap_or_default();
        for v in news { self.editor_news(&v) }
        self.tell_editor()
    }
    /// A minimized window plays nothing.
    pub fn rest_editor(&mut self) { if let Some(desk) = self.desk.as_mut() { desk.play(false) } }
    pub fn tell_editor(&mut self) {
        let quiet = self.window.away.is_some() || self.clips.muted;
        let (volume, high) = (if quiet { 0.0 } else { self.clips.volume }, self.desk.as_ref().map_or(0, |desk| desk.high));
        let Some(desk) = self.desk.as_mut().filter(|desk| !desk.over) else { return };
        let view = json!({ "do": "view", "high": high, "volume": volume });
        if high > 0 && view != desk.view { desk.view = view.clone(); desk.tell(view) }
        if desk.making.is_none() { desk.sync() }
        let Some(words) = desk.drawn.as_ref().and_then(|drawn| drawn.try_recv().ok()) else { return };
        desk.drawn = None;
        desk.sync();
        let made = desk.engine.as_ref().map(|engine| engine.make(&desk.file, desk.instead, words));
        if let Some(Err(error)) = made { crate::core::log::error("Editor", &error); desk.making = None; self.bad("The video could not be saved") }
    }

    fn editor_news(&mut self, v: &Value) {
        let file = text(v, "file");
        let Some(desk) = self.desk.as_mut().filter(|desk| !desk.over) else { return };
        match text(v, "say").as_str() {
            "clip" => {
                let number = |name: &str| v[name].as_f64().unwrap_or(0.0);
                let voices = list(&v["voices"]).iter().filter_map(|voice| VOICES.iter().position(|known| Some(known.0) == voice.as_str())).collect();
                let small = desk.sources.remove(&file).map(|old| old.small).unwrap_or_default();
                desk.sources.insert(file.clone(), Source { size: [(number("wide") as f32).max(2.0), (number("high") as f32).max(2.0)], fps: number("fps") as u32, seconds: number("seconds"), voices, small });
                let Some(i) = desk.adding.iter().position(|waiting| *waiting == file) else { return };
                desk.adding.remove(i);
                if desk.now.pieces.is_empty() {
                    let key = desk.key();
                    desk.now.pieces.push(Piece { key, file, from: 0.0, until: number("seconds"), speed: 1.0, zoom: 1.0, at: [0.5; 2], loud: [1.0; 4] });
                    desk.first = desk.now.clone()
                } else { desk.add(&file) }
            }
            "small" => {
                let (i, count, wide, high) = (int(v, "i") as usize, (int(v, "of") as usize).clamp(1, 200), int(v, "wide") as usize, int(v, "high") as usize);
                use base64::Engine as _;
                let Ok(dots) = base64::engine::general_purpose::STANDARD.decode(text(v, "dots")) else { return };
                let Some(source) = desk.sources.get_mut(&file).filter(|_| i < count && wide > 0 && dots.len() == wide * high * 4) else { return };
                let picture = egui::ColorImage::new([wide, high], dots.chunks_exact(4).map(|dot| Color32::from_rgb(dot[2], dot[1], dot[0])).collect());
                source.small.resize_with(count, || None);
                source.small[i] = Some(self.ctx.load_texture("small", picture, egui::TextureOptions::LINEAR))
            }
            "now" => if v["wish"].as_u64().unwrap_or(0) >= desk.wish && desk.plays {
                desk.heard = (v["time"].as_f64().unwrap_or(0.0), motion::now());
                if v["play"] == false && desk.heard.0 >= desk.now.long() - 0.05 { (desk.plays, desk.time) = (false, desk.now.long()) }
            },
            "making" => if desk.making.is_some() { desk.making = Some(v["share"].as_f64().unwrap_or(0.0) as f32) },
            "kept" => {
                desk.making = None;
                self.pics.retain(|url, _| *url != cover_of(&file));
                sound::play("ok", 1.0);
                if flag(v, "asked") && !flag(v, "instead") { self.toast(super::layers::Toast::new("warn", "The clip was in use, so this was saved as a new one")) } else { self.ok("Clip saved") }
                self.leave_editor(&file);
                self.load_clips()
            }
            "failed" | "stopped" => {
                desk.making = None;
                desk.tell(json!({ "do": "go" }));
                if text(v, "say") == "failed" { let why = text(v, "text"); self.bad(if why == "The drive is almost full" { &why } else { "The video could not be saved" }) }
            }
            "bad" => {
                desk.adding.retain(|waiting| *waiting != file);
                let own = file == desk.file;
                self.bad("This clip can't be edited");
                if own { self.leave_editor(&file) }
            }
            "none" => { let file = desk.file.clone(); self.bad("This PC can't edit clips"); self.leave_editor(&file) }
            // Everything that was done is still known here, so it starts again.
            "gone" => {
                let mut desk = self.desk.take().unwrap_or_default();
                let (now, file, making) = (motion::now(), desk.file.clone(), desk.making.take().is_some());
                (desk.sent, desk.view, desk.plays, desk.drawn) = (Value::Null, Value::Null, false, None);
                let again = desk.broke.is_none_or(|before| now - before > 20.0) && self.start_engine(&mut desk);
                desk.broke = Some(now);
                if again { for file in desk.sources.keys().chain(&desk.adding).cloned().collect::<Vec<_>>() { desk.tell(json!({ "do": "look", "file": file })) } }
                let (time, known) = (desk.time, !desk.now.pieces.is_empty());
                if again && known { desk.sync(); desk.seek(time) }
                self.desk = Some(desk);
                if making { self.bad("The video could not be saved") }
                if !again { self.bad("The editor stopped working"); self.leave_editor(&file) }
            }
            _ => {}
        }
    }

    // Saving

    pub fn save_edit(&mut self) {
        let Some(desk) = self.desk.as_mut().filter(|desk| desk.making.is_none() && desk.changed() && !desk.over) else { return };
        desk.play(false);
        self.modal(Dialog::new("Save clip", "Editor").text("Save replaces this clip. The old one goes to the Recycle Bin.")
            .extra("Save as new clip", "plus", |app| { app.close_dialog(); app.make_edit(false) })
            .submit("Save", |app, _| { app.later(0.0, |app| app.make_edit(true)); true }))
    }
    fn make_edit(&mut self, instead: bool) {
        let Some(desk) = self.desk.as_mut().filter(|desk| desk.making.is_none() && !desk.over) else { return };
        desk.sync();
        (desk.making, desk.instead, desk.drag) = (Some(0.0), instead, None);
        motion::start(Id::new("making"));
        let (lines, size, long, ctx) = (desk.now.lines.clone(), desk.size(), desk.now.long(), self.ctx.clone());
        #[cfg(test)]
        desk.told.push(json!({ "do": "make", "instead": instead }));
        let (to, drawn) = std::sync::mpsc::channel();
        desk.drawn = Some(drawn);
        std::thread::spawn(move || { let _ = to.send(if lines.is_empty() { vec![] } else { pictures(&lines, size, long) }); ctx.request_repaint() });
    }

    /// Whether one of its keys was pressed.
    pub fn editor_keys(&mut self) {
        let ctx = self.ctx.clone();
        let typing = typing().is_some();
        let hit = |with: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(with, key));
        let plain = Modifiers::NONE;
        let Some(desk) = self.desk.as_mut().filter(|desk| desk.making.is_none() && !desk.over) else { return };
        if typing { return }
        if hit(plain, Key::Escape) { if desk.pick == Pick::None { self.close_editor() } else { desk.pick = Pick::None } return }
        if desk.now.pieces.is_empty() || desk.drag.is_some() { return }
        let frame = desk.now.piece_at(desk.time).and_then(|i| desk.source(&desk.now.pieces[i].file)).map_or(1.0 / 60.0, |source| 1.0 / source.fps.max(1) as f64);
        if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || hit(Modifiers::COMMAND, Key::Y) { if desk.undo(false) { sound::play("slide", 1.1) } return }
        if hit(Modifiers::COMMAND, Key::Z) { if desk.undo(true) { sound::play("slide", 0.9) } return }
        if hit(Modifiers::COMMAND, Key::S) { return self.save_edit() }
        if hit(plain, Key::Space) || hit(plain, Key::K) { let on = !desk.plays; return desk.play(on) }
        if hit(plain, Key::S) { let done = desk.split(); return sound::play(if done { "press" } else { "tick" }, 1.1) }
        if hit(plain, Key::Delete) || hit(plain, Key::Backspace) { if desk.delete() { sound::play("delete", 1.0) } return }
        for (key, step) in [(Key::ArrowRight, 1.0), (Key::ArrowLeft, -1.0)] {
            let far = hit(Modifiers::SHIFT, key);
            if far || hit(plain, key) { desk.play(false); let time = desk.time + step * if far { 1.0 } else { frame }; return desk.seek(time) }
        }
        if hit(plain, Key::Home) { return desk.seek(0.0) }
        if hit(plain, Key::End) { let long = desk.now.long(); desk.seek(long) }
    }

    // How it looks

    pub fn editor_rect(&self) -> Rect { Rect::from_center_size(self.shell.center(), (self.shell.size() * 0.97).min(vec2(1560.0, 1100.0))) }

    pub fn draw_editor(&mut self, ui: &mut Ui, r: Rect) {
        let Some(mut desk) = self.desk.take() else { return };
        let c = pal();
        let p = ui.painter().clone();
        p.rect_filled(r, 16.0, rgb(0x19101c));
        let making = desk.making;
        ui.scope(|ui| {
            if making.is_some() { ui.disable(); ui.set_opacity(0.55) }
            let lanes = lanes(&desk.now.lines).iter().map(|lane| lane + 1).max().unwrap_or(0);
            let foot = Rect::from_min_max(pos2(r.left(), r.bottom() - 138.0 - motion::soft(Id::new("text lanes"), lanes as f32) * LANE), r.max);
            let head = Rect::from_min_size(r.min, vec2(r.width(), 50.0));
            let side = Rect::from_min_max(pos2(r.right() - 250.0, head.bottom()), pos2(r.right(), foot.top()));
            let light = Rect::from_min_max(pos2(r.left() + 14.0, head.bottom()), pos2(side.left() - 4.0, foot.top() - 2.0));
            self.editor_head(ui, head, &mut desk);
            self.editor_video(ui, light, &mut desk);
            if !desk.now.pieces.is_empty() { self.editor_side(ui, side.shrink2(vec2(16.0, 2.0)), &mut desk); self.editor_foot(ui, foot, &mut desk) }
        });
        if let Some(share) = making {
            let e = motion::settle(motion::part(Id::new("making"), 0.45));
            let box_ = Rect::from_center_size(r.center() - vec2(0.0, 30.0), vec2(300.0, 118.0));
            moved(ui, box_.center(), 0.85 + 0.15 * e, Vec2::ZERO, |ui| {
                let p = ui.painter().clone();
                shadow(&p, box_, 18.0, 10.0, 40.0, rgba(0x00000090));
                p.rect_filled(box_, 18.0, rgb(0x2a1a2c));
                border(&p, box_, 18.0, 1.0, c.edge);
                text_center(&p, Rect::from_min_size(box_.min + vec2(0.0, 16.0), vec2(box_.width(), 22.0)), &format!("Saving {}%", (share * 100.0).round() as u32), outfit(16.0, 680), c.text);
                meter(&p, Rect::from_min_size(box_.min + vec2(24.0, 50.0), vec2(box_.width() - 48.0, 8.0)), motion::glide(Id::new("made"), share, 0.2));
                let button = Btn::new("Cancel", "").small();
                let w = button.width(ui).max(90.0);
                if button.show(ui, Rect::from_center_size(pos2(box_.center().x, box_.bottom() - 27.0), vec2(w, 32.0)), Id::new("stop making")) { desk.todo.push(Todo::Stop) }
            });
            motion::keep()
        }
        border(&p, r, 16.0, 1.0, c.edge);
        let todo = std::mem::take(&mut desk.todo);
        self.desk = Some(desk);
        for what in todo { match what { Todo::Close => self.close_editor(), Todo::Save => self.save_edit(), Todo::Stop => if let Some(desk) = &mut self.desk { if desk.drawn.take().is_some() { desk.making = None } else { desk.tell(json!({ "do": "stop" })) } } } }
    }

    fn editor_head(&mut self, ui: &mut Ui, r: Rect, desk: &mut Desk) {
        let c = pal();
        let y = r.center().y;
        let mut right = r.right() - 14.0;
        if Ic::new("x", "Close").color(rgb(0xd9c4d2)).show(ui, at(right - 32.0, y - 16.0, 32.0, 32.0), Id::new("close editor")) { desk.todo.push(Todo::Close) }
        right -= 42.0;
        let save = Btn::new("Save", "save").pink().small().off(!desk.changed());
        let w = save.width(ui);
        if save.show(ui, at(right - w, y - 16.0, w, 32.0), Id::new("save edit")) { desk.todo.push(Todo::Save) }
        right -= w + 14.0;
        for (icon, tip, back, off) in [("redo", "Redo", false, desk.future.is_empty()), ("undo", "Undo", true, desk.past.is_empty())] {
            if Ic::new(icon, tip).size(17.0).color(fade(rgb(0xf3e3ec), if off { 0.3 } else { 1.0 })).show(ui, at(right - 32.0, y - 16.0, 32.0, 32.0), Id::new(("edit", icon))) && desk.undo(back) { desk.drag = None }
            right -= 34.0
        }
        text_in(ui.painter(), Rect::from_min_max(pos2(r.left() + 18.0, r.top()), pos2(right - 10.0, r.bottom())), &own(&name_of(&desk.file)), outfit(16.0, 680), c.text);
    }

    /// Dragging something doesn't take the focus from a text box, but the keys are meant for that then.
    fn end_typing(&self) { self.ctx.memory_mut(|m| if let Some(id) = m.focused() { m.surrender_focus(id) }) }

    /// The video as it will be. Dragging moves the part that is seen, or a text.
    fn editor_video(&mut self, ui: &mut Ui, light: Rect, desk: &mut Desk) {
        let c = pal();
        let size = desk.size().map(|x| x as f32);
        let by = (light.width() / size[0]).min(light.height() / size[1]);
        let place = Rect::from_center_size(light.center(), vec2(size[0], size[1]) * by);
        desk.high = (place.height() * self.ctx.pixels_per_point()).round() as u32;
        let p = ui.painter().with_clip_rect(place.intersect(ui.clip_rect()));
        p.rect_filled(place, 0.0, Color32::BLACK);
        let moving = Screen::edited(&self.clips.screen).filter(|_| desk.seen);
        if let Some((texture, _)) = moving { picture(&p, place, 0.0, texture, Color32::WHITE) }
        else if let Some((texture, size)) = self.pic(&cover_of(&desk.file)) { let s = (place.width() / size.x).min(place.height() / size.y); picture(&p, Rect::from_center_size(place.center(), size * s), 0.0, texture, Color32::WHITE) }
        if moving.is_none() && motion::over(Id::new(("layer in", Layer::Editor)), 0.6) { super::kit::busy(&p, light.center(), 34.0, c.pink) }
        if desk.now.pieces.is_empty() { return }

        // The texts of this moment
        let (time, mut spots) = (desk.moment(), vec![]);
        for line in &desk.now.lines {
            read_letters(&line.text);
            if line.from > time + 1e-6 || line.until <= time || line.text.trim().is_empty() && desk.pick != Pick::Line(line.key) { continue }
            let middle = place.min + vec2(line.at[0], line.at[1]) * place.size();
            let r = paint_words(&p, middle, if line.text.trim().is_empty() { " " } else { &line.text }, line.size * place.height(), place.width() * 0.94, raw(line.color), true);
            spots.push((line.key, r.expand(4.0)))
        }
        let resp = ui.interact(place, Id::new("edited video"), Sense::click_and_drag());
        let mouse = self.ctx.input(|i| i.pointer.latest_pos()).unwrap_or_default();
        let over = spots.iter().rev().find(|spot| spot.1.contains(mouse)).copied();
        if resp.hovered() && let Some((key, r)) = over && desk.pick != Pick::Line(key) { border(&p, r, 6.0, 1.0, rgba(0xffffff66)) }
        if let Some((_, r)) = spots.iter().find(|spot| desk.pick == Pick::Line(spot.0)) { border(&p, *r, 6.0, 1.5, c.pink) }

        // The part of the picture that is cut off can be chosen.
        let shown = desk.now.piece_at(time);
        let room = shown.map_or(Vec2::ZERO, |i| room(desk, &desk.now.pieces[i]));
        let can = room.x.abs() > 2.0 || room.y.abs() > 2.0;
        if resp.hovered() { self.ctx.set_cursor_icon(if over.is_some() { CursorIcon::Move } else if can { if resp.is_pointer_button_down_on() { CursorIcon::Grabbing } else { CursorIcon::Grab } } else { CursorIcon::PointingHand }) }
        let (pressed, held) = (ui.input(|i| i.pointer.primary_pressed()), resp.is_pointer_button_down_on());
        if pressed && held && desk.drag.is_none() {
            self.end_typing();
            let (number, long) = (desk.key(), desk.now.long());
            let what = match over { Some((key, _)) => { desk.pick = Pick::Line(key); desk.now.lines.iter().find(|line| line.key == key).map(|line| Hold::Text { key, was: line.at }) } None if can => Some(Hold::Crop { key: desk.piece().and(shown).map(|i| desk.now.pieces[i].key), was: desk.now.pieces.clone() }), None => None };
            desk.drag = what.map(|what| Drag { what, from: mouse, long, number })
        }
        if let Some(Drag { what: what @ (Hold::Text { .. } | Hold::Crop { .. }), from, number, .. }) = desk.drag.clone() {
            let far = mouse - from;
            if !held { desk.drag = None } else if far.length() > 3.0 || desk.last.0 == format!("#{number}") {
                match what {
                    Hold::Text { key, was } => {
                        // The middle holds it a little.
                        let near = |x: f32, room: f32| if (x - 0.5).abs() * room < 7.0 { 0.5 } else { x.clamp(0.0, 1.0) };
                        let new = [near(was[0] + far.x / place.width(), place.width()), near(was[1] + far.y / place.height(), place.height())];
                        if new[0] == 0.5 { p.vline(place.center().x, place.y_range(), egui::Stroke::new(1.0, c.pink)); }
                        if new[1] == 0.5 { p.hline(place.x_range(), place.center().y, egui::Stroke::new(1.0, c.pink)); }
                        desk.change(&format!("#{number}"), |now| if let Some(line) = now.lines.iter_mut().find(|line| line.key == key) { line.at = new })
                    }
                    Hold::Crop { key, was } => {
                        let new = |was: f32, far: f32, room: f32| if room.abs() > 2.0 { (was + far / by / room).clamp(0.0, 1.0) } else { was };
                        desk.change(&format!("#{number}"), |now| for (piece, was) in now.pieces.iter_mut().zip(&was) { if key.is_none_or(|key| key == piece.key) { piece.at = [new(was.at[0], far.x, room.x), new(was.at[1], far.y, room.y)] } })
                    }
                    _ => {}
                }
            }
        }
        if resp.clicked() && over.is_none() { if desk.pick != Pick::None && desk.line().is_some() { desk.pick = Pick::None } else { let on = !desk.plays; sound::play("press", if on { 1.1 } else { 0.9 }); desk.play(on) } }
    }

    /// The settings: of everything, of the picked piece, or of a text.
    fn editor_side(&mut self, ui: &mut Ui, r: Rect, desk: &mut Desk) {
        let c = pal();
        let mut y = r.top();
        let p = ui.painter().clone();
        let mut row = |high: f32| { let q = at(r.left(), y, r.width(), high); y += high; q };
        let dim = rgb(0xbfa9b9);
        let label = |q: Rect, name: &str, value: &str| { text_in(&p, q, name, outfit(12.5, 560), dim); if !value.is_empty() { text_right(&p, q, &own(value), outfit(12.5, 560), c.text); } };

        if let Some(i) = desk.line() {
            let Line { key, mut text, size, color, .. } = desk.now.lines[i].clone();
            text_in(&p, row(30.0), "Text", outfit(15.0, 670), c.text);
            let id = Id::new(("edited text", key));
            if std::mem::take(&mut desk.focus) { self.focus_text(id) }
            if Text::new("Text").area().max(160).show(ui, row(74.0), id, &mut text).changed { desk.change(&format!("text {key}"), |now| now.lines[i].text = text) }
            row(12.0);
            label(row(20.0), "Size", "");
            let mut large = size;
            if slider(ui, row(26.0), Id::new(("text size", key)), &mut large, 0.03, 0.3, 0.005).0 { desk.change(&format!("size {key}"), |now| now.lines[i].size = large) }
            row(12.0);
            label(row(22.0), "Color", "");
            let q = row(30.0);
            for (n, other) in COLORS.into_iter().enumerate() {
                let spot = pos2(q.left() + 12.0 + n as f32 * (q.width() - 24.0) / 6.0, q.center().y);
                let id = Id::new(("text color", n));
                let resp = ui.interact(Rect::from_center_size(spot, Vec2::splat(28.0)), id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                hot(&resp);
                let grown = motion::spring(id.with("size"), if resp.is_pointer_button_down_on() { 8.5 } else if resp.hovered() { 11.5 } else { 10.0 });
                p.circle_filled(spot, grown, raw(other));
                p.circle_stroke(spot, grown, egui::Stroke::new(1.0, rgba(0xffffff55)));
                let on = motion::spring(id.with("on"), (color == other) as u8 as f32).max(0.0);
                if on > 0.01 { p.circle_stroke(spot, grown + 3.0 * on, egui::Stroke::new(2.0 * on.min(1.0), c.pink)); }
                if resp.clicked() { sound::play("press", 1.1); desk.change("", |now| now.lines[i].color = other) }
            }
            return
        }

        let one = desk.piece();
        let meant = desk.meant();
        let piece = desk.now.pieces[meant.start].clone();
        // Only the sounds that are there
        let voices: Vec<usize> = (0..4).filter(|voice| desk.now.pieces[meant.clone()].iter().any(|piece| desk.source(&piece.file).is_some_and(|source| source.voices.contains(voice)))).collect();
        text_in(&p, row(30.0), if one.is_some() { "This part" } else { "Whole video" }, outfit(15.0, 670), c.text);
        for voice in voices {
            // The piece that shows how loud it is has to have it.
            let mut loud = desk.now.pieces[meant.clone()].iter().find(|piece| desk.source(&piece.file).is_some_and(|source| source.voices.contains(&voice))).map_or(1.0, |piece| piece.loud[voice]);
            label(row(19.0), VOICES[voice].1, &format!("{}%", (loud * 100.0).round() as u32));
            if slider(ui, row(27.0), Id::new(("edit volume", voice)), &mut loud, 0.0, 2.0, 0.05).0 { desk.change(&format!("volume {voice} {one:?}"), |now| for piece in &mut now.pieces[meant.clone()] { piece.loud[voice] = loud }) }
        }
        row(8.0);
        let shown = SPEEDS.iter().find(|speed| speed.0 == piece.speed).map_or("1×", |speed| speed.1);
        let left = 88.0;
        let (names, boxes) = (row(20.0), row(34.0));
        let split = |q: Rect, n: usize| if n == 0 { Rect::from_min_size(q.min, vec2(left, q.height())) } else { Rect::from_min_max(pos2(q.left() + left + 10.0, q.top()), q.max) };
        label(split(names, 0), "Speed", "");
        label(split(names, 1), "Shape", "");
        self.dd(ui, split(boxes, 0), Id::new("edit speed"), "", &own(shown), ROW, move |_| Menu { search: Some(false), ..Menu::new(SPEEDS.iter().map(|speed| Opt::new(own(speed.1), "").value(speed.1)).collect(), shown, |app, o| if let (Some(desk), Some(speed)) = (&mut app.desk, SPEEDS.iter().find(|speed| speed.1 == o.value)) { desk.quicken(speed.0) }) });
        let shape = SHAPES[desk.now.shape].0;
        self.dd(ui, split(boxes, 1), Id::new("edit shape"), "", shape, ROW, move |_| Menu { search: Some(false), ..Menu::new(SHAPES.iter().map(|shape| Opt::new(shape.0, "").value(shape.0)).collect(), shape, |app, o| if let (Some(desk), Some(i)) = (&mut app.desk, SHAPES.iter().position(|shape| shape.0 == o.value)) { desk.reshape(i) }) });
        row(12.0);
        let least = desk.whole(&piece);
        let mut zoom = piece.zoom;
        label(row(19.0), "Zoom", &format!("{}%", (zoom * 100.0).round() as u32));
        if slider(ui, row(27.0), Id::new("edit zoom"), &mut zoom, least.min(1.0), 3.0, 0.01).0 {
            let zoom = if (zoom - 1.0).abs() < 0.025 { 1.0 } else { zoom };
            let least: Vec<f32> = desk.now.pieces.iter().map(|piece| desk.whole(piece)).collect();
            desk.change(&format!("zoom {one:?}"), |now| for i in meant { now.pieces[i].zoom = zoom.max(least[i].min(1.0)) })
        }
    }

    /// The buttons and the line with everything on it.
    fn editor_foot(&mut self, ui: &mut Ui, r: Rect, desk: &mut Desk) {
        let c = pal();
        let (y, color) = (r.top() + 21.0, rgb(0xf3e3ec));
        let mut x = r.left() + 12.0;
        let mut next = |wide: f32| { let q = at(x, y - 17.0, wide, 34.0); x += wide + 4.0; q };
        let plays = desk.plays;
        if Ic::new(if plays { "pause" } else { "play" }, if plays { "Pause" } else { "Play" }).fill(true).size(19.0).color(color).show(ui, next(36.0), Id::new("play edit")) { desk.play(!plays) }
        let silent = self.clips.muted || self.clips.volume <= 0.0;
        if Ic::new(if silent { "mute" } else { "sound" }, if silent { "Unmute" } else { "Mute" }).size(18.0).color(color).show(ui, next(34.0), Id::new("mute edit")) { self.clips.muted = !silent; if !self.clips.muted && self.clips.volume <= 0.0 { self.clips.volume = 0.5 } self.remember() }
        let tenths = |time: f64| format!("{}.{}", clock(time), (time.max(0.0) * 10.0) as u64 % 10);
        let q = next(150.0);
        text_in(ui.painter(), Rect::from_min_max(pos2(q.left() + 8.0, q.top()), q.max), &own(&format!("{} / {}", tenths(desk.moment()), tenths(desk.now.long()))), outfit(13.5, 560), color);

        let mut right = r.right() - 14.0;
        for (n, (icon, name, off)) in [("plus", "Add clip", false), ("text", "Text", false), ("trash", "Delete", !desk.can_delete()), ("cut", "Split", false)].into_iter().enumerate() {
            let button = Btn::new(name, icon).small().bare().off(off);
            let w = button.width(ui);
            let q = at(right - w, y - 16.0, w, 32.0);
            right -= w + 4.0;
            if n == 0 { self.clip_picker(ui, q, desk.file.clone()); continue }
            if button.show(ui, q, Id::new(("edit button", n))) { match n { 1 => { desk.write(); desk.focus = true } 2 => _ = desk.delete(), _ => if !desk.split() { sound::play("tick", 0.8) } } }
        }
        let track = Rect::from_min_max(pos2(r.left() + 16.0, r.top() + 42.0), pos2(r.right() - 16.0, r.bottom() - 12.0));
        self.editor_line(ui, track, desk, c)
    }
    /// Another clip from the gallery
    fn clip_picker(&mut self, ui: &mut Ui, r: Rect, main: String) {
        self.dd_with(ui, r, Id::new("add to edit"), move |app| {
            let options = app.clips.named().into_iter().map(|(file, name, seconds)| Opt::new(if file == main { name.clone() } else { name }, "").mine().image(cover_of(&file)).note(own(&clock(seconds.round()))).value(file)).collect();
            Menu { search: Some(true), width: 320.0, ..Menu::new(options, "", |app, o| if let Some(desk) = &mut app.desk { desk.add(&o.value) }) }
        }, |ui, resp, open| {
            let c = pal();
            let lit = motion::on(Id::new("add to edit lit"), resp.hovered() || open);
            let p = ui.painter();
            p.rect_filled(r, 9.0, fade(rgba(0xffffff1c), lit));
            let color = mix(rgb(0xf3e3ec), c.pink, if open { 1.0 } else { 0.0 });
            mark(p, pos2(r.left() + 17.0, r.center().y), "plus", 15.0, c.pink);
            text_in(p, Rect::from_min_max(pos2(r.left() + 30.0, r.top()), r.max), "Add clip", outfit(13.0, 620), color);
        })
    }

    /// Pieces and texts over time
    fn editor_line(&mut self, ui: &mut Ui, r: Rect, desk: &mut Desk, c: Pal) {
        let (long, time) = (desk.now.long(), desk.moment());
        let mouse = self.ctx.input(|i| i.pointer.latest_pos()).unwrap_or_default();
        let id = Id::new("edit line");
        let resp = ui.interact(r.expand2(vec2(10.0, 0.0)), id, Sense::click_and_drag());
        let (held, pressed) = (resp.is_pointer_button_down_on(), ui.input(|i| i.pointer.primary_pressed()));

        // The scale stays while something is held, and glides to the new one after that.
        let span_id = id.with("span");
        if let Some(drag) = &desk.drag { motion::put(span_id, drag.long as f32) }
        let all = (motion::soft(span_id, desk.drag.as_ref().map_or(long, |drag| drag.long) as f32) as f64).max(0.05);
        if resp.hovered() && desk.drag.is_none() {
            let (turn, side, shift) = ui.input(|i| (i.smooth_scroll_delta().y as f64, i.smooth_scroll_delta().x as f64, i.modifiers.shift));
            let span = all / desk.zoom;
            if shift || side != 0.0 { desk.from -= (if side != 0.0 { side } else { turn }) / r.width() as f64 * span }
            else if turn != 0.0 {
                let here = desk.from + ((mouse.x - r.left()) / r.width()) as f64 * span;
                desk.zoom = (desk.zoom * (turn / 220.0).exp()).clamp(1.0, (all / 1.0).max(1.0));
                desk.from = here - ((mouse.x - r.left()) / r.width()) as f64 * (all / desk.zoom)
            }
        }
        desk.zoom = desk.zoom.clamp(1.0, (all / 1.0).max(1.0));
        let span = all / desk.zoom;
        if desk.plays && (time > desk.from + span || time < desk.from) { desk.from = time - span * 0.05 }
        desk.from = desk.from.clamp(0.0, (all - span).max(0.0));
        let per = r.width() as f64 / span;
        // After its start was cut off, the piece glides back to where it belongs.
        let back = id.with("back");
        let shift = match &desk.drag { Some(Drag { what: Hold::Trim { key, left: true, was, .. }, .. }) => { let x = desk.now.pieces.iter().find(|piece| piece.key == *key).map_or(0.0, |piece| (piece.from - was.from) / piece.speed); motion::put(back, x as f32); x } _ => motion::soft(back, 0.0) as f64 };
        let from = desk.from - shift;
        let x = |time: f64| r.left() + ((time - from) * per) as f32;
        let when = |x: f32| from + (x - r.left()) as f64 / per;

        let rule = Rect::from_min_size(r.min, vec2(r.width(), 17.0));
        let lane = lanes(&desk.now.lines);
        let count = motion::soft(Id::new("text lanes"), lane.iter().map(|lane| lane + 1).max().unwrap_or(0) as f32);
        let track = Rect::from_min_size(pos2(r.left(), rule.bottom() + 3.0 + count * LANE), vec2(r.width(), TRACK));
        let p = ui.painter().with_clip_rect(Rect::from_min_max(pos2(r.left() - 12.0, r.top() - 6.0), pos2(r.right() + 12.0, r.bottom() + 8.0)).intersect(ui.clip_rect()));
        marks(&p, rule, when(rule.left()), per);

        // Where every piece is
        let (starts, trims) = (desk.now.starts(), matches!(desk.drag, Some(Drag { what: Hold::Trim { .. }, .. })));
        let taken = match &desk.drag { Some(Drag { what: Hold::Piece { key, off, moved: true, .. }, .. }) => Some((*key, when(mouse.x) - off)), _ => None };
        let mut order: Vec<usize> = (0..desk.now.pieces.len()).collect();
        if let Some((key, start)) = taken {
            let Some(i) = desk.now.pieces.iter().position(|piece| piece.key == key) else { return };
            order.remove(i);
            let middle = start + desk.now.pieces[i].long() / 2.0;
            let (mut at, mut to) = (0.0, 0);
            for other in &order { let long = desk.now.pieces[*other].long(); if middle > at + long / 2.0 { to += 1 } at += long }
            order.insert(to, i);
            if let Some(Drag { what: Hold::Piece { to: place, .. }, .. }) = &mut desk.drag { if *place != to { *place = to; sound::play("tick", 1.0) } }
        }
        let mut places = vec![(0.0, 0.0); order.len()];
        let mut at_ = 0.0;
        for i in order {
            let piece = &desk.now.pieces[i];
            let start = match taken { Some((key, start)) if key == piece.key => { motion::put(start_id(key), start as f32); start } _ if trims => { motion::put(start_id(piece.key), at_ as f32); at_ } _ => motion::soft(start_id(piece.key), at_ as f32) as f64 };
            places[i] = (start, start + piece.long());
            at_ += piece.long()
        }

        // What the mouse is over: an edge, a piece or a text
        let pill = |line: &Line, n: usize| Rect::from_min_max(pos2(x(line.from), rule.bottom() + 2.0 + lane[n] as f32 * LANE), pos2(x(line.until.min(long.max(line.from + 0.1))).max(x(line.from) + 8.0), rule.bottom() + 2.0 + lane[n] as f32 * LANE + LANE - 4.0));
        let side = |left: f32, right: f32| { let reach = if right - left > 34.0 { 9.0 } else { 4.0 }; if (mouse.x - left).abs() < reach { -1 } else if (mouse.x - right).abs() < reach { 1 } else { 0 } };
        let near_line = if resp.hovered() || held { desk.now.lines.iter().enumerate().map(|(n, line)| (line.key, pill(line, n))).find(|(_, q)| q.expand2(vec2(5.0, 1.0)).contains(mouse)).map(|(key, q)| (key, side(q.left(), q.right()))) } else { None };
        let near = if (resp.hovered() || held) && near_line.is_none() && mouse.y > track.top() - 2.0 && mouse.y < track.bottom() + 4.0 {
            // The picked one comes first, so that its edges can always be taken.
            let mut all: Vec<usize> = (0..places.len()).collect();
            all.sort_by_key(|i| Some(*i) != desk.piece());
            let edge = all.iter().find_map(|i| { let q = side(x(places[*i].0), x(places[*i].1)); (q != 0 && mouse.x > x(places[*i].0) - 5.0 && mouse.x < x(places[*i].1) + 5.0).then_some((*i, q)) });
            edge.or_else(|| all.iter().find(|i| mouse.x >= x(places[**i].0) && mouse.x < x(places[**i].1)).map(|i| (*i, 0)))
        } else { None };
        if desk.drag.is_none() && resp.hovered() { self.ctx.set_cursor_icon(match (near_line, near) { (Some((_, 0)), _) => CursorIcon::Grab, (Some(_), _) | (_, Some((_, -1 | 1))) => CursorIcon::ResizeHorizontal, _ => CursorIcon::PointingHand }) }

        // Something is taken
        if pressed && held && desk.drag.is_none() {
            self.end_typing();
            desk.time = time;
            let number = desk.key();
            let what = if let Some((key, side)) = near_line {
                desk.pick = Pick::Line(key);
                desk.play(false);
                desk.now.lines.iter().find(|line| line.key == key).map(|was| Hold::Line { key, side, was: was.clone() })
            } else if let Some((i, edge)) = near {
                let piece = desk.now.pieces[i].clone();
                desk.pick = Pick::Piece(piece.key);
                if edge != 0 { desk.play(false); Some(Hold::Trim { key: piece.key, left: edge < 0, start: starts[i], was: piece }) }
                else { Some(Hold::Piece { key: piece.key, off: when(mouse.x) - starts[i], moved: false, to: i }) }
            } else {
                if mouse.y > track.top() { desk.pick = Pick::None }
                let played = desk.plays;
                desk.play(false);
                Some(Hold::Head { played })
            };
            desk.drag = what.map(|what| Drag { what, from: mouse, long: all.max(long), number })
        }
        let mut done = None;
        if let Some(Drag { what, from: start, number, .. }) = desk.drag.clone() {
            let (far, name) = ((mouse.x - start.x) as f64 / per, format!("#{number}"));
            // The line that shows the moment holds edges a little.
            let hold = |at: f64, stops: &[f64]| stops.iter().copied().filter(|stop| (stop - at).abs() * per < 6.0).min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs())).unwrap_or(at);
            match what {
                Hold::Head { played } => { self.ctx.set_cursor_icon(CursorIcon::PointingHand); let to = when(mouse.x).clamp(0.0, long); if (to - desk.time).abs() > 1e-4 { desk.seek(to) } if !held { done = Some(played) } }
                Hold::Trim { key, left, was, start: begin } => {
                    self.ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
                    let most = desk.source(&was.file).map_or(was.until, |source| source.seconds);
                    if far != 0.0 && held && let Some(i) = desk.now.pieces.iter().position(|piece| piece.key == key) {
                        if left { let from = (was.from + far * was.speed).clamp(0.0, (was.until - LEAST).max(0.0)); desk.change(&name, |now| now.pieces[i].from = from) }
                        else { let until = (was.until + far * was.speed).clamp(was.from + LEAST, most.max(was.from + LEAST)); desk.change(&name, |now| now.pieces[i].until = until) }
                        // The picture at the edge is shown.
                        let edge = if left { begin + 0.0005 } else { begin + desk.now.pieces[i].long() - 0.01 };
                        desk.sync();
                        if (desk.time - edge).abs() > 1e-4 || left { desk.seek(edge) }
                    }
                    if !held { done = Some(false) }
                }
                Hold::Piece { key, off, moved, to } => {
                    if moved { self.ctx.set_cursor_icon(CursorIcon::Grabbing) }
                    let apart = (mouse.x - start.x).abs() > 6.0;
                    // A single piece has nowhere to go, so the moment follows the mouse.
                    if apart && !moved && desk.now.pieces.len() < 2 { let played = desk.plays; desk.play(false); if let Some(drag) = &mut desk.drag { drag.what = Hold::Head { played } } }
                    else if apart && !moved { desk.play(false); if let Some(drag) = &mut desk.drag { drag.what = Hold::Piece { key, off, moved: true, to } } }
                    if !held {
                        if moved { desk.change("", |now| if let Some(i) = now.pieces.iter().position(|piece| piece.key == key) { let piece = now.pieces.remove(i); now.pieces.insert(to.min(now.pieces.len()), piece) }); sound::play("drop", 1.0) }
                        else { let to = when(start.x).clamp(0.0, long); desk.seek(to) }
                        done = Some(false)
                    }
                }
                Hold::Line { key, side, was } => {
                    self.ctx.set_cursor_icon(if side == 0 { CursorIcon::Grabbing } else { CursorIcon::ResizeHorizontal });
                    if held && (mouse.x - start.x).abs() > 2.0 {
                        let mut stops = starts.clone();
                        stops.push(desk.time);
                        let (from, until) = match side {
                            -1 => (hold(was.from + far, &stops).clamp(0.0, (was.until - 0.1).max(0.0)), was.until),
                            1 => (was.from, hold(was.until + far, &stops).clamp(was.from + 0.1, long.max(was.from + 0.1))),
                            _ => { let wide = was.until - was.from; let from = hold(was.from + far, &stops).clamp(0.0, (long - wide.min(long)).max(0.0)); (from, from + wide) }
                        };
                        desk.change(&name, |now| if let Some(line) = now.lines.iter_mut().find(|line| line.key == key) { (line.from, line.until) = (from, until) })
                    }
                    if !held { done = Some(false); let (from, until) = desk.now.lines.iter().find(|line| line.key == key).map_or((0.0, 0.0), |line| (line.from, line.until)); if desk.time < from || desk.time >= until { desk.seek(from + 0.001) } }
                }
                _ => {}
            }
        }
        if let Some(played) = done { desk.drag = None; if played { desk.play(true) } }

        // The pieces. The one that is held lies above the others.
        let mut all: Vec<usize> = (0..places.len()).collect();
        all.sort_by_key(|i| taken.is_some_and(|taken| taken.0 == desk.now.pieces[*i].key));
        for i in all {
            let (Some(piece), (start, end)) = (desk.now.pieces.get(i), places[i]) else { continue };
            let (left, right) = (x(start), x(end));
            if right < r.left() - 14.0 || left > r.right() + 14.0 { continue }
            let own_id = Id::new(("edit piece", piece.key));
            let lift = motion::spring(own_id.with("lift"), if taken.is_some_and(|taken| taken.0 == piece.key) { 1.0 } else { 0.0 });
            let born = motion::settle(motion::part(Id::new(("piece in", piece.key)), 0.4));
            let gap = if right - left > 6.0 { 1.0 } else { 0.0 };
            let q = Rect::from_min_max(pos2(left + gap, track.top() - 3.0 * lift), pos2(right - gap, track.bottom() - 3.0 * lift)).scale_from_center2(vec2(1.0, (0.7 + 0.3 * born) * (1.0 + 0.04 * lift)));
            if lift > 0.01 { shadow(&p, q, 8.0, 6.0 * lift, 20.0 * lift, rgba(0x000000a0)) }
            p.rect_filled(q, 8.0, rgb(0x3a2638));
            if let Some(source) = desk.source(&piece.file) { strip(&p, q, r, source, piece, per) }
            let picked = desk.pick == Pick::Piece(piece.key);
            let lit = motion::on(own_id.with("lit"), near.is_some_and(|near| near.0 == i) && desk.drag.is_none() || picked);
            if piece.speed != 1.0 && q.width() > 44.0 {
                let name = SPEEDS.iter().find(|speed| speed.0 == piece.speed).map_or(String::new(), |speed| speed.1.into());
                let w = width(&p, &own(&name), outfit(11.0, 670)) + 12.0;
                let tag = at(q.left().max(r.left()) + 12.0, q.top() + 5.0, w, 17.0);
                p.rect_filled(tag, 5.0, rawa(0x120914c0));
                text_center(&p, tag, &own(&name), outfit(11.0, 670), Color32::WHITE)
            }
            let on = motion::spring(own_id.with("on"), picked as u8 as f32).clamp(0.0, 1.3);
            border(&p, q, 8.0, 1.0 + on, mix(fade(rgba(0xffffff50), lit), c.pink, on));
            // Two small lines at its ends, to shorten it
            if lit > 0.0 && q.width() > 26.0 { for x in [q.left() + 5.5, q.right() - 5.5] { let bar = Rect::from_center_size(pos2(x, q.center().y), vec2(3.0, 20.0)); p.rect_filled(bar.expand(1.0), 2.5, fade(rawa(0x12091490), lit)); p.rect_filled(bar, 1.5, fade(if picked { c.pink } else { Color32::WHITE }, lit)); } }
        }

        for (n, line) in desk.now.lines.iter().enumerate() {
            let q = pill(line, n);
            if q.right() < r.left() || q.left() > r.right() || line.from >= long { continue }
            let picked = desk.pick == Pick::Line(line.key);
            let on = motion::on(Id::new(("edit text pill", line.key)), picked || near_line.is_some_and(|near| near.0 == line.key));
            p.rect_filled(q, 6.0, mix(fade(c.pink, 0.45), c.pink, on));
            let words = p.with_clip_rect(q.shrink2(vec2(6.0, 0.0)).intersect(p.clip_rect()));
            text_in(&words, Rect::from_min_max(pos2(q.left().max(r.left()) + 8.0, q.top()), pos2(q.right().max(q.left() + 9.0), q.bottom())), &own(&line.text.replace('\n', " ")), outfit(11.5, 620), rgb(0x201018));
            if picked { border(&p, q, 6.0, 1.5, rgb(0xfff7fb)) }
        }

        // The moment that is shown
        let now = x(desk.moment());
        if now >= r.left() - 1.0 && now <= r.right() + 1.0 {
            p.rect_filled(Rect::from_min_max(pos2(now - 1.0, rule.top() + 8.0), pos2(now + 1.0, track.bottom() + 4.0)), 1.0, rgb(0xfff7fb));
            let big = motion::spring(id.with("head"), if matches!(desk.drag, Some(Drag { what: Hold::Head { .. }, .. })) { 7.5 } else { 5.5 });
            p.circle_filled(pos2(now, rule.top() + 7.0), big, rgb(0xfff7fb));
            p.circle_filled(pos2(now, rule.top() + 7.0), (big - 2.5).max(0.0), c.pink);
        }
        if desk.zoom > 1.001 {
            let bar = Rect::from_min_max(pos2(r.left(), r.bottom() + 1.0), pos2(r.right(), r.bottom() + 7.0));
            let part = Rect::from_min_size(pos2(bar.left() + (desk.from / (span * desk.zoom)) as f32 * bar.width(), bar.top()), vec2((bar.width() / desk.zoom as f32).max(24.0), 6.0));
            let resp = ui.interact(bar.expand2(vec2(0.0, 2.0)), id.with("bar"), Sense::drag()).on_hover_cursor(CursorIcon::PointingHand);
            desk.from += (resp.drag_delta().x / bar.width()) as f64 * span * desk.zoom;
            p.rect_filled(part, 3.0, mix(rgba(0xffffff40), c.pink, motion::on(id.with("bar lit"), resp.hovered() || resp.dragged())));
        }
    }
}
const TRACK: f32 = 56.0;
const LANE: f32 = 24.0;

/// How far a piece can be moved inside of the picture, in pixels of the finished video. Less than nothing = it is larger.
fn room(desk: &Desk, piece: &Piece) -> Vec2 {
    let ([a, b], [wide, high]) = (desk.source(&piece.file).map_or([16.0, 9.0], |source| source.size), desk.size().map(|x| x as f32));
    let by = (wide / a).max(high / b) * piece.zoom;
    vec2(wide - a * by, high - b * by)
}
/// Texts that are shown at the same time lie below each other. There are three rows at most.
fn lanes(lines: &[Line]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..lines.len()).collect();
    order.sort_by(|a, b| lines[*a].from.total_cmp(&lines[*b].from));
    let (mut ends, mut all) = ([f64::MIN; 3], vec![0; lines.len()]);
    for i in order { let lane = ends.iter().position(|end| *end <= lines[i].from + 1e-6).unwrap_or(2); ends[lane] = ends[lane].max(lines[i].until); all[i] = lane }
    all
}
/// Small lines and times above everything
fn marks(p: &Painter, r: Rect, from: f64, per: f64) {
    const STEPS: [f64; 11] = [0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0];
    let step = STEPS.into_iter().find(|step| step * per > 74.0).unwrap_or(300.0);
    let color = rgb(0x8f7a8a);
    let mut i = (from / step).floor().max(0.0);
    while r.left() + ((i * step - from) * per) as f32 <= r.right() {
        let x = r.left() + ((i * step - from) * per) as f32;
        for part in 1..4 { let x = x + (step / 4.0 * part as f64 * per) as f32; if x <= r.right() { p.rect_filled(at(x, r.center().y - 1.5, 1.0, 3.0), 0.0, fade(color, 0.6)); } }
        let text = if step < 1.0 { format!("{}.{:02}", clock(i * step), ((i * step * 100.0).round() as u64) % 100) } else { clock((i * step).round()) };
        let words = p.layout_no_wrap(text, outfit(10.5, 560), color);
        // The first one would stand outside.
        p.galley(pos2((x - words.size().x / 2.0).max(r.left()), r.center().y - words.size().y / 2.0), words, color);
        i += 1.0
    }
}
/// The small pictures of a piece. They stay where they are in the clip when something is cut off.
fn strip(p: &Painter, q: Rect, seen: Rect, source: &Source, piece: &Piece, per: f64) {
    let count = source.small.len();
    let Some(size) = source.small.iter().flatten().next().map(|small| small.size_vec2()) else { return };
    let wide = (q.height() * size.x / size.y).max(8.0);
    let left = q.left() - (piece.from / piece.speed * per) as f32;
    let (first, last) = (q.left().max(seen.left() - 14.0), q.right().min(seen.right() + 14.0));
    let mut n = ((first - left) / wide).floor().max(0.0);
    while left + n * wide < last {
        let tile = Rect::from_min_size(pos2(left + n * wide, q.top()), vec2(wide, q.height()));
        let time = ((n + 0.5) * wide) as f64 / per * piece.speed;
        let i = ((time / source.seconds.max(0.01) * count as f64) as usize).min(count - 1);
        let near = source.small[i].as_ref().or_else(|| source.small[..i].iter().rev().flatten().next()).or_else(|| source.small.iter().flatten().next());
        let part = tile.intersect(q);
        if let Some(small) = near && part.width() > 0.0 {
            let uv = Rect::from_min_max(pos2((part.left() - tile.left()) / wide, 0.0), pos2((part.right() - tile.left()) / wide, 1.0));
            let round = egui::CornerRadius { nw: if part.left() <= q.left() + 0.5 { 8 } else { 0 }, sw: if part.left() <= q.left() + 0.5 { 8 } else { 0 }, ne: if part.right() >= q.right() - 0.5 { 8 } else { 0 }, se: if part.right() >= q.right() - 0.5 { 8 } else { 0 } };
            p.add(egui::epaint::RectShape::filled(part, round, Color32::WHITE).with_texture(small.id(), uv));
        }
        n += 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::app::check;

    fn source(wide: f32, high: f32, seconds: f64, voices: &[usize]) -> Source { Source { size: [wide, high], fps: 60, seconds, voices: voices.to_vec(), small: vec![] } }
    fn desk() -> Desk {
        let mut desk = Desk { file: "a".into(), zoom: 1.0, ..Default::default() };
        desk.sources.insert("a".into(), source(1920.0, 1080.0, 10.0, &[0, 2]));
        desk.sources.insert("b".into(), source(1080.0, 1920.0, 4.0, &[3]));
        let key = desk.key();
        desk.now.pieces.push(Piece { key, file: "a".into(), from: 0.0, until: 10.0, speed: 1.0, zoom: 1.0, at: [0.5; 2], loud: [1.0; 4] });
        desk.first = desk.now.clone();
        desk
    }
    fn parts(desk: &Desk) -> Vec<(String, f64, f64)> { desk.now.pieces.iter().map(|piece| (piece.file.clone(), (piece.from * 100.0).round() / 100.0, (piece.until * 100.0).round() / 100.0)).collect() }
    fn part(file: &str, from: f64, until: f64) -> (String, f64, f64) { (file.into(), from, until) }

    #[test]
    fn cuts_and_joins() {
        let mut desk = desk();
        assert!(!desk.split() && !desk.can_delete() && !desk.changed(), "nothing to cut at the very start, and the only piece stays");
        desk.time = 4.0;
        assert!(desk.split());
        desk.time = 6.0;
        assert!(desk.split());
        assert_eq!(parts(&desk), [part("a", 0.0, 4.0), part("a", 4.0, 6.0), part("a", 6.0, 10.0)]);
        desk.pick = Pick::Piece(desk.now.pieces[1].key);
        desk.time = 7.0;
        assert!(desk.delete());
        assert_eq!((parts(&desk), desk.now.long(), desk.time), (vec![part("a", 0.0, 4.0), part("a", 6.0, 10.0)], 8.0, 5.0), "the same picture is still shown");
        assert_eq!(desk.pick, Pick::None);

        desk.pick = Pick::Piece(desk.now.pieces[0].key);
        desk.add("b");
        assert_eq!(parts(&desk), [part("a", 0.0, 4.0), part("b", 0.0, 4.0), part("a", 6.0, 10.0)], "behind the picked one");
        assert!((desk.now.pieces[1].zoom - 0.3164).abs() < 0.001, "an upright clip is shown whole");
        assert_eq!(desk.time, 4.0, "its start is shown");
        desk.add("c");
        assert_eq!((desk.adding.len(), desk.now.pieces.len(), &desk.told.last().unwrap()["file"]), (1, 3, &json!("c")), "one that isn't known yet is looked at first");

        for count in [2, 3, 2, 1] { assert!(desk.undo(true)); assert_eq!(desk.now.pieces.len(), count) }
        assert!(!desk.undo(true) && !desk.changed());
        for count in [2, 3, 2, 3] { assert!(desk.undo(false)); assert_eq!(desk.now.pieces.len(), count) }
        assert!(!desk.undo(false));
        desk.undo(true);
        desk.change("", |now| now.shape = 2);
        assert!(!desk.undo(false), "after a new change there is nothing to bring back");

        // Everything a slider does in one go is one step.
        let before = desk.past.len();
        for loud in [0.9, 0.8, 0.7] { desk.change("volume", |now| now.pieces[0].loud[0] = loud) }
        desk.change("volume", |now| now.pieces[0].loud[0] = 0.7);
        assert_eq!(desk.past.len(), before + 1);
        desk.undo(true);
        assert_eq!(desk.now.pieces[0].loud[0], 1.0)
    }

    #[test]
    fn speeds_and_shapes() {
        let mut desk = desk();
        desk.time = 5.0;
        desk.split();
        desk.pick = Pick::Piece(desk.now.pieces[0].key);
        desk.time = 3.0;
        desk.quicken(2.0);
        assert_eq!((desk.now.long(), desk.time, desk.now.pieces[1].speed), (7.5, 1.5, 1.0), "only the picked one, and the same picture is shown");
        desk.pick = Pick::None;
        desk.quicken(0.5);
        assert_eq!((desk.now.long(), desk.time), (20.0, 6.0), "nothing picked means all of it");

        assert_eq!(desk.size(), [1920, 1080]);
        desk.now.pieces[0].zoom = 1.7;
        desk.reshape(0);
        assert_eq!(desk.now.pieces[0].zoom, 1.7, "the same shape again changes nothing");
        for (shape, size) in [(1, [1920, 1080]), (2, [720, 1280]), (3, [1080, 1080]), (0, [1920, 1080])] { desk.reshape(shape); assert_eq!(desk.size(), size, "{shape}"); }
        desk.sources.insert("a".into(), source(641.0, 361.0, 10.0, &[]));
        assert_eq!(desk.size(), [642, 362], "even, as videos need it");
        desk.reshape(2);
        assert_eq!(desk.size(), [720, 1280], "never too small for a phone");

        desk.add("b");
        desk.reshape(0);
        let last = desk.now.pieces.iter().find(|piece| piece.file == "b").unwrap();
        assert!(last.zoom < 0.4 && desk.now.pieces[0].zoom == 1.0);
        let plan = desk.plan();
        assert_eq!((plan["cuts"].as_array().unwrap().len(), &plan["wide"], &plan["fps"], &plan["cuts"][0]["loud"]["Microphone"]), (3, &json!(642), &json!(60), &json!(1.0)));
        let line = |from, until| Line { key: 0, text: String::new(), at: [0.5; 2], size: 0.1, color: 0, from, until };
        assert_eq!(lanes(&[line(0.0, 3.0), line(3.0, 5.0), line(1.0, 4.0), line(3.5, 6.0)]), [0, 0, 1, 2], "texts at the same time lie below each other");
    }

    /// What was told is told once, and old news don't move the moment back.
    #[test]
    fn talks_with_the_program() {
        let mut desk = desk();
        desk.sync();
        desk.sync();
        assert_eq!(desk.told.len(), 1);
        desk.change("", |now| now.pieces[0].loud[0] = 0.5);
        desk.sync();
        assert!(desk.told[1]["at"].is_null() && desk.told[1]["plan"]["cuts"][0]["loud"]["Game"] == 0.5, "another volume doesn't stop the sound");
        desk.change("", |now| now.pieces[0].until = 8.0);
        desk.sync();
        assert!(desk.told[2]["at"] == 0.0 && desk.told[2]["wish"] == desk.wish);
        desk.seek(99.0);
        assert_eq!(desk.time, 8.0);
        desk.play(true);
        assert!(desk.plays && desk.time == 0.0, "at the end it starts again");
        desk.play(false);
        assert_eq!(desk.told.last().unwrap()["do"], "seek", "where it stops is what is shown")
    }

    /// The pictures of texts are as large as the text, and not empty.
    #[test]
    fn draws_texts_for_the_video() {
        let line = |text: &str, color, at, size| Line { key: 0, text: text.into(), at, size, color, from: 0.0, until: 3.0 };
        let start = std::time::Instant::now();
        let all = pictures(&[line("Best win ever", 0xffffff, [0.5, 0.5], 0.1), line("Привет 🎉\n日本", 0xff0000, [0.5, 0.9], 0.05), line("  ", 0xffffff, [0.5, 0.5], 0.1), line("A very long text that has to go on in the next line because it is so long", 0xffffff, [0.5, 0.5], 0.1)], [1280, 720], 10.0);
        println!("{} ms", start.elapsed().as_millis());
        assert_eq!(all.len(), 3, "an empty one is left out");
        for words in &all {
            let (wide, high) = (words.size[0] as usize, words.size[1] as usize);
            println!("{}x{} at {:?}", wide, high, words.at);
            assert_eq!(words.dots.len(), wide * high * 4);
            let solid = words.dots.chunks_exact(4).filter(|dot| dot[3] == 255).count();
            assert!(solid * 12 > wide * high, "{solid} of {}", wide * high);
            assert!(words.dots.chunks_exact(4).all(|dot| dot[0].max(dot[1]).max(dot[2]) <= dot[3]), "the colors are multiplied already");
            let edge = (0..wide).any(|x| words.dots[x * 4 + 3] > 0 || words.dots[((high - 1) * wide + x) * 4 + 3] > 0) || (0..high).any(|y| words.dots[y * wide * 4 + 3] > 0 || words.dots[(y * wide + wide - 1) * 4 + 3] > 0);
            assert!(!edge, "nothing is cut off");
        }
        let [first, second, long] = &all[..] else { unreachable!() };
        assert!((first.at[0] * 2 + first.size[0] as i32 - 1280).abs() < 6 && (first.at[1] * 2 + first.size[1] as i32 - 720).abs() < 12, "in the middle");
        assert!(second.dots.chunks_exact(4).any(|dot| dot[2] == 255 && dot[1] == 0 && dot[0] == 0), "blue, green, red: this one is red");
        assert!(long.size[0] < 1280 && long.size[1] * 2 > first.size[1] * 3, "it goes on in the next line");
    }

    /// The whole screen: opening, cutting with the mouse, texts, saving, closing.
    #[test]
    fn edits_on_the_screen() {
        let (mut app, _) = check::app(move |_, op, _| Ok(if op == "clips.list" { json!([{"file": "C:\\a.mp4", "name": "a", "game": "Roblox", "program": "", "tag": "", "seconds": 10.0}, {"file": "C:\\b.mp4", "name": "b", "game": "Roblox", "program": "", "tag": "", "seconds": 4.0}]) } else { Value::Null }));
        let ctx = app.ctx.clone();
        install(&ctx);
        app.addons.clipping = true;
        let time = std::cell::Cell::new(0.0);
        let pass = |app: &mut App, events: Vec<egui::Event>| for events in [events, vec![], vec![]] {
            time.set(time.get() + 0.05);
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1144.0, 804.0))), time: Some(time.get()), events, ..Default::default() };
            let mut shown = ctx.run_ui(input, |ui| {
                motion::begin(&ctx, false, false, 0.0);
                super::super::kit::begin(&ctx);
                app.shell = ctx.content_rect();
                if !app.layers.contains(&Layer::Editor) { app.desk = None }
                app.receive();
                app.tell_editor();
                app.keys();
                app.draw_layers();
                app.draw_menu();
                _ = ui;
                motion::end(&ctx)
            });
            shown.textures_delta.clear()
        };
        let wait = |app: &mut App, count: usize| for _ in 0..count { pass(app, vec![]) };
        let button = |at: Pos2, pressed: bool| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let click = |app: &mut App, at: Pos2| { time.set(time.get() + 1.0); pass(app, vec![egui::Event::PointerMoved(at)]); pass(app, vec![button(at, true)]); pass(app, vec![button(at, false)]) };
        let drag = |app: &mut App, from: Pos2, to: Pos2| {
            time.set(time.get() + 1.0);
            pass(app, vec![egui::Event::PointerMoved(from)]);
            pass(app, vec![button(from, true)]);
            for step in 1..=4 { pass(app, vec![egui::Event::PointerMoved(from + (to - from) * step as f32 / 4.0)]) }
            pass(app, vec![button(to, false)]);
            wait(app, 8)
        };
        let key = |app: &mut App, key: Key, modifiers: Modifiers| pass(app, vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
        let plain = Modifiers::NONE;
        #[track_caller]
        fn rect(app: &App, id: Id) -> Rect { app.ctx.read_response(id).map(|resp| resp.rect).unwrap_or_else(|| panic!("{id:?} is not shown")) }
        // A place on the line, at this moment
        let on = |app: &App, moment: f64| { let (r, long) = (rect(app, Id::new("edit line")), app.desk.as_ref().unwrap().now.long()); pos2(r.left() + 10.0 + (moment / long) as f32 * (r.width() - 20.0), r.bottom() - 30.0) };
        let parts = |app: &App| self::parts(app.desk.as_ref().unwrap());
        let told = |app: &App, what: &str| app.desk.as_ref().unwrap().told.iter().filter(|line| line["do"] == what).count();
        let open = |app: &mut App| {
            app.open_clip("C:\\a.mp4");
            wait(app, 8);
            key(app, Key::E, plain);
            assert_eq!((app.top(), told(app, "look")), (Some(Layer::Editor), 1));
            app.editor_news(&json!({"say": "clip", "file": "C:\\a.mp4", "wide": 1280, "high": 720, "fps": 60, "seconds": 10.0, "voices": ["Microphone", "Game"]}));
            app.editor_news(&json!({"say": "small", "file": "C:\\a.mp4", "i": 1, "of": 10, "wide": 2, "high": 1, "dots": "AAD//wD/AP8="}));
            wait(app, 12)
        };

        app.load_clips();
        check::settle(&mut app);
        open(&mut app);
        assert!(told(&app, "plan") == 1 && told(&app, "view") >= 1 && !app.edited());
        app.desk.as_mut().unwrap().seen = true;
        key(&mut app, Key::S, Modifiers::COMMAND);
        assert!(app.top() == Some(Layer::Editor), "without a change there is nothing to save");

        // Cutting
        let at = on(&app, 4.0);
        click(&mut app, at);
        assert!((app.desk.as_ref().unwrap().time - 4.0).abs() < 0.05 && matches!(app.desk.as_ref().unwrap().pick, Pick::Piece(_)), "a click picks the piece and shows this moment");
        key(&mut app, Key::S, plain);
        assert_eq!(app.desk.as_ref().unwrap().now.pieces.len(), 2);
        let (from, to) = (on(&app, 10.0), on(&app, 8.0));
        drag(&mut app, from - vec2(3.0, 0.0), to - vec2(3.0, 0.0));
        let end = parts(&app)[1].2;
        assert!((end - 8.0).abs() < 0.05, "the end was dragged: {end}");
        let (from, to) = (on(&app, 0.0), on(&app, 1.0));
        drag(&mut app, from + vec2(3.0, 0.0), to + vec2(3.0, 0.0));
        let start = parts(&app)[0].1;
        assert!((start - 1.0).abs() < 0.05 && (parts(&app)[1].2 - end).abs() < 0.01, "then the start: {start}");
        let steps = app.desk.as_ref().unwrap().past.len();
        assert_eq!(steps, 3, "each of it is one step");
        // The second one in front of the first
        let (from, to) = (on(&app, 5.0), on(&app, 0.5));
        drag(&mut app, from, to);
        assert!(parts(&app)[0].2 == end && parts(&app)[1].1 == start, "{:?}", parts(&app));
        key(&mut app, Key::Z, Modifiers::COMMAND);
        assert!(parts(&app)[0].1 == start && app.desk.as_ref().unwrap().future.len() == 1);
        key(&mut app, Key::Y, Modifiers::COMMAND);
        key(&mut app, Key::Z, Modifiers::COMMAND);
        let at = on(&app, 1.0);
        click(&mut app, at);
        key(&mut app, Key::Delete, plain);
        assert_eq!(parts(&app).len(), 1);
        key(&mut app, Key::Delete, plain);
        assert_eq!(parts(&app).len(), 1, "one always stays");

        // Playing, and news that came too late
        key(&mut app, Key::Space, plain);
        assert!(app.desk.as_ref().unwrap().plays);
        let wish = app.desk.as_ref().unwrap().wish;
        app.editor_news(&json!({"say": "now", "time": 2.0, "play": true, "wish": wish - 1}));
        assert!(app.desk.as_ref().unwrap().heard.0 < 1.9);
        app.editor_news(&json!({"say": "now", "time": 2.0, "play": true, "wish": wish}));
        assert!((app.desk.as_ref().unwrap().heard.0 - 2.0).abs() < 1e-9);
        key(&mut app, Key::Space, plain);
        assert!(!app.desk.as_ref().unwrap().plays);

        // Volume: a slider for every sound that is there
        assert!(app.ctx.read_response(Id::new(("edit volume", 1usize))).is_none() && app.ctx.read_response(Id::new(("edit volume", 3usize))).is_none());
        let r = rect(&app, Id::new(("edit volume", 2usize)));
        click(&mut app, r.left_center() + vec2(1.0, 0.0));
        let loud = app.desk.as_ref().unwrap().now.pieces[0].loud;
        assert!(loud[2] == 0.0 && loud[0] == 1.0, "only the microphone: {loud:?}");

        // A text
        let r = rect(&app, Id::new(("edit button", 1usize)));
        click(&mut app, r.center());
        pass(&mut app, vec![egui::Event::Text("My text s".into())]);
        let line = app.desk.as_ref().unwrap().now.lines[0].clone();
        assert!(line.text == "My text s" && app.desk.as_ref().unwrap().now.pieces.len() == 1, "it is typed in right away, and keys do nothing else: {}", line.text);
        wait(&mut app, 20);
        let video = rect(&app, Id::new("edited video"));
        let middle = video.min + vec2(line.at[0], line.at[1]) * video.size();
        drag(&mut app, middle, middle - vec2(100.0, 150.0));
        let moved = app.desk.as_ref().unwrap().now.lines[0].at;
        assert!((moved[0] - (line.at[0] - 100.0 / video.width())).abs() < 0.01 && (moved[1] - (line.at[1] - 150.0 / video.height())).abs() < 0.01, "{moved:?}");
        key(&mut app, Key::Delete, plain);
        assert!(app.desk.as_ref().unwrap().now.lines.is_empty());

        // The part that is seen
        app.desk.as_mut().unwrap().reshape(2);
        wait(&mut app, 20);
        let video = rect(&app, Id::new("edited video"));
        drag(&mut app, video.center(), video.center() + vec2(40.0, 0.0));
        let at = app.desk.as_ref().unwrap().now.pieces[0].at;
        assert!(at[0] < 0.48 && at[0] > 0.3 && at[1] == 0.5, "{at:?}");
        let before = parts(&app);
        click(&mut app, video.center());
        assert!(app.desk.as_ref().unwrap().plays, "a click plays");
        assert_eq!(parts(&app), before);

        // Joining
        app.desk.as_mut().unwrap().add("C:\\b.mp4");
        app.editor_news(&json!({"say": "bad", "file": "C:\\b.mp4", "text": "x"}));
        assert!(app.desk.as_ref().unwrap().adding.is_empty() && app.top() == Some(Layer::Editor), "one that can't be read changes nothing");
        app.desk.as_mut().unwrap().add("C:\\b.mp4");
        app.editor_news(&json!({"say": "clip", "file": "C:\\b.mp4", "wide": 720, "high": 1280, "fps": 30, "seconds": 4.0, "voices": ["Sound"]}));
        wait(&mut app, 20);
        assert_eq!(app.desk.as_ref().unwrap().now.pieces.len(), 2);

        // Closing asks. It broke: everything stays and is told again.
        key(&mut app, Key::Escape, plain);
        assert!(app.desk.as_ref().unwrap().pick == Pick::None && app.top() == Some(Layer::Editor));
        key(&mut app, Key::Escape, plain);
        assert_eq!(app.top(), Some(Layer::Popup), "unsaved changes are not thrown away without a question");
        key(&mut app, Key::Escape, plain);
        wait(&mut app, 10);
        assert!(app.top() == Some(Layer::Editor) && app.edited());
        assert!(app.editor_holds() && app.top() == Some(Layer::Popup), "the same when the app closes");
        key(&mut app, Key::Escape, plain);
        wait(&mut app, 10);
        app.desk.as_mut().unwrap().told.clear();
        app.editor_news(&json!({"say": "gone"}));
        wait(&mut app, 2);
        assert!(app.top() == Some(Layer::Editor) && app.edited() && told(&app, "look") == 2 && told(&app, "plan") == 1 && told(&app, "view") == 1);

        // Saving
        let make = |app: &App| app.desk.as_ref().unwrap().told.iter().filter(|line| line["do"] == "make").map(|line| line["instead"] == true).collect::<Vec<_>>();
        key(&mut app, Key::S, Modifiers::COMMAND);
        assert!(app.top() == Some(Layer::Popup) && make(&app).is_empty(), "it asks first");
        key(&mut app, Key::Enter, plain);
        wait(&mut app, 10);
        assert!(make(&app) == [true] && app.desk.as_ref().unwrap().making.is_some());
        let before = parts(&app);
        for press in [Key::S, Key::Delete, Key::Escape] { key(&mut app, press, plain) }
        assert!(parts(&app) == before && app.top() == Some(Layer::Editor), "nothing changes while it is saved");
        app.editor_news(&json!({"say": "making", "share": 0.5}));
        assert_eq!(app.desk.as_ref().unwrap().making, Some(0.5));
        app.editor_news(&json!({"say": "failed", "text": "x"}));
        assert!(app.top() == Some(Layer::Editor) && app.edited() && app.desk.as_ref().unwrap().making.is_none(), "when it did not work everything is still there");
        key(&mut app, Key::S, Modifiers::COMMAND);
        wait(&mut app, 10);
        app.close_dialog();
        app.make_edit(false);
        assert_eq!(make(&app), [true, false]);
        wait(&mut app, 10);
        app.editor_news(&json!({"say": "kept", "file": "C:\\a (2).mp4", "instead": false, "asked": false}));
        wait(&mut app, 12);
        assert!(app.top() == Some(Layer::Player) && app.desk.is_none() && app.clips.open == "C:\\a (2).mp4", "the new one is shown");

        // Something very short can be pulled at too.
        open(&mut app);
        app.desk.as_mut().unwrap().sources.get_mut("C:\\a.mp4").unwrap().seconds = 0.06;
        app.desk.as_mut().unwrap().now.pieces[0].until = 0.06;
        app.desk.as_mut().unwrap().write();
        wait(&mut app, 4);
        for (edge, by) in [(0.0, 3.0), (0.06, -3.0)] { for far in [200.0, -200.0] { let from = on(&app, edge) + vec2(by, 0.0); drag(&mut app, from, from + vec2(far, 0.0)) } }
        let lines = rect(&app, Id::new("edit line"));
        for y in (0..lines.height() as i32).step_by(8) { for x in [12.0, lines.width() - 12.0] { let from = lines.left_top() + vec2(x, y as f32); drag(&mut app, from, from + vec2(if x > 20.0 { -150.0 } else { 150.0 }, 0.0)) } }
        assert!(app.desk.as_ref().is_some_and(|desk| desk.now.pieces[0].from >= 0.0 && desk.now.pieces[0].until > desk.now.pieces[0].from));

        // What ends the editor has to wait, and so does closing while the video is only just on its way.
        let before = app.toasts.len();
        assert!(app.editor_busy() && app.toasts.len() == before + 1);
        let (_to, drawn) = std::sync::mpsc::channel();
        (app.desk.as_mut().unwrap().drawn, app.desk.as_mut().unwrap().making) = (Some(drawn), Some(0.0));
        app.leave_app();
        assert!(!app.exiting);
        (app.desk.as_mut().unwrap().drawn, app.desk.as_mut().unwrap().making) = (None, None);
        app.desk.as_mut().unwrap().over = true;
        app.leave_editor("C:\\a.mp4");
        wait(&mut app, 12);

        // Without a change it just closes.
        open(&mut app);
        key(&mut app, Key::Escape, plain);
        wait(&mut app, 12);
        assert!(app.top() == Some(Layer::Player) && app.desk.is_none() && app.clips.open == "C:\\a.mp4");
        // A clip that can't be read
        app.open_editor();
        app.editor_news(&json!({"say": "bad", "file": "C:\\a.mp4", "text": "x"}));
        wait(&mut app, 12);
        assert!(app.top() == Some(Layer::Player) && app.desk.is_none());
    }
}
