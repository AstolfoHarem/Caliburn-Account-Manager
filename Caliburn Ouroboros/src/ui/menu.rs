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

pub struct OpenMenu { id: Id, menu: Menu, make: Option<Rc<dyn Fn(&App) -> Menu>>, anchor: Rect, point: bool, searching: bool, shown: Rc<Vec<Opt>>, back: Vec<Rc<Vec<Opt>>>, at: Option<usize>, find: String, typed: String, leaving: bool, scroll: bool, seen: u64, drawn: bool, rect: Rect, focus: bool }

const IN: &str = "menu in";
const OUT: &str = "menu out";
const TURN: &str = "menu turn";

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
            if let Some(m) = &mut self.menu { m.shown = Rc::new(m.menu.filter(&m.find)); m.at = if m.find.is_empty() { None } else { Some(0) }; m.back.clear(); m.scroll = true }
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
        self.menu = Some(OpenMenu { id, shown: Rc::new(menu.options.clone()), menu, make: Some(Rc::new(make)), anchor: r, point: false, searching, back: vec![], at: None, typed: find.clone(), find, leaving: false, scroll: true, seen: self.news, drawn: true, rect: Rect::NOTHING, focus: searching });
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
        self.menu = Some(OpenMenu { id: Id::new("point menu"), shown: Rc::new(options), menu: Menu { none: "Nothing found", ..Default::default() }, make: None, anchor: Rect::from_min_size(q, Vec2::ZERO), point: true, searching: false, back: vec![], at: None, find: String::new(), typed: String::new(), leaving: false, scroll: false, seen: self.news, drawn: true, rect: Rect::NOTHING, focus: false });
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

    fn pick_item(&mut self, opt: Opt) {
        sound::play("press", 1.05);
        if !opt.sub.is_empty() {
            if let Some(m) = &mut self.menu { m.back.push(m.shown.clone()); m.shown = Rc::new(opt.sub); m.at = None; m.scroll = true }
            return motion::start(Id::new(TURN))
        }
        let pick = self.menu.as_ref().and_then(|m| m.menu.pick.clone());
        self.close_menu(false);
        if let Some(run) = opt.run { run(self) } else if let Some(pick) = pick { pick(self, &opt) }
    }
    fn menu_back(&mut self) {
        if let Some(m) = &mut self.menu && let Some(before) = m.back.pop() { m.shown = before; m.at = None; motion::start(Id::new(TURN)); sound::play("close", 1.3) }
    }

    /// Keys while a menu is open.
    pub fn menu_keys(&mut self) {
        let ctx = self.ctx.clone();
        let Some(m) = self.menu.as_mut().filter(|m| !m.leaving) else { return };
        let key = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let places: Vec<usize> = m.shown.iter().enumerate().filter(|(_, o)| o.what == What::Item).map(|(i, _)| i).collect();
        let extra = !m.back.is_empty() as usize;
        let count = places.len() + extra;
        let (down, up) = (key(Key::ArrowDown), key(Key::ArrowUp));
        if (down || up) && count > 0 {
            m.at = Some(match m.at {
                None => if down { places.iter().position(|i| Some(&m.shown[*i].value) == m.menu.value.as_ref() && m.shown[*i].run.is_none()).map_or(0, |i| i + extra) } else { count - 1 },
                Some(i) => (i + if up { count - 1 } else { 1 }) % count,
            });
            m.scroll = true;
            sound::play("hover", 1.0)
        }
        let enter = key(Key::Enter) || !m.searching && key(Key::Space);
        if enter {
            let at = m.at.or(if count == 1 { Some(0) } else { None });
            match at { Some(0) if extra == 1 => return self.menu_back(), Some(i) => { let opt = m.shown[places[i - extra]].clone(); return self.pick_item(opt) } None => {} }
        }
        if key(Key::Escape) { if m.back.is_empty() { self.close_menu(false) } else { self.menu_back() } return }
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
            if m.back.is_empty() { m.shown = Rc::new(if m.find != m.typed { menu.filter(&m.find) } else { menu.options.clone() }) }
            m.menu = menu;
        }
        let m = self.menu.as_mut().expect("open");
        let (shown, extra) = (m.shown.clone(), !m.back.is_empty());
        let mut height: f32 = 12.0 + shown.iter().map(Opt::height).sum::<f32>() + if extra { 47.0 } else { 0.0 };
        if shown.is_empty() { height += 43.0 }
        let (rect, up) = if m.point {
            let h = height.min(640.0).min(screen.height() - 40.0);
            (at(m.anchor.left().min(screen.right() - 256.0).max(20.0), m.anchor.top().min(screen.bottom() - h - 20.0).max(20.0), 236.0, h), false)
        } else {
            let w = m.menu.width.max(200.0).max(m.anchor.width()).min(screen.width() - 40.0);
            let below = screen.bottom() - m.anchor.bottom() - 26.0;
            let up = height.min(340.0) > below && m.anchor.top() - 26.0 > below;
            let h = height.min(340.0).min((if up { m.anchor.top() - 26.0 } else { below }).max(80.0));
            (at(m.anchor.left().min(screen.right() - w - 20.0).max(20.0), if up { m.anchor.top() - h - 6.0 } else { m.anchor.bottom() + 6.0 }, w, h), up)
        };
        m.rect = rect;
        let (leaving, point, chosen, none, find) = (m.leaving, m.point, m.menu.value.clone(), m.menu.none, m.find != m.typed && !m.find.is_empty());
        let (at_, scroll) = (m.at, std::mem::take(&mut m.scroll));

        let mut picked = None;
        let mut hovered = None;
        layer(Id::new("menu"), Order::Foreground, rect).interactable(!leaving).show(&ctx, |ui| {
            ui.set_clip_rect(screen);
            ui.allocate_rect(rect, Sense::click());
            let (sx, sy, alpha) = if leaving { let t = motion::part(Id::new(OUT), 0.12); (1.0 - 0.05 * t, 1.0 - 0.25 * t, 1.0 - t) } else { let t = motion::part(Id::new(IN), if point { 0.36 } else { 0.42 }); let b = motion::bounce(t); (0.9 + 0.1 * b, 0.55 + 0.45 * b, (t / 0.4).min(1.0)) };
            ui.set_opacity(alpha);
            let origin = if point { rect.min } else if up { rect.center_bottom() } else { rect.center_top() };
            squashed(ui, origin, sx, sy, Vec2::ZERO, |ui| {
                let c = pal();
                shadow(ui.painter(), rect, 13.0, 18.0, 34.0, rgba(0x09060c99));
                blend(ui.painter(), rect, 13.0, 140.0, c.menu_a, c.menu_b);
                border(ui.painter(), rect, 13.0, 1.0, rgba(0xfd94b788));
                let turn = motion::settle(motion::part(Id::new(TURN), 0.3));
                let inner = rect.shrink(1.0);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                child.set_clip_rect(inner.intersect(screen));
                child.multiply_opacity(turn.clamp(0.0, 1.0));
                egui::ScrollArea::vertical().id_salt(("menu scroll", extra, point)).auto_shrink([false, false]).max_height(inner.height()).show(&mut child, |ui| {
                    let (all, _) = ui.allocate_exact_size(vec2(inner.width(), height - 2.0), Sense::hover());
                    let (left, wide) = (all.left() + 4.0 + 46.0 * (1.0 - turn), all.width() - 8.0);
                    let mut y = all.top() + 5.0;
                    let mut n = 0;
                    if extra {
                        let r = at(left, y, wide, 36.0);
                        if item(self, ui, r, &Opt::new("Back", "left"), 0, at_ == Some(0), false, &mut hovered) { picked = Some(None) }
                        y += 41.0;
                        ui.painter().hline(left + 8.0..=left + wide - 8.0, y, (1.0, c.edge));
                        y += 6.0;
                        n = 1;
                    }
                    if shown.is_empty() { text_mid(ui.painter(), at(left, y, wide, 43.0), none, outfit(14.0, 430), c.dim) }
                    let view = ui.clip_rect();
                    for o in shown.iter() {
                        let r = at(left, y, wide, o.height());
                        y += o.height();
                        match o.what {
                            What::Line => { ui.painter().hline(left + 8.0..=left + wide - 8.0, r.center().y, (1.0, c.edge)); }
                            What::Title => { text_in(ui.painter(), at(left + 10.0, r.top() + 4.0, wide - 20.0, 22.0), &o.label, outfit(11.5, 670), c.rose); }
                            What::Item => {
                                let is = !find && o.run.is_none() && o.sub.is_empty() && chosen.as_ref() == Some(&o.value) && !extra;
                                if scroll && (at_ == Some(n) || at_.is_none() && is) { ui.scroll_to_rect(r, if at_.is_none() { Some(egui::Align::Center) } else { None }) }
                                if r.intersects(view) && item(self, ui, r, o, n, at_ == Some(n), is, &mut hovered) { picked = Some(Some(o.clone())) }
                                n += 1;
                            }
                        }
                    }
                });
            });
        });
        if let Some(i) = hovered && ctx.input(|i| i.pointer.is_moving()) && let Some(m) = &mut self.menu && m.at.is_some() { m.at = Some(i) }
        match picked { Some(None) => self.menu_back(), Some(Some(o)) => self.pick_item(o), None => {} }

        // A press or a turn of the wheel somewhere else
        if let Some(m) = self.menu.as_ref().filter(|m| !m.leaving) {
            let (pressed, wheel, q) = ctx.input(|i| (i.pointer.any_pressed(), i.smooth_scroll_delta() != Vec2::ZERO, i.pointer.interact_pos()));
            let outside = q.is_some_and(|q| !m.rect.contains(q) && !(m.anchor.contains(q) && !m.point));
            if pressed && outside && motion::part(Id::new(IN), 0.05) >= 1.0 { self.leave_menu() } else if wheel && outside { self.close_menu(false) }
        }
    }

    /// Cut, copy and paste for the text box that was clicked with the right button.
    pub fn text_menu(&mut self) {
        let Some(id) = self.ctx.data_mut(|d| d.remove_temp::<Option<Id>>(Id::new("text menu"))).flatten() else { return };
        let send = move |command: fn() -> egui::ViewportCommand| move |app: &mut App| { app.ctx.memory_mut(|m| m.request_focus(id)); app.later(0.02, move |app| app.ctx.send_viewport_cmd(command())) };
        self.ctx.memory_mut(|m| m.request_focus(id));
        self.point_menu(vec![Opt::new("Cut", "x").run(send(|| egui::ViewportCommand::RequestCut)), Opt::new("Copy", "copy").run(send(|| egui::ViewportCommand::RequestCopy)), Opt::new("Paste", "note").run(send(|| egui::ViewportCommand::RequestPaste)), Opt::line(), Opt::new("Select all", "check").run(move |app| { app.ctx.memory_mut(|m| m.request_focus(id)); select_all(&app.ctx, id, 10_000_000) })]);
    }
}

#[allow(clippy::too_many_arguments)]
fn item(app: &mut App, ui: &mut Ui, r: Rect, o: &Opt, n: usize, at_: bool, chosen: bool, hovered: &mut Option<usize>) -> bool {
    let id = Id::new(("menu item", n));
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    hot(&resp);
    if resp.hovered() { *hovered = Some(n) }
    let c = pal();
    let scale = press_scale(&resp, 1.0, 0.96);
    moved(ui, r.center(), scale, Vec2::ZERO, |ui| {
        let p = ui.painter().clone();
        if chosen { p.rect_filled(r, 9.0, rgba(0xff809a22)); border(&p, r, 9.0, 1.0, rgba(0xffafc63b)) }
        if at_ || resp.hovered() { p.rect_filled(r, 9.0, rgba(0xff9fc021)); }
        let color = if o.danger { rgb(0xff91ad) } else if at_ || chosen || resp.hovered() { Color32::WHITE } else { c.dim };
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
    _ = Pos2::ZERO;
    resp.clicked()
}
