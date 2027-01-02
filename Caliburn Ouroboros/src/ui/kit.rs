//! Controls: buttons, switches, sliders, text boxes, tabs. Each one draws itself, moves, and has its sound.
use super::{motion, paint::*, sound};
use egui::{Align2, Color32, CursorIcon, Id, Key, Painter, Pos2, Rect, Response, Sense, Ui, Vec2, pos2, vec2};
use std::cell::Cell;

pub const NONE: Color32 = Color32::TRANSPARENT;

pub fn at(x: f32, y: f32, w: f32, h: f32) -> Rect { Rect::from_min_size(pos2(x, y), vec2(w, h)) }

thread_local! {
    static UNDER: Cell<(Option<Id>, Option<Id>)> = const { Cell::new((None, None)) };
    static KEYS: Cell<bool> = const { Cell::new(false) };
    static FOCUS: Cell<Option<Id>> = const { Cell::new(None) };
    /// The text box that is typed in: in this picture and in the last one
    static TYPING: Cell<(Option<Id>, Option<Id>)> = const { Cell::new((None, None)) };
}

/// At the start of every picture.
pub fn begin(ctx: &egui::Context) {
    let (moved, clicked, key) = ctx.input(|i| (i.pointer.is_moving(), i.pointer.any_pressed(), i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, key: Key::Tab | Key::ArrowDown | Key::ArrowUp, .. }))));
    if clicked { KEYS.set(false) } else if key { KEYS.set(true) }
    // A control that came under the mouse plays its sound, but not when the list moved under a mouse that rests.
    let (before, now) = UNDER.get();
    if now != before && now.is_some() && moved { sound::play("hover", 1.0) }
    UNDER.set((now, None));
    TYPING.set((None, TYPING.get().0));
}
/// The text box that was typed in a moment ago. Escape takes the focus away before anyone else sees the key.
pub fn typing() -> Option<Id> { TYPING.get().1 }
/// Draws something partly see-through.
pub fn faded<R>(ui: &mut Ui, alpha: f32, draw: impl FnOnce(&mut Ui) -> R) -> R {
    let before = ui.opacity();
    ui.set_opacity(before * alpha.clamp(0.0, 1.0));
    let out = draw(ui);
    ui.set_opacity(before);
    out
}
/// A layer above the rest that fills a given place.
pub fn layer(id: Id, order: egui::Order, r: Rect) -> egui::Area { egui::Area::new(id).order(order).fixed_pos(r.min).constrain(false).fade_in(false).default_size(r.size()) }
/// Remembers what the mouse is on, for the hover sound.
fn under(r: &Response) { if r.hovered() { UNDER.set((UNDER.get().0, Some(r.id))) } }
pub fn hot(r: &Response) { under(r) }

/// Shows where the keyboard is.
fn ring(p: &Painter, resp: &Response, r: Rect, radius: f32) { if resp.has_focus() && KEYS.get() { border(p, r, radius, 2.0, pal().rose) } }

/// How big something is while the mouse is on it or presses it.
pub fn press_scale(resp: &Response, hover: f32, press: f32) -> f32 {
    let target = if resp.is_pointer_button_down_on() { press } else if resp.hovered() { hover } else { 1.0 };
    motion::spring(resp.id.with("scale"), target)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Plain, Pink, White, Danger, Quiet }

