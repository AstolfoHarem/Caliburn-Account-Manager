//! Dropdowns and right-click menus.
use super::{app::{App, Rep}, kit::*, lang::has, motion, paint::*, sound};
use egui::{Color32, CursorIcon, Id, Key, Modifiers, Order, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum What { #[default] Item, Title, Line }
/// (text, kind, tip)
pub type Flag = (String, &'static str, String);

#[derive(Clone, Default)]
pub struct Opt { pub label: String, pub icon: &'static str, pub image: String, pub note: String, pub count: Option<usize>, pub flags: Vec<Flag>, pub value: String, pub danger: bool, pub fill: bool, pub mine: bool, pub tint: Option<Color32>, pub sub: Vec<Opt>, pub run: Option<Rep>, pub what: What, pub added: bool, pub place: String, pub server: String }
impl Opt {
    pub fn new(label: impl Into<String>, icon: &'static str) -> Opt { Opt { label: label.into(), icon, ..Default::default() } }
    pub fn title(label: impl Into<String>) -> Opt { Opt { label: label.into(), what: What::Title, ..Default::default() } }
    pub fn line() -> Opt { Opt { what: What::Line, ..Default::default() } }
    pub fn value(self, value: impl Into<String>) -> Opt { Opt { value: value.into(), ..self } }
    pub fn image(self, image: impl Into<String>) -> Opt { Opt { image: image.into(), ..self } }
    pub fn note(self, note: impl Into<String>) -> Opt { Opt { note: note.into(), ..self } }
    /// A name of the user, which stays as it is in every language.
    pub fn mine(self) -> Opt { Opt { mine: true, ..self } }
    pub fn count(self, count: usize) -> Opt { Opt { count: Some(count), ..self } }
    pub fn danger(self) -> Opt { Opt { danger: true, ..self } }
    pub fn tint(self, color: Color32) -> Opt { Opt { tint: Some(color), ..self } }
    pub fn fill(self) -> Opt { Opt { fill: true, ..self } }
    pub fn sub(self, sub: Vec<Opt>) -> Opt { Opt { sub, ..self } }
    pub fn run(self, run: impl Fn(&mut App) + 'static) -> Opt { Opt { run: Some(Rc::new(run)), ..self } }
    fn height(&self) -> f32 { match self.what { What::Line => 11.0, What::Title => 28.0, What::Item => if self.note.is_empty() { 36.0 } else { 46.0 } } }
}

/// What a dropdown shows.
#[derive(Clone, Default)]
pub struct Menu {
    pub options: Vec<Opt>, pub value: Option<String>, /// Type in the box itself
    pub search: Option<bool>, /// Text that is not in the list can be used too
    pub custom: bool, /// What the box starts with
    pub text: Option<String>, pub width: f32, pub none: &'static str, pub pick: Option<Rc<dyn Fn(&mut App, &Opt)>>, /// Which text can be used
    pub accepts: Option<fn(&str) -> bool>, /// The option that a text stands for
    pub same: Option<Rc<dyn Fn(&str) -> Option<Opt>>>, /// Clicking elsewhere uses the text
    pub keep: bool, pub opened: Option<Rep>,
}
impl Menu {
    pub fn new(options: Vec<Opt>, value: impl Into<String>, pick: impl Fn(&mut App, &Opt) + 'static) -> Menu { Menu { options, value: Some(value.into()), pick: Some(Rc::new(pick)), none: "Nothing found", ..Default::default() } }
    fn filter(&self, text: &str) -> Vec<Opt> {
        let (text, wanted) = (text.trim(), text.trim().to_lowercase());
        if wanted.is_empty() { return self.options.clone() }
        if let Some(same) = self.same.as_ref().and_then(|f| f(text)) { return vec![same] }
        let mut found: Vec<Opt> = self.options.iter().filter(|o| o.what == What::Item && (has(&o.label, &wanted) || has(&o.note, &wanted))).cloned().collect();
        if self.custom && self.accepts.is_none_or(|f| f(text)) && !found.iter().any(|o| o.label.to_lowercase() == wanted) { found.insert(0, Opt { added: true, ..Opt::new(text, "plus").value(text) }) }
        found
    }
}

pub struct OpenMenu { id: Id, menu: Menu, make: Option<Rc<dyn Fn(&App) -> Menu>>, anchor: Rect, point: bool, searching: bool, shown: Rc<Vec<Opt>>, side: Option<Side>, /// The keyboard is in the side menu
    inside: bool, /// The entry under the mouse, and since when
    wish: Option<(usize, f64)>, /// The keyboard was used last, so a mouse that only lies there opens nothing
    keys: bool, at: Option<usize>, find: String, typed: String, leaving: bool, scroll: bool, seen: u64, drawn: bool, rect: Rect, focus: bool }

/// The menu beside an entry with an arrow. `from` = which entry, `row` = where that one is.
struct Side { from: usize, options: Rc<Vec<Opt>>, row: Rect, rect: Rect, leaving: bool }
impl OpenMenu {
    fn side(&self) -> Option<&Side> { self.side.as_ref().filter(|s| !s.leaving) }
    /// The list the keyboard is in
    fn list(&self) -> Rc<Vec<Opt>> { match self.side() { Some(side) if self.inside => side.options.clone(), _ => self.shown.clone() } }
}
fn items(options: &[Opt]) -> impl Iterator<Item = &Opt> { options.iter().filter(|o| o.what == What::Item) }
fn tall(options: &[Opt]) -> f32 { 12.0 + options.iter().map(Opt::height).sum::<f32>() + if options.is_empty() { 43.0 } else { 0.0 } }

const IN: &str = "menu in";
const OUT: &str = "menu out";
const SIDE_IN: &str = "menu side in";
const SIDE_OUT: &str = "menu side out";

/// How a dropdown looks in different places.
#[derive(Clone, Copy)]
pub struct Drop { pub radius: f32, pub size: f32, pub color: Option<Color32> }
pub const BIG: Drop = Drop { radius: 11.0, size: 14.0, color: None };
pub const ROW: Drop = Drop { radius: 9.0, size: 13.5, color: None };

impl App {
    /// A dropdown. `make` lists what it offers.
    #[allow(clippy::too_many_arguments)]
    pub fn dd(&mut self, ui: &mut Ui, r: Rect, id: Id, icon: &'static str, label: &str, style: Drop, make: impl Fn(&App) -> Menu + 'static) {
        let open = self.menu.as_ref().is_some_and(|m| m.id == id && !m.leaving);
        let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hot(&resp);
        let c = pal();
        let was = motion::on(id.with("was"), resp.hovered());
        let lit = motion::on(id.with("lit"), open);
        let turn = motion::spring(id.with("chevron"), open as u8 as f32);
        let scale = press_scale(&resp, 1.0, 0.965);
        let mut typed = None;
        moved(ui, r.center(), scale, Vec2::ZERO, |ui| {
            let p = ui.painter().clone();
            if lit > 0.0 { p.rect_filled(r.expand(3.0), style.radius + 3.0, fade(c.wash, lit)); }
            blend(&p, r, style.radius, 112.0, c.box_a, c.box_b);
            border(&p, r, style.radius, 1.0, mix(mix(c.edge, rgba(0xff9dc290), was), c.pink, lit));
            let arrow = Rect::from_center_size(pos2(r.right() - 6.0 - 13.0, r.center().y), Vec2::splat(26.0));
            let mut x = r.left() + if style.size < 14.0 { 10.0 } else { 12.0 };
            if !icon.is_empty() { mark(&p, pos2(x + 9.0, r.center().y), icon, 18.0, c.btn_icon); x += 28.0 }
            let inner = Rect::from_min_max(pos2(x, r.top()), pos2(arrow.left() - 6.0, r.bottom()));
            let color = style.color.unwrap_or(c.btn_text);
            if let Some(m) = self.menu.as_mut().filter(|m| m.id == id && !m.leaving && m.searching) {
                let mut find = std::mem::take(&mut m.find);
                let box_id = id.with("find");
                let t = Text::new(label).bare().mute().font(outfit(style.size, 500)).show(ui, inner, box_id, &mut find);
                if m.focus { m.focus = false; ui.memory_mut(|mem| mem.request_focus(box_id)); if !find.is_empty() { select_all(ui.ctx(), box_id, find.chars().count()) } }
                if t.changed { typed = Some(find.clone()) }
                m.find = find;
            } else { text_in(&p, inner, label, outfit(style.size, 620), mix(color, c.rose, was)); }
            chevron(&p, arrow, turn, was, 7.0, 18.0);
            let t = motion::part(id.with("shine"), 0.62);
            if t < 1.0 { shine(&p, r, style.radius, t) }
            if resp.has_focus() && !open { border(&p, r, style.radius, 1.5, c.rose) }
        });
        if let Some(m) = self.menu.as_mut().filter(|m| m.id == id) { m.anchor = r; m.drawn = true }
        if typed.is_some() {
            if let Some(m) = &mut self.menu { m.shown = Rc::new(m.menu.filter(&m.find)); m.at = if m.find.is_empty() { None } else { Some(0) }; m.side = None; m.inside = false; m.scroll = true }
            sound::play("tick", 1.1)
        }
        let over_arrow = resp.interact_pointer_pos().is_none_or(|q| q.x > r.right() - 40.0);
        if resp.clicked() && !(open && self.menu.as_ref().is_some_and(|m| m.searching) && !over_arrow) {
            self.flip_menu(id, r, make)
        }
    }
    /// A dropdown that draws itself.
    pub fn dd_with(&mut self, ui: &mut Ui, r: Rect, id: Id, make: impl Fn(&App) -> Menu + 'static, draw: impl FnOnce(&mut Ui, &egui::Response, bool)) {
        let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hot(&resp);
        draw(ui, &resp, self.menu.as_ref().is_some_and(|m| m.id == id && !m.leaving));
        if let Some(m) = self.menu.as_mut().filter(|m| m.id == id) { m.anchor = r; m.drawn = true }
        if resp.clicked() { self.flip_menu(id, r, make) }
    }
    fn flip_menu(&mut self, id: Id, r: Rect, make: impl Fn(&App) -> Menu + 'static) {
        if self.menu.as_ref().is_some_and(|m| m.id == id && !m.leaving) { return self.close_menu(false) }
        self.close_menu(true);
        let menu = make(self);
        let searching = menu.search.unwrap_or(menu.options.len() > 7);
        let find = if searching && menu.custom { menu.text.clone().or(menu.value.clone()).unwrap_or_default() } else { String::new() };
        let opened = menu.opened.clone();
        self.menu = Some(OpenMenu { id, shown: Rc::new(menu.options.clone()), menu, make: Some(Rc::new(make)), anchor: r, point: false, searching, side: None, inside: false, wish: None, keys: false, at: None, typed: find.clone(), find, leaving: false, scroll: true, seen: self.news, drawn: true, rect: Rect::NOTHING, focus: searching });
        motion::start(id.with("shine"));
        motion::start(Id::new(IN));
        sound::play("open", 1.15);
        sound::play_in("pop", 1.2, 0.09);
        if let Some(opened) = opened { opened(self) }
    }

    /// A menu where the mouse is.
    pub fn point_menu(&mut self, options: Vec<Opt>) {
        self.close_menu(true);
        let q = self.ctx.input(|i| i.pointer.interact_pos()).unwrap_or(self.shell.center());
        self.menu = Some(OpenMenu { id: Id::new("point menu"), shown: Rc::new(options), menu: Menu { none: "Nothing found", ..Default::default() }, make: None, anchor: Rect::from_min_size(q, Vec2::ZERO), point: true, searching: false, side: None, inside: false, wish: None, keys: false, at: None, find: String::new(), typed: String::new(), leaving: false, scroll: false, seen: self.news, drawn: true, rect: Rect::NOTHING, focus: false });
        motion::start(Id::new(IN));
        sound::play("pop", 1.2);
    }

    pub fn close_menu(&mut self, fast: bool) {
        if fast || motion::still() { self.menu = None; return }
        if let Some(m) = self.menu.as_mut().filter(|m| !m.leaving) { m.leaving = true; motion::start(Id::new(OUT)); sound::play("close", 1.2) }
    }
    pub fn menu_open(&self) -> bool { self.menu.as_ref().is_some_and(|m| !m.leaving) }

    /// Closes a menu because something else was clicked. A link that was pasted into the box is used.
    fn leave_menu(&mut self) {
        let used = self.menu.as_ref().and_then(|m| {
            let text = m.find.trim().to_owned();
            if !m.menu.keep || text.is_empty() || text == m.typed || m.menu.accepts.is_some_and(|f| !f(&text)) { return None }
            let opt = m.menu.same.as_ref().and_then(|f| f(&text)).unwrap_or(Opt { added: true, ..Opt::new(text.clone(), "plus").value(text) });
            m.menu.pick.clone().map(|pick| (pick, opt))
        });
        self.close_menu(false);
        if let Some((pick, opt)) = used { pick(self, &opt) }
    }

    fn pick_item(&mut self, n: usize, opt: Opt) {
        if !opt.sub.is_empty() { return self.open_side(n, false) }
        sound::play("press", 1.05);
        let pick = self.menu.as_ref().and_then(|m| m.menu.pick.clone());
        self.close_menu(false);
        if let Some(run) = opt.run { run(self) } else if let Some(pick) = pick { pick(self, &opt) }
    }
    /// Opens the menu beside an entry. `keys` = the keyboard goes there too.
    fn open_side(&mut self, n: usize, keys: bool) {
        let Some(m) = self.menu.as_mut().filter(|m| !m.leaving) else { return };
        m.wish = None;
        if keys { m.inside = true; m.at = Some(0) }
        if m.side().is_some_and(|s| s.from == n) { return }
        let Some(options) = items(&m.shown).nth(n).map(|o| Rc::new(o.sub.clone())) else { return };
        if !keys { m.inside = false; if m.at.is_some() { m.at = Some(n) } }
        m.side = Some(Side { from: n, options, row: Rect::NOTHING, rect: Rect::NOTHING, leaving: false });
        motion::start(Id::new(SIDE_IN));
        sound::play("pop", 1.3);
    }
    /// The open menu, the one beside it and the entry that belongs to
    #[cfg(test)]
    pub fn menus(&self) -> Option<(Rect, Option<(usize, Rect)>)> { self.menu.as_ref().filter(|m| !m.leaving).map(|m| (m.rect, m.side().map(|s| (s.from, s.rect)))) }
    fn close_side(&mut self) {
        let Some(m) = self.menu.as_mut() else { return };
        m.wish = None;
        let Some(side) = m.side.as_mut().filter(|s| !s.leaving) else { return };
        side.leaving = true;
        if std::mem::take(&mut m.inside) { m.at = Some(side.from) }
        motion::start(Id::new(SIDE_OUT));
    }

    /// Keys while a menu is open.
    pub fn menu_keys(&mut self) {
        let ctx = self.ctx.clone();
        let Some(m) = self.menu.as_mut().filter(|m| !m.leaving) else { return };
        let key = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let list = m.list();
        let count = items(&list).count();
        let (down, up) = (key(Key::ArrowDown), key(Key::ArrowUp));
        if (down || up) && count > 0 {
            m.at = Some(match m.at {
                None => if down { items(&list).position(|o| Some(&o.value) == m.menu.value.as_ref() && o.run.is_none()).unwrap_or(0) } else { count - 1 },
                Some(i) => (i + if up { count - 1 } else { 1 }) % count,
            });
            (m.scroll, m.keys) = (true, true);
            sound::play("hover", 1.0);
            if !m.inside { return self.close_side() }
        }
        let at = m.at.or(if count == 1 { Some(0) } else { None });
        let opt = at.and_then(|i| items(&list).nth(i).cloned());
        let beside = opt.as_ref().is_some_and(|o| !o.sub.is_empty());
        if m.inside && key(Key::ArrowLeft) { m.keys = true; return self.close_side() }
        let enter = key(Key::Enter) || !m.searching && key(Key::Space);
        if let (Some(at), Some(opt)) = (at, opt) {
            if beside && (enter || key(Key::ArrowRight)) { m.keys = true; return self.open_side(at, true) }
            if enter { return self.pick_item(at, opt) }
        }
        if key(Key::Escape) { if m.side().is_none() { self.close_menu(false) } else { m.keys = true; self.close_side() } return }
        if key(Key::Tab) { self.leave_menu() }
    }

    pub fn draw_menu(&mut self) {
        let ctx = self.ctx.clone();
        let screen = ctx.content_rect();
        let Some(m) = &mut self.menu else { return };
        // What it belongs to is gone.
        if !m.point && !std::mem::take(&mut m.drawn) { self.menu = None; return }
        if m.leaving && !motion::running(Id::new(OUT), 0.12) { self.menu = None; return }
        // News without losing the search or the place in the list
        if m.seen != self.news && !m.leaving && let Some(make) = m.make.clone() {
            let menu = make(self);
            let m = self.menu.as_mut().expect("open");
            m.seen = self.news;
            if m.side.is_none() { m.shown = Rc::new(if m.find != m.typed { menu.filter(&m.find) } else { menu.options.clone() }) }
            m.menu = menu;
        }
        let m = self.menu.as_mut().expect("open");
        if m.side.as_ref().is_some_and(|s| s.leaving) && !motion::running(Id::new(SIDE_OUT), 0.1) { m.side = None }
        let shown = m.shown.clone();
        let height = tall(&shown);
        let (rect, up) = if m.point {
            let h = height.min(640.0).min(screen.height() - 40.0);
            (at(m.anchor.left().min(screen.right() - 256.0).max(20.0), m.anchor.top().min(screen.bottom() - h - 20.0).max(20.0), 236.0, h), false)
        } else {
            let w = m.menu.width.max(200.0).max(m.anchor.width()).min(screen.width() - 40.0);
            let below = screen.bottom() - m.anchor.bottom() - 26.0;
            let up = height.min(340.0) > below && m.anchor.top() - 26.0 > below;
            let h = height.min(340.0).min((if up { m.anchor.top() - 26.0 } else { below }).max(80.0));
            // At the right edge of a popup it ends where the dropdown ends.
            let x = if m.anchor.left() + w > screen.right() - 44.0 { m.anchor.right() - w } else { m.anchor.left() };
            (at(x.min(screen.right() - w - 20.0).max(20.0), if up { m.anchor.top() - h - 6.0 } else { m.anchor.bottom() + 6.0 }, w, h), up)
        };
        m.rect = rect;
        let (leaving, point, chosen, none, find) = (m.leaving, m.point, m.menu.value.clone(), m.menu.none, m.find != m.typed && !m.find.is_empty());
        let (at_, inside, scroll) = (m.at, m.inside, std::mem::take(&mut m.scroll));
        let beside = m.side().map(|s| s.from);
        let (sx, sy, alpha) = if leaving { let t = motion::part(Id::new(OUT), 0.12); (1.0 - 0.05 * t, 1.0 - 0.25 * t, 1.0 - t) } else { let t = motion::part(Id::new(IN), if point { 0.36 } else { 0.42 }); let b = motion::bounce(t); (0.9 + 0.1 * b, 0.55 + 0.45 * b, (t / 0.4).min(1.0)) };
        let origin = if point { rect.min } else if up { rect.center_bottom() } else { rect.center_top() };
        let look = Look { rect, height, at: at_.filter(|_| !inside), lit: beside, chosen: chosen.filter(|_| !find), scroll, none, leaving, origin, scale: vec2(sx, sy), alpha };
        let mut seen = self.menu_list(Id::new("menu"), &shown, look);

        // The menu beside it, on the left when there is more room
        if let Some(m) = &mut self.menu && let Some(side) = &mut m.side {
            if let Some(row) = seen.row { side.row = row }
            let (options, row, out) = (side.options.clone(), side.row, side.leaving);
            let height = tall(&options);
            let (w, h) = (236.0, height.min(screen.height() - 40.0));
            let (right, left) = (rect.right() + 3.0, rect.left() - 3.0 - w);
            let turned = right + w > screen.right() - 20.0 && screen.left() + 20.0 - left < right + w - screen.right() + 20.0;
            let x = if turned { left.max(screen.left() + 20.0) } else { right.min(screen.right() - 20.0 - w) };
            let beside = at(x, (row.top() - 6.0).min(screen.bottom() - 20.0 - h).max(screen.top() + 20.0), w, h);
            side.rect = beside;
            let origin = pos2(if turned { beside.right() } else { beside.left() }, row.center().y.clamp(beside.top(), beside.bottom()));
            let (scale, alpha) = if leaving { (vec2(sx, sy), alpha) } else if out { let t = motion::part(Id::new(SIDE_OUT), 0.1); (vec2(1.0 - 0.12 * t, 1.0 - 0.05 * t), 1.0 - t) } else { let t = motion::part(Id::new(SIDE_IN), 0.36); let b = motion::bounce(t); (vec2(0.6 + 0.4 * b, 0.86 + 0.14 * b), (t / 0.35).min(1.0)) };
            let look = Look { rect: beside, height, at: at_.filter(|_| inside), lit: None, chosen: None, scroll, none, leaving: leaving || out, origin, scale, alpha };
            // A press on the first menu would bring that one to the front.
            ctx.move_to_top(egui::LayerId::new(Order::Foreground, Id::new("side menu")));
            let other = self.menu_list(Id::new("side menu"), &options, look);
            if other.on.is_some() { seen.on = None }
            self.follow_mouse(&ctx, seen.on, other.on, turned);
            seen.picked = seen.picked.or(other.picked);
        } else { self.follow_mouse(&ctx, seen.on, None, false) }
        if let Some((n, opt)) = seen.picked { self.pick_item(n, opt) }

        // A press or a turn of the wheel somewhere else
        if let Some(m) = self.menu.as_ref().filter(|m| !m.leaving) {
            let (pressed, wheel, q) = ctx.input(|i| (i.pointer.any_pressed(), i.smooth_scroll_delta() != Vec2::ZERO, i.pointer.interact_pos()));
            let outside = q.is_some_and(|q| !m.rect.contains(q) && !m.side.as_ref().is_some_and(|s| s.rect.contains(q)) && !(m.anchor.contains(q) && !m.point));
            if pressed && outside && motion::part(Id::new(IN), 0.05) >= 1.0 { self.leave_menu() } else if wheel && outside { self.close_menu(false) }
        }
    }

    /// Opens and closes the menu beside the entry under the mouse. A remote desktop moves the mouse in big steps, so one step counts for a moment.
    fn follow_mouse(&mut self, ctx: &egui::Context, on: Option<usize>, beside: Option<usize>, turned: bool) {
        let Some(m) = self.menu.as_mut().filter(|m| !m.leaving) else { return };
        let (moving, speed) = ctx.input(|i| (i.pointer.is_moving() || i.pointer.time_since_last_movement() < 0.1, i.pointer.velocity().x));
        if moving {
            m.keys = false;
            if let Some(n) = beside.or(on) { m.inside = beside.is_some(); if m.at.is_some() { m.at = Some(n) } }
        }
        let open = m.side().map(|s| s.from);
        let Some(n) = on.filter(|n| !m.keys && open != Some(*n)) else { m.wish = None; return };
        let sub = items(&m.shown).nth(n).is_some_and(|o| !o.sub.is_empty());
        if !sub && open.is_none() { m.wish = None; return }
        let since = match m.wish { Some((wish, since)) if wish == n => since, _ => { m.wish = Some((n, motion::now())); motion::now() } };
        // On its way to the side menu the mouse crosses other entries.
        let wait = if open.is_some() && (if turned { -speed } else { speed }) > 40.0 { 0.35 } else { 0.08 } - (motion::now() - since);
        if wait > 0.0 { motion::wake(ctx, wait) } else if sub { self.open_side(n, false) } else { self.close_side() }
    }

    /// Draws one list of entries.
    fn menu_list(&mut self, id: Id, options: &[Opt], look: Look) -> Seen {
        let ctx = self.ctx.clone();
        let screen = ctx.content_rect();
        let Look { rect, .. } = look;
        let mut seen = Seen::default();
        layer(id, Order::Foreground, rect).interactable(!look.leaving).show(&ctx, |ui| {
            ui.set_clip_rect(screen);
            ui.allocate_rect(rect, Sense::click());
            ui.set_opacity(look.alpha);
            squashed(ui, look.origin, look.scale.x, look.scale.y, Vec2::ZERO, |ui| {
                let c = pal();
                shadow(ui.painter(), rect, 13.0, 18.0, 34.0, rgba(0x09060c99));
                blend(ui.painter(), rect, 13.0, 140.0, c.menu_a, c.menu_b);
                border(ui.painter(), rect, 13.0, 1.0, rgba(0xfd94b788));
                let inner = rect.shrink(1.0);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                child.set_clip_rect(inner.intersect(screen));
                egui::ScrollArea::vertical().id_salt(("menu scroll", id)).auto_shrink([false, false]).max_height(inner.height()).show(&mut child, |ui| {
                    let (all, _) = ui.allocate_exact_size(vec2(inner.width(), look.height - 2.0), Sense::hover());
                    let (left, wide) = (all.left() + 4.0, all.width() - 8.0);
                    let mut y = all.top() + 5.0;
                    let mut n = 0;
                    if options.is_empty() { text_mid(ui.painter(), at(left, y, wide, 43.0), look.none, outfit(14.0, 430), c.dim) }
                    let view = ui.clip_rect();
                    for o in options {
                        let r = at(left, y, wide, o.height());
                        y += o.height();
                        match o.what {
                            What::Line => { ui.painter().hline(left + 8.0..=left + wide - 8.0, r.center().y, (1.0, c.edge)); }
                            What::Title => { text_in(ui.painter(), at(left + 10.0, r.top() + 4.0, wide - 20.0, 22.0), &o.label, outfit(11.5, 670), c.rose); }
                            What::Item => {
                                let is = o.run.is_none() && o.sub.is_empty() && look.chosen.as_ref() == Some(&o.value);
                                if look.scroll && (look.at == Some(n) || look.at.is_none() && is) { ui.scroll_to_rect(r, if look.at.is_none() { Some(egui::Align::Center) } else { None }) }
                                if look.lit == Some(n) { seen.row = Some(r) }
                                if r.intersects(view) {
                                    let resp = item(self, ui, r, o, id.with(("menu item", n)), look.at == Some(n) || look.lit == Some(n), is);
                                    if resp.hovered() { seen.on = Some(n) }
                                    if resp.clicked() { seen.picked = Some((n, o.clone())) }
                                }
                                n += 1;
                            }
                        }
                    }
                });
            });
        });
        seen
    }

    /// Cut, copy and paste for the text box that was clicked with the right button.
    pub fn text_menu(&mut self) {
        let Some(id) = self.ctx.data_mut(|d| d.remove_temp::<Option<Id>>(Id::new("text menu"))).flatten() else { return };
        let send = move |command: fn() -> egui::ViewportCommand| move |app: &mut App| { app.ctx.memory_mut(|m| m.request_focus(id)); app.later(0.02, move |app| app.ctx.send_viewport_cmd(command())) };
        self.ctx.memory_mut(|m| m.request_focus(id));
        self.point_menu(vec![Opt::new("Cut", "x").run(send(|| egui::ViewportCommand::RequestCut)), Opt::new("Copy", "copy").run(send(|| egui::ViewportCommand::RequestCopy)), Opt::new("Paste", "note").run(send(|| egui::ViewportCommand::RequestPaste)), Opt::line(), Opt::new("Select all", "check").run(move |app| { app.ctx.memory_mut(|m| m.request_focus(id)); select_all(&app.ctx, id, 10_000_000) })]);
    }
}

/// How a list is drawn. `at` = where the keyboard is, `lit` = whose side menu is open.
struct Look { rect: Rect, height: f32, at: Option<usize>, lit: Option<usize>, chosen: Option<String>, scroll: bool, none: &'static str, leaving: bool, origin: Pos2, scale: Vec2, alpha: f32 }
/// What the mouse is on, what was clicked, and where the entry with the side menu is
#[derive(Default)]
struct Seen { on: Option<usize>, picked: Option<(usize, Opt)>, row: Option<Rect> }

fn item(app: &mut App, ui: &mut Ui, r: Rect, o: &Opt, id: Id, at_: bool, chosen: bool) -> egui::Response {
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    hot(&resp);
    let c = pal();
    let scale = press_scale(&resp, 1.0, 0.96);
    moved(ui, r.center(), scale, Vec2::ZERO, |ui| {
        let p = ui.painter().clone();
        if chosen { p.rect_filled(r, 9.0, rgba(0xff809a22)); border(&p, r, 9.0, 1.0, rgba(0xffafc63b)) }
        if at_ || resp.hovered() { p.rect_filled(r, 9.0, rgba(0xff9fc021)); }
        let color = if o.danger { sign(0xff91ad) } else if at_ || chosen || resp.hovered() { rgb(0xffffff) } else { c.dim };
        let mut x = r.left() + 9.0;
        match app.pic(&o.image) {
            Some((t, size)) => { cover(&p, Rect::from_center_size(pos2(x + 13.0, r.center().y), Vec2::splat(26.0)), 7.0, t, size, Color32::WHITE); x += 35.0 }
            None if !o.icon.is_empty() => { let inset = if o.image.is_empty() { 0.0 } else { 4.5 }; Mark::new(o.icon, 17.0, if o.danger { color } else { o.tint.unwrap_or(c.pink) }).fill(o.fill).draw(&p, pos2(x + 8.5 + inset, r.center().y)); x += 26.0 + inset * 2.0 }
            None => {}
        }
        let mut right = r.right() - 9.0;
        if !o.sub.is_empty() { mark(&p, pos2(right - 8.0, r.center().y), "right", 17.0, c.pink); right -= 24.0 } else if chosen { let q = pos2(right - 8.0, r.center().y); p.circle_filled(q, 8.0, c.pink); Mark::new("check", 12.0, rgb(0x1c111c)).thick(3.0).draw(&p, q); right -= 24.0 }
        if let Some(n) = o.count { right = text_right(&p, Rect::from_min_max(r.min, pos2(right, r.bottom())), &n.to_string(), outfit(12.0, 430), c.dim) - 9.0 }
        for (text, kind, tip) in o.flags.iter().rev() { let w = flag_width(ui, text); chip(ui, pos2(right - w, r.center().y - 9.5), text, kind, tip); right -= w + 5.0 }
        let inner = Rect::from_min_max(pos2(x, r.top()), pos2(right, r.bottom()));
        let label = if o.mine || !o.image.is_empty() || o.tint.is_some() { own(&o.label) } else { o.label.clone() };
        if o.note.is_empty() { text_in(&p, inner, &label, outfit(14.0, 500), color); } else {
            text_in(&p, at(x, r.top() + 5.0, inner.width(), 19.0), &label, outfit(14.0, 500), color);
            text_in(&p, at(x, r.top() + 24.0, inner.width(), 16.0), &o.note, outfit(12.0, 430), c.dim);
        }
    });
    resp
}