/// A button with text.
#[derive(Clone)]
pub struct Btn { text: String, icon: &'static str, kind: Kind, size: f32, pad: f32, off: bool, busy: bool, left: bool, radius: f32, tip: String, mark: f32, quiet: bool }
impl Btn {
    pub fn new(text: impl Into<String>, icon: &'static str) -> Btn { Btn { text: text.into(), icon, kind: Kind::Plain, size: 14.0, pad: 14.0, off: false, busy: false, left: false, radius: 11.0, tip: String::new(), mark: 18.0, quiet: false } }
    pub fn pink(self) -> Btn { Btn { kind: Kind::Pink, ..self } }
    pub fn white(self) -> Btn { Btn { kind: Kind::White, ..self } }
    pub fn danger(self) -> Btn { Btn { kind: Kind::Danger, ..self } }
    /// Only text and icon, without a box.
    pub fn bare(self) -> Btn { Btn { kind: Kind::Quiet, ..self } }
    pub fn small(self) -> Btn { Btn { size: 13.0, pad: 10.0, radius: 9.0, mark: 15.0, ..self } }
    pub fn size(self, size: f32) -> Btn { Btn { size, ..self } }
    pub fn pad(self, pad: f32) -> Btn { Btn { pad, ..self } }
    pub fn off(self, off: bool) -> Btn { Btn { off, ..self } }
    pub fn busy(self, busy: bool) -> Btn { Btn { busy, ..self } }
    pub fn left(self) -> Btn { Btn { left: true, ..self } }
    pub fn tip(self, tip: impl Into<String>) -> Btn { Btn { tip: tip.into(), ..self } }
    /// Its click plays another sound.
    pub fn mute(self) -> Btn { Btn { quiet: true, ..self } }
    fn font(&self) -> egui::FontId { outfit(self.size, if matches!(self.kind, Kind::Pink | Kind::White) { 735 } else { 620 }) }
    pub fn width(&self, ui: &Ui) -> f32 {
        let text = if self.text.is_empty() { 0.0 } else { width(ui.painter(), &self.text, self.font()) };
        let icon = if self.icon.is_empty() { 0.0 } else { self.mark + if text > 0.0 { 7.0 } else { 0.0 } };
        (text + icon + self.pad * 2.0).ceil()
    }
    pub fn show(&self, ui: &mut Ui, r: Rect, id: Id) -> bool {
        let usable = !self.off && !self.busy;
        let mut resp = ui.interact(r, id, if usable { Sense::click() } else { Sense::hover() });
        if usable { under(&resp); resp = resp.on_hover_cursor(CursorIcon::PointingHand) }
        let clicked = usable && resp.clicked();
        let c = pal();
        // Two filled buttons next to each other would look the same.
        let kind = if c.plain && self.kind == Kind::White { Kind::Plain } else { self.kind };
        let pink = matches!(kind, Kind::Pink | Kind::White);
        if clicked {
            if !self.quiet { sound::play("press", if self.kind == Kind::Pink { 1.06 } else { 1.0 }) }
            if pink { motion::start(id.with("shine")) }
        }
        let was = motion::on(id.with("was"), usable && resp.hovered());
        if pink && resp.hovered() && was == 0.0 && usable { motion::start(id.with("glide")) }
        let scale = if usable { press_scale(&resp, 1.035, 0.93) } else { 1.0 };
        let turn = motion::spring(id.with("turn"), if usable && resp.hovered() { -7.0 } else { 0.0 });
        moved(ui, r.center(), scale, Vec2::ZERO, |ui| {
            let mut p = ui.painter().clone();
            if self.off { p.multiply_opacity(0.43) }
            let color = match kind {
                Kind::Pink | Kind::White => {
                    let lift = |x: Color32| mix(x, Color32::WHITE, 0.22 * was);
                    if self.kind == Kind::Pink { gradient(&p, r, self.radius, 108.0, &[(0.0, lift(c.pink_a)), (0.56, lift(c.pink_b)), (1.0, lift(c.pink_c))]) } else { p.rect_filled(r, self.radius, rgb(0xfff6f9)); }
                    let dot = if self.kind == Kind::Pink { rgba(0xffffff99) } else { rgba(0xff75a57a) };
                    dots(&p, r, self.radius, 5.0, 115.0, &[(0.62, NONE), (1.0, dot)]);
                    p.hline(r.left() + self.radius * 0.6..=r.right() - self.radius * 0.6, r.top() + 0.5, (1.0, rgba(0xffffff77)));
                    if self.kind == Kind::Pink { c.over } else { rgb(0x1e111b) }
                }
                Kind::Quiet => { if was > 0.0 { p.rect_filled(r, 9.0, fade(rgba(0xffbad011), was)); } mix(c.dim, c.rose, was) }
                _ => {
                    let radius = if c.square { 4.0 } else { self.radius };
                    if c.raised == 2 || c.raised == 1 && was > 0.0 { p.rect_filled(r.translate(vec2(0.0, 3.0)), radius, rgba(0x00000088)); }
                    blend(&p, r, radius, 112.0, c.btn_a, c.btn_b);
                    border(&p, r, radius, 1.0, mix(c.edge, rgba(0xff9dc290), was));
                    if self.kind == Kind::Danger { sign(0xff91ad) } else { mix(c.btn_text, c.rose, was) }
                }
            };
            for (name, time) in [("shine", 0.62), ("glide", 0.9)] { let t = motion::part(id.with(name), time); if t < 1.0 { shine(&p, r, self.radius, t) } }
            if self.busy { busy(&p, r.center(), 20.0, color) } else {
                let text = if self.text.is_empty() { None } else { Some(line(&p, &self.text, self.font(), color, r.width() - self.pad.min(4.0) * 2.0 - if self.icon.is_empty() { 0.0 } else { self.mark + 7.0 } + 1.0)) };
                let gap = if text.is_some() { 7.0 } else { 0.0 };
                let all = text.as_ref().map_or(0.0, |g| g.size().x) + if self.icon.is_empty() { 0.0 } else { self.mark + gap };
                let mut x = if self.left { r.left() + self.pad } else { r.center().x - all / 2.0 };
                if !self.icon.is_empty() {
                    let tone = match kind { Kind::Plain => c.btn_icon, Kind::Quiet => mix(c.pink, c.rose, was), _ => color };
                    Mark::new(self.icon, self.mark, tone).fill(matches!(self.icon, "play" | "stop")).thick(if pink { 2.35 } else { 1.9 }).turn(turn).draw(&p, pos2(x + self.mark / 2.0, r.center().y));
                    x += self.mark + gap;
                }
                if let Some(g) = text { let y = r.center().y - g.size().y / 2.0; p.galley(pos2(x, y), g, color) }
            }
            ring(&p, &resp, r, self.radius);
        });
        if !self.tip.is_empty() { resp.on_hover_text(tr(&self.tip)); }
        clicked
    }
}
/// Light that runs over a button.
pub fn shine(p: &Painter, r: Rect, radius: f32, t: f32) {
    let at = motion::between(-0.4, 1.4, motion::out(t));
    let strong = (t / 0.15).min(1.0) * (1.0 - t).powf(0.7);
    gradient(p, r, radius, 100.0, &[(at - 0.2, NONE), (at, fade(rawa(0xffffffa8), strong)), (at + 0.2, NONE)]);
}
/// The star that turns while something works.
pub fn busy(p: &Painter, center: Pos2, size: f32, color: Color32) {
    let t = motion::cycle(0.9);
    Mark::new("busy", size, color).fill(true).thick(0.1).turn(360.0 * t).grow(1.0 + 0.25 * (1.0 - (2.0 * t - 1.0).abs())).draw(p, center);
}

/// A small button with only an icon.
pub struct Ic { icon: &'static str, tip: String, on: bool, fill: bool, size: f32, boxed: u8, color: Option<Color32>, quiet: bool, turn: f32 }
impl Ic {
    pub fn new(icon: &'static str, tip: impl Into<String>) -> Ic { Ic { icon, tip: tip.into(), on: false, fill: false, size: 16.0, boxed: 0, color: None, quiet: false, turn: 0.0 } }
    pub fn on(self, on: bool) -> Ic { Ic { on, ..self } }
    pub fn fill(self, fill: bool) -> Ic { Ic { fill, ..self } }
    pub fn size(self, size: f32) -> Ic { Ic { size, ..self } }
    pub fn color(self, color: Color32) -> Ic { Ic { color: Some(color), ..self } }
    /// With a border, next to a text box.
    pub fn boxed(self) -> Ic { Ic { boxed: 1, ..self } }
    /// On the header picture.
    pub fn dark(self) -> Ic { Ic { boxed: 2, ..self } }
    /// Round, on the header of a popup.
    pub fn round(self) -> Ic { Ic { boxed: 3, ..self } }
    pub fn mute(self) -> Ic { Ic { quiet: true, ..self } }
    pub fn show(self, ui: &mut Ui, r: Rect, id: Id) -> bool {
        let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        under(&resp);
        let clicked = resp.clicked();
        if clicked && !self.quiet { sound::play("press", 1.0) }
        let c = pal();
        let was = motion::on(id.with("was"), resp.hovered());
        let scale = press_scale(&resp, 1.035, 0.88);
        let turn = motion::spring(id.with("turn"), if resp.hovered() { -8.0 } else { 0.0 });
        moved(ui, r.center(), scale, Vec2::ZERO, |ui| {
            let p = ui.painter();
            let mut color = self.color.unwrap_or(c.dim);
            match self.boxed {
                0 | 1 => {
                    if self.boxed == 1 { p.rect_filled(r, 9.0, if self.on { c.wash } else { rgb(0x1a121c) }); border(p, r, 9.0, 1.0, c.edge) } else if self.on { p.rect_filled(r, 9.0, c.wash); }
                    if was > 0.0 { p.rect_filled(r, 9.0, fade(rgba(0xffbad011), was)); }
                    color = if self.on { c.pink } else { mix(color, c.rose, was) }
                }
                _ => {
                    let radius = if self.boxed == 3 { 17.0 } else { 10.0 };
                    p.rect_filled(r, radius, mix(if self.boxed == 3 { rgba(0x180f1bd9) } else { rgba(0x1c101de6) }, rgb(0x572c42), was));
                    border(p, r, radius, 1.0, rgba(0xffcadd5c));
                    color = mix(rgb(0xfff5f9), c.rose, was)
                }
            }
            Mark::new(self.icon, self.size, color).fill(self.fill).turn(turn + self.turn).draw(p, r.center());
            ring(p, &resp, r, 9.0);
        });
        if !self.tip.is_empty() { resp.on_hover_text(tr(&self.tip)); }
        clicked
    }
}

/// The star of a favorite. It pops when it was just set.
pub fn star(ui: &mut Ui, r: Rect, id: Id, on: bool) -> bool {
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    under(&resp);
    let c = pal();
    let hover = resp.hovered();
    let scale = press_scale(&resp, 1.25, 0.7);
    let turn = motion::spring(id.with("turn"), if hover { -12.0 } else { 0.0 });
    let t = motion::bounce(motion::part(id.with("just"), 0.6));
    if resp.clicked() && !on { motion::start(id.with("just")) }
    Mark::new("star", 15.0, if on { c.pink } else { mix(rgb(0x8c758b), c.rose, motion::on(id.with("was"), hover)) }).fill(on).turn(turn - 144.0 * (1.0 - t)).grow(scale * (0.2 + 0.8 * t)).draw(ui.painter(), r.center());
    ring(ui.painter(), &resp, r, 8.0);
    resp.on_hover_text(tr(if on { "Remove favorite" } else { "Add to favorites" })).clicked()
}

/// The box of a row that can be picked. `r` is the box itself, the mouse has some more room.
pub fn check(ui: &mut Ui, r: Rect, id: Id, on: bool) -> Response {
    let resp = ui.interact(r.expand(5.0), id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    under(&resp);
    let scale = press_scale(&resp, 1.0, 0.7);
    moved(ui, r.center(), scale, Vec2::ZERO, |ui| { check_mark(ui.painter(), r, id, on); ring(ui.painter(), &resp, r.expand(3.0), 6.0) });
    resp
}
pub fn check_mark(p: &Painter, r: Rect, id: Id, on: bool) {
    let c = pal();
    let t = motion::on(id.with("on"), on);
    p.rect_filled(r, 5.0, fade(c.pink, t));
    border(p, r, 5.0, 1.4, mix(rgb(0x887486), c.pink, t));
    if on { let s = motion::spring_from(id.with("tick"), 0.2, 1.0); Mark::new("check", r.width() * 0.8, rgb(0x240f1d)).thick(3.0).turn(-40.0 * (1.0 - s)).grow(s.max(0.0)).draw(p, r.center()) } else { motion::put(id.with("tick"), 0.2) }
}
/// A box with text next to it.
pub fn scope(ui: &mut Ui, at: Pos2, height: f32, id: Id, on: &mut bool, text: &str, size: f32) -> (bool, f32) {
    let w = width(ui.painter(), text, outfit(size, 540)) + 17.0 + 7.0 + 6.0;
    let r = Rect::from_min_size(at, vec2(w, height));
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    under(&resp);
    if resp.clicked() { *on = !*on; sound::play("switch", if *on { 1.12 } else { 0.88 }) }
    let c = pal();
    let b = Rect::from_center_size(pos2(r.left() + 3.0 + 8.5, r.center().y), Vec2::splat(17.0));
    let scale = press_scale(&resp, 1.0, 0.7);
    moved(ui, b.center(), scale, Vec2::ZERO, |ui| { if !*on { ui.painter().rect_filled(b, 5.0, rgb(0x160d18)); } check_mark(ui.painter(), b, id, *on) });
    let color = mix(c.dim, c.rose, motion::on(id.with("was"), *on || resp.hovered()));
    text_in(ui.painter(), Rect::from_min_max(pos2(b.right() + 7.0, r.top()), r.max + vec2(4.0, 0.0)), text, outfit(size, 540), color);
    ring(ui.painter(), &resp, r, 7.0);
    (resp.clicked(), w)
}

pub fn scope_width(ui: &Ui, text: &str, size: f32) -> f32 { width(ui.painter(), text, outfit(size, 540)) + 30.0 }
/// A tool with its icon and name in a box.
pub fn tile(ui: &mut Ui, r: Rect, id: Id, icon: &'static str, text: &str) -> bool {
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    under(&resp);
    if resp.clicked() { sound::play("press", 1.0) }
    let c = pal();
    let was = motion::on(id.with("was"), resp.hovered());
    let scale = press_scale(&resp, 1.02, 0.95);
    let turn = motion::spring(id.with("turn"), if resp.hovered() { -10.0 } else { 0.0 });
    let grow = motion::spring(id.with("grow"), if resp.hovered() { 1.15 } else { 1.0 });
    moved(ui, r.center(), scale, Vec2::ZERO, |ui| {
        let p = ui.painter();
        blend(p, r, 12.0, 112.0, c.btn_a, c.btn_b);
        border(p, r, 12.0, 1.0, mix(c.edge, rgba(0xff9dc290), was));
        Mark::new(icon, 18.0, c.btn_icon).turn(turn).grow(grow).draw(p, pos2(r.left() + 22.0, r.center().y));
        text_in(p, Rect::from_min_max(pos2(r.left() + 40.0, r.top()), pos2(r.right() - 8.0, r.bottom())), text, outfit(13.5, 590), mix(c.btn_text, c.rose, was));
        ring(p, &resp, r, 12.0);
    });
    resp.clicked()
}

/// A switch, 34 by 19. Returns true when it was clicked.
pub fn toggle(ui: &mut Ui, center: Pos2, id: Id, on: bool) -> bool {
    let r = Rect::from_center_size(center, vec2(34.0, 19.0));
    let resp = ui.interact(r.expand2(vec2(4.0, 6.0)), id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    under(&resp);
    if resp.clicked() { sound::play("switch", if on { 0.88 } else { 1.12 }) }
    let c = pal();
    let t = motion::on(id.with("on"), on);
    let down = resp.is_pointer_button_down_on();
    let x = motion::spring(id.with("x"), if on { if down { 11.0 } else { 15.0 } } else { 0.0 });
    let w = motion::soft(id.with("w"), if down { 17.0 } else { 13.0 });
    let scale = press_scale(&resp, 1.0, 0.9);
    moved(ui, center, scale, Vec2::ZERO, |ui| {
        let p = ui.painter();
        p.rect_filled(r, 9.5, mix(rgb(0x594654), c.pink, t));
        if t > 0.0 { Mark::new("spark", 12.0, fade(rgb(0x492035), t)).draw(p, pos2(r.left() + 9.0, center.y)) }
        p.rect_filled(at(r.left() + 3.0 + x, r.top() + 3.0, w, 13.0), 6.5, mix(Color32::WHITE, rgb(0x291323), t));
        ring(p, &resp, r.expand(2.0), 11.0);
    });
    resp.clicked()
}

/// A slider. Returns true while it moves, and `done` when it was let go.
pub fn slider(ui: &mut Ui, r: Rect, id: Id, value: &mut f32, min: f32, max: f32, step: f32) -> (bool, bool) {
    let resp = ui.interact(r, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
    under(&resp);
    let before = *value;
    let (left, wide) = (r.left() + 9.0, r.width() - 18.0);
    if let Some(q) = resp.interact_pointer_pos().filter(|_| resp.is_pointer_button_down_on() || resp.clicked()) { *value = ((min + (q.x - left) / wide * (max - min)) / step).round() * step }
    if resp.has_focus() { ui.input(|i| { if i.key_pressed(Key::ArrowRight) { *value += step } if i.key_pressed(Key::ArrowLeft) { *value -= step } }) }
    *value = value.clamp(min, max);
    let share = (*value - min) / (max - min);
    let changed = (*value - before).abs() > step * 0.01;
    if changed { sound::play("tick", 0.8 + 0.5 * share) }
    let done = resp.drag_stopped() || resp.clicked() || resp.has_focus() && changed;
    if done { sound::play("press", 1.1) }
    let c = pal();
    let p = ui.painter();
    let line = Rect::from_center_size(r.center(), vec2(r.width(), 7.0));
    let x = left + wide * share;
    p.rect_filled(line, 3.5, rgb(0x463544));
    gradient(p, Rect::from_min_max(line.min, pos2(x + 2.0, line.bottom())), 3.5, 90.0, &[(0.0, rgb(0xec4e8d)), (1.0, rgb(0xffb0cb))]);
    let down = resp.is_pointer_button_down_on();
    let sx = motion::spring(id.with("sx"), if down { 1.3 } else if resp.hovered() { 1.15 } else { 1.0 });
    let sy = motion::spring(id.with("sy"), if down { 0.85 } else if resp.hovered() { 1.15 } else { 1.0 });
    let knob = Rect::from_center_size(pos2(x, r.center().y), vec2(18.0 * sx, 18.0 * sy));
    shadow(p, knob, 9.0, 2.0, 8.0, rgba(0x00000077));
    let round = knob.width().min(knob.height()) / 2.0;
    p.rect_filled(knob, round, c.pink);
    p.rect_filled(knob.shrink(3.0), round - 3.0, rgb(0xfff7fb));
    ring(p, &resp, knob.expand(2.0), round + 2.0);
    (changed, done)
}

// Text boxes

pub struct Text<'a> { hint: &'a str, password: bool, font: egui::FontId, radius: f32, icon: &'static str, bare: bool, area: bool, center: bool, max: usize, key: &'a str, sound: bool }
pub struct Typed { pub changed: bool, pub enter: bool, pub left: bool, pub resp: Response }
impl<'a> Text<'a> {
    pub fn new(hint: &'a str) -> Text<'a> { Text { hint, password: false, font: outfit(14.0, 430), radius: 9.0, icon: "", bare: false, area: false, center: false, max: 0, key: "", sound: true } }
    pub fn password(self, password: bool) -> Self { Text { password, ..self } }
    pub fn font(self, font: egui::FontId) -> Self { Text { font, ..self } }
    pub fn radius(self, radius: f32) -> Self { Text { radius, ..self } }
    pub fn icon(self, icon: &'static str) -> Self { Text { icon, ..self } }
    /// Without its own box.
    pub fn bare(self) -> Self { Text { bare: true, ..self } }
    pub fn area(self) -> Self { Text { area: true, ..self } }
    pub fn center(self) -> Self { Text { center: true, ..self } }
    pub fn max(self, max: usize) -> Self { Text { max, ..self } }
    /// A key shown at the end while the box is empty.
    pub fn key(self, key: &'a str) -> Self { Text { key, ..self } }
    pub fn mute(self) -> Self { Text { sound: false, ..self } }
    pub fn show(self, ui: &mut Ui, r: Rect, id: Id, text: &mut String) -> Typed {
        let c = pal();
        let focus = ui.memory(|m| m.has_focus(id));
        let t = motion::on(id.with("focus"), focus);
        let p = ui.painter().clone();
        if !self.bare {
            if t > 0.0 { p.rect_filled(r.expand(3.0), self.radius + 3.0, fade(c.wash, t)); }
            p.rect_filled(r, self.radius, c.field);
            border(&p, r, self.radius, 1.0, mix(c.edge, c.pink, t));
        }
        let mut inner = if self.bare { r } else { r.shrink2(vec2(if self.icon.is_empty() { 11.0 } else { 13.0 }, if self.area { 8.0 } else { 0.0 })) };
        if !self.icon.is_empty() { mark(&p, pos2(inner.left() + 9.0, r.center().y), self.icon, 18.0, if self.key.is_empty() && id != Id::new("query") { c.pink } else { c.dim }); inner.min.x += 28.0 }
        if !self.key.is_empty() {
            let w = key_width(&p, self.key);
            if text.is_empty() { key_cap(&p, pos2(r.right() - 9.0 - w, r.center().y - 11.0), self.key); }
            inner.max.x -= w;
        }
        if !self.password { read_letters(text) }
        let mut edit = if self.area { egui::TextEdit::multiline(text) } else { egui::TextEdit::singleline(text) };
        edit = edit.id(id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).font(self.font.clone()).text_color(c.field_text).password(self.password).desired_width(inner.width());
        if self.max > 0 { edit = edit.char_limit(self.max) }
        if self.center { edit = edit.horizontal_align(egui::Align::Center) }
        if !self.area { edit = edit.vertical_align(egui::Align::Center).min_size(inner.size()).return_key(None) }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(id).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(ui.clip_rect().intersect(if self.bare { r.expand2(vec2(1.0, 0.0)) } else { r.shrink(1.0) }));
        let resp = if self.area {
            let shown = egui::ScrollArea::vertical().id_salt(id.with("scroll")).max_height(inner.height()).auto_shrink([false, false]).show(&mut child, |ui| ui.add(edit.desired_rows(((inner.height()) / (self.font.size * 1.3)) as usize)));
            super::layers::once(ui, shown.id);
            shown.inner
        } else { child.add_sized(inner.size(), edit) };
        super::layers::once(ui, id);
        if text.is_empty() && !self.hint.is_empty() {
            let color = rgb(0xaa98ae);
            if self.area { text_block(&p.with_clip_rect(inner.intersect(p.clip_rect())), inner.min, inner.width(), self.hint, self.font.clone(), color); }
            else if self.center { text_mid(&p, inner, self.hint, self.font.clone(), color) }
            else { text_in(&p, inner, self.hint, self.font.clone(), color); }
        }
        // The whole box can be clicked, not just the line of text.
        if !self.bare && ui.input(|i| i.pointer.primary_pressed()) && resp.hovered() | ui.rect_contains_pointer(r) && !focus && ui.ctx().layer_id_at(ui.input(|i| i.pointer.interact_pos()).unwrap_or_default()) == Some(ui.layer_id()) { ui.memory_mut(|m| m.request_focus(id)) }
        if resp.gained_focus() && self.sound && FOCUS.get() != Some(id) { sound::play("focus", 1.0) }
        FOCUS.set(ui.memory(|m| m.focused()));
        if ui.memory(|m| m.has_focus(id)) { TYPING.set((Some(id), TYPING.get().1)) }
        let enter = focus && !self.area && ui.input(|i| i.key_pressed(Key::Enter));
        if resp.secondary_clicked() { ui.ctx().data_mut(|d| { d.insert_temp(Id::new("text menu"), Some(id)); }) }
        Typed { changed: resp.changed(), enter, left: resp.lost_focus(), resp }
    }
}
pub fn select_all(ctx: &egui::Context, id: Id, len: usize) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(len))));
    egui::TextEdit::store_state(ctx, id, state);
}

/// Puts the cursor of a text box somewhere.
pub fn put_cursor(ctx: &egui::Context, id: Id, place: egui::text::CCursor) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(place)));
    egui::TextEdit::store_state(ctx, id, state);
}

/// Minus, a number, plus. Returns the new number.
#[allow(clippy::too_many_arguments)]
pub fn stepper(ui: &mut Ui, r: Rect, id: Id, text: &mut String, min: f64, max: f64, step: f64) -> Option<f64> {
    let c = pal();
    let focus = ui.memory(|m| m.has_focus(id));
    ui.painter().rect_filled(r, 10.0, c.field);
    border(ui.painter(), r, 10.0, 1.0, if focus { c.pink } else { c.edge });
    let now = text.trim().replace(',', ".").parse::<f64>();
    let mut out = None;
    for (icon, way, box_) in [("minus", -1.0, Rect::from_min_size(r.min, vec2(30.0, r.height()))), ("plus", 1.0, Rect::from_min_max(pos2(r.right() - 30.0, r.top()), r.max))] {
        let resp = ui.interact(box_, id.with(icon), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        under(&resp);
        // Holding the button goes on.
        let held = resp.is_pointer_button_down_on() && { let t = motion::now() - ui.input(|i| i.pointer.press_start_time()).unwrap_or(f64::MAX); if t > 0.4 { ui.ctx().request_repaint_after_secs(0.05) } t > 0.4 && ((t - ui.input(|i| i.stable_dt) as f64) / 0.06).floor() < (t / 0.06).floor() };
        if resp.is_pointer_button_down_on() { ui.ctx().request_repaint_after_secs(0.05) }
        if resp.clicked() || held {
            let next = (now.clone().unwrap_or(0.0) + way * step).clamp(min, max);
            sound::play("tick", (0.8 + 0.5 * (next - min) / (max - min)) as f32);
            out = Some(next)
        }
        let scale = press_scale(&resp, 1.12, 0.8);
        if resp.hovered() { ui.painter().rect_filled(box_.shrink(2.0), 8.0, rgba(0xffbad011)); }
        Mark::new(icon, 14.0, c.pink).grow(scale).draw(ui.painter(), box_.center());
    }
    let typed = Text::new("").bare().center().font(outfit(13.5, 430)).show(ui, r.shrink2(vec2(32.0, 0.0)), id, text);
    if (typed.left || typed.enter) && out.is_none() { out = Some(now.ok().filter(|x| x.is_finite()).map(|x| x.clamp(min, max)).unwrap_or(f64::NAN)) }
    if let Some(x) = out && x.is_finite() { *text = number(x) }
    out
}
/// A number without useless zeros.
pub fn number(x: f64) -> String { let s = format!("{x:.3}"); s.trim_end_matches('0').trim_end_matches('.').to_owned() }

// Tabs

#[derive(Clone, Copy, PartialEq)]
pub enum Tabs { /// As wide as the box, all the same
    Wide, /// As wide as their text
    Small, /// Below each other
    Side }
pub fn seg_width(ui: &Ui, items: &[(&str, &'static str)]) -> f32 { 6.0 + items.iter().map(|i| seg_item(ui, i)).sum::<f32>() + 3.0 * (items.len() as f32 - 1.0) }
fn seg_item(ui: &Ui, (text, icon): &(&str, &'static str)) -> f32 { 22.0 + if text.is_empty() { 0.0 } else { width(ui.painter(), text, outfit(13.0, 620)) } + if icon.is_empty() { 0.0 } else { 16.0 + if text.is_empty() { 0.0 } else { 7.0 } } }
/// Returns the tab that was clicked. The pink piece slides to it.
pub fn seg(ui: &mut Ui, r: Rect, id: Id, items: &[(&str, &'static str)], picked: usize, style: Tabs) -> Option<usize> {
    let c = pal();
    let (pad, gap) = match style { Tabs::Wide => (4.0, 4.0), Tabs::Small => (3.0, 3.0), Tabs::Side => (0.0, 3.0) };
    if style != Tabs::Side { let radius = if style == Tabs::Wide { 12.0 } else { 11.0 }; ui.painter().rect_filled(r, radius, rgb(0x0e0a11)); border(ui.painter(), r, radius, 1.0, c.edge) }
    let inner = r.shrink(pad);
    let side = ((inner.height() + gap) / items.len() as f32 - gap).min(38.0);
    // Wide ones share the row evenly. When a text needs more than its share, each gets what it needs and the rest is shared.
    let even = (inner.width() - gap * (items.len() as f32 - 1.0)) / items.len() as f32;
    let mut wide = vec![even; items.len()];
    if style == Tabs::Wide {
        let needs: Vec<f32> = items.iter().map(|(text, icon)| 16.0 + width(ui.painter(), text, outfit(14.0, 620)) + if icon.is_empty() { 0.0 } else { 23.0 }).collect();
        if needs.iter().any(|need| *need > even) { let spare = (even * items.len() as f32 - needs.iter().sum::<f32>()) / items.len() as f32; wide = needs.iter().map(|need| need + spare).collect() }
    }
    let mut boxes = Vec::with_capacity(items.len());
    let (mut x, mut y) = (inner.left(), inner.top());
    for (item, w) in items.iter().zip(wide) {
        boxes.push(match style {
            Tabs::Wide => { let b = at(x, inner.top(), w, inner.height()); x += w + gap; b }
            Tabs::Small => { let w = seg_item(ui, item); let b = at(x, inner.top(), w, inner.height()); x += w + gap; b }
            Tabs::Side => { let b = at(inner.left(), y, inner.width(), side); y += side + gap; b }
        })
    }
    let goal = boxes[picked.min(boxes.len() - 1)];
    // Its place is kept from the corner of the box, so it does not trail behind when the window changes.
    let pill = at(r.left() + motion::spring(id.with("x"), goal.left() - r.left()), r.top() + motion::spring(id.with("y"), goal.top() - r.top()), motion::spring(id.with("w"), goal.width()).max(8.0), goal.height());
    let t = motion::part(id.with("squish"), 0.5);
    let (sx, sy) = (motion::keys(&[(0.0, 1.0), (0.35, 1.12), (0.7, 0.96), (1.0, 1.0)], t), motion::keys(&[(0.0, 1.0), (0.35, 0.78), (0.7, 1.07), (1.0, 1.0)], t));
    let pill = Rect::from_center_size(pill.center(), vec2(pill.width() * if style == Tabs::Side { 1.0 } else { sx }, pill.height() * sy));
    let p = ui.painter().clone();
    let radius = if style == Tabs::Small { 8.0 } else { 9.0 };
    gradient(&p, pill, radius, 108.0, &[(0.0, c.pink_a), (0.56, c.pink_b), (1.0, c.pink_c)]);
    dots(&p, pill, radius, 5.0, 115.0, &[(0.62, NONE), (1.0, rgba(0xffffff99))]);
    p.hline(pill.left() + 6.0..=pill.right() - 6.0, pill.top() + 0.5, (1.0, rgba(0xffffff77)));
    let mut out = None;
    for (i, ((text, icon), b)) in items.iter().zip(&boxes).enumerate() {
        let resp = ui.interact(*b, id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        under(&resp);
        let on = motion::glide(id.with((i, "on")), (i == picked) as u8 as f32, 0.2);
        let color = mix(mix(c.dim, c.rose, motion::on(id.with((i, "was")), resp.hovered())), c.over, on);
        let scale = press_scale(&resp, 1.0, 0.93);
        moved(ui, b.center(), scale, Vec2::ZERO, |ui| {
            let font = outfit(if style == Tabs::Small { 13.0 } else { 14.0 }, 620);
            let fill = *icon == "play";
            if style == Tabs::Side {
                Mark::new(icon, 18.0, color).draw(ui.painter(), pos2(b.left() + 22.0, b.center().y));
                text_in(ui.painter(), Rect::from_min_max(pos2(b.left() + 38.0, b.top()), b.max), text, font, color);
            } else {
                let g = line(ui.painter(), text, font, color, b.width() - 14.0);
                let icon_width = if icon.is_empty() { 0.0 } else { 16.0 + if text.is_empty() { 0.0 } else { 7.0 } };
                let mut x = b.center().x - (g.size().x + icon_width) / 2.0;
                if !icon.is_empty() { Mark::new(icon, 16.0, color).fill(fill && false).draw(ui.painter(), pos2(x + 8.0, b.center().y)); x += icon_width }
                let y = b.center().y - g.size().y / 2.0;
                ui.painter().galley(pos2(x, y), g, color);
            }
            ring(ui.painter(), &resp, *b, radius);
        });
        if resp.clicked() && i != picked { motion::start(id.with("squish")); sound::play("slide", 0.9 + 0.2 * i as f32 / (items.len() as f32 - 1.0).max(1.0)); out = Some(i) }
    }
    out
}

// Small parts

pub fn badge(p: &Painter, at_: Pos2, text: &str, icon: &'static str, max: f32) -> Rect {
    let c = pal();
    let g = line(p, text, outfit(12.0, 670), c.rose, (max - 15.0 - if icon.is_empty() { 0.0 } else { 19.0 }).max(8.0));
    let extra = if icon.is_empty() { 0.0 } else { 19.0 };
    let r = Rect::from_min_size(at_, vec2(g.size().x + 16.0 + extra + if icon.is_empty() { 0.0 } else { 4.0 }, if icon.is_empty() { 20.0 } else { 24.0 }));
    p.rect_filled(r, 12.0, rgba(0xff85b021));
    let x = r.left() + 8.0 + if icon.is_empty() { 0.0 } else { mark(p, pos2(r.left() + 16.5, r.center().y), icon, 13.0, c.pink); 21.0 };
    p.galley(pos2(x, r.center().y - g.size().y / 2.0), g, c.rose);
    r
}
pub fn badge_width(p: &Painter, text: &str) -> f32 { width(p, text, outfit(12.0, 670)) + 16.0 }
/// A small coloured note, like Active or Invalid. Returns its width.
pub fn chip(ui: &Ui, at_: Pos2, text: &str, kind: &str, tip: &str) -> f32 {
    let c = pal();
    let (mut back, mut color) = match kind { "good" => (signa(0x8fe3b426), c.good), "warn" => (signa(0xffcf8726), c.warn), "bad" => (signa(0xff958f2b), c.bad), "twin" => (signa(0xcfa6ff26), sign(0xdcc0ff)), _ => (rgba(0xffffff14), c.dim) };
    if kind == "wait" { let t = 1.0 - 0.55 * motion::drift(ui.ctx(), 2.0, 0.0, 0.06); back = fade(back, t); color = fade(color, t) }
    let g = line(ui.painter(), text, outfit(11.0, 670), color, 200.0);
    let r = Rect::from_min_size(at_, vec2(g.size().x + 16.0, 19.0));
    ui.painter().rect_filled(r, 9.5, back);
    ui.painter().galley(pos2(r.left() + 8.0, r.center().y - g.size().y / 2.0), g, color);
    if ui.rect_contains_pointer(r) && !tip.is_empty() { tooltip(ui, r, tip) }
    r.width()
}
pub fn flag_width(ui: &Ui, text: &str) -> f32 { width(ui.painter(), text, outfit(11.0, 670)) + 16.0 }
/// Text that shows while the mouse rests on something that can't be clicked.
pub fn tooltip(ui: &Ui, r: Rect, text: &str) { ui.interact(r, Id::new(("tip", text, r.min.x as i32, r.min.y as i32)), Sense::hover()).on_hover_text(tr(text)); }

fn key_width(p: &Painter, text: &str) -> f32 { width(p, text, outfit(12.0, 540)) + 14.0 }
pub fn key_cap(p: &Painter, at_: Pos2, text: &str) -> f32 {
    let w = key_width(p, text);
    let r = Rect::from_min_size(at_, vec2(w, 22.0));
    p.rect_filled(r, 6.0, rgba(0xffffff08));
    border(p, r, 6.0, 1.0, rgba(0xffd8e62b));
    text_mid(p, r.expand2(vec2(4.0, 0.0)), text, outfit(12.0, 540), rgb(0xd8c9d5));
    w
}
pub fn meter(p: &Painter, r: Rect, share: f32) {
    p.rect_filled(r, r.height() / 2.0, rgb(0x463544));
    let w = r.width() * share.clamp(0.0, 1.0);
    if w > 0.5 { gradient(p, Rect::from_min_size(r.min, vec2(w.max(r.height()), r.height())), r.height() / 2.0, 90.0, &[(0.0, rgb(0xec4e8d)), (0.6, rgb(0xff8db7)), (1.0, rgb(0xffe1ee))]) }
}
/// The thin line behind a heading.
pub fn rule(p: &Painter, x: std::ops::RangeInclusive<f32>, y: f32, strong: bool) {
    let r = Rect::from_min_max(pos2(*x.start(), y - 0.5), pos2(*x.end(), y + 0.5));
    if r.width() > 0.0 { gradient(p, r, 0.0, 90.0, &[(0.0, if strong { rgba(0xff90b669) } else { rgba(0xff90b63d) }), (1.0, rgba(0xffd3e10d))]) }
}
/// The arrow at the end of a dropdown. `turn` 0 to 1 = open
pub fn chevron(p: &Painter, r: Rect, turn: f32, hover: f32, radius: f32, icon: f32) {
    let c = pal();
    if turn > 0.02 { let t = turn.min(1.0); blend(p, r, radius, 125.0, mix(rgba(0xff88b41c), rgb(0xffd1df), t), mix(rgba(0xff88b41c), c.pink, t)) } else { p.rect_filled(r, radius, mix(rgba(0xff88b41c), rgba(0xff88b433), hover)); }
    Mark::new("down", icon, mix(c.pink, rgb(0x27111c), turn.clamp(0.0, 1.0))).thick(2.5).turn(180.0 * turn).draw(p, r.center());
}
/// What is shown where a list is empty.
pub fn blank(ui: &Ui, r: Rect, icon: &'static str, text: &str) {
    let c = pal();
    mark(ui.painter(), r.center() - vec2(0.0, 16.0), icon, 18.0, c.pink);
    ui.painter().text(r.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, tr(text), outfit(14.0, 500), c.dim);
}
/// A picture in a circle, or an icon while there is none.
pub fn avatar(p: &Painter, r: Rect, picture_: Option<(egui::TextureId, Vec2)>) {
    let round = r.width() / 2.0;
    blend(p, r, round, 135.0, rgb(0xffb0c8), rgb(0x8d4565));
    if let Some((t, size)) = picture_ { cover(p, r.shrink(0.5), round - 0.5, t, size, Color32::WHITE) }
    border(p, r, round, 1.0, rgba(0xffc1d95c));
}
