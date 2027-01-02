//! The loading screen. The bar only moves with work that is really done.
use super::{app::*, inspector::{JOB, PLACE, PRIVATE, SAVED}, kit::*, layers::Toast, motion, paint::{self, *}, sound, window::Mode};
use egui::{Color32, Id, Painter, Rect, Shape, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};

const STAGES: [(&str, &str); 5] = [("spark", "Starting Caliburn…"), ("gear", "Restoring settings…"), ("heart", "Loading artwork…"), ("bolt", "Building interface…"), ("spark", "Ready")];
const SHOWN: [&str; 8] = ["Face", "Face-Dark", "Chibi", "Chibi-Dark", "Banner-Light", "Banner-Dark", "Background-Light", "Background-Dark"];
const LEFT: f32 = 24.0;
const WIDE: f32 = 432.0;

#[derive(Default)]
pub struct Loading { goal: f32, shown: f32, at: usize, visible: bool, leaving: bool, error: String, last: f64, waiting: Vec<(f32, Act)>, sparks: Vec<(f32, f64)>, first: Value }

impl App {
    /// Starts everything: settings, pictures, accounts, and then the window.
    pub fn start(&mut self) {
        self.loading = Some(Loading { last: motion::now(), ..Default::default() });
        self.art(&["Spark", "Loading-Light", "Loading-Dark"]);
        if !crate::core::packs::has_loading(&text(&self.pack, "name")) { self.art(&["Chibi", "Chibi-Dark"]) }
        self.ask("start.settings", json!({}), |app, v| match v { Ok(first) => app.restored(first), Err(e) => app.start_failed(&e) })
    }
    fn art(&self, names: &'static [&'static str]) {
        for name in names {
            let (tx, ctx, pack) = (self.tx.clone(), self.ctx.clone(), self.pack.clone());
            std::thread::spawn(move || { tx.send(Msg::Art(name, super::themes::load(&pack, name))).ok(); ctx.request_repaint() });
        }
    }
    /// Runs something when the bar got that far. Without a loading screen that is right away.
    fn reached(&mut self, share: f32, act: impl FnOnce(&mut App) + 'static) {
        let Some(l) = &mut self.loading else { return };
        l.goal = l.goal.max(share);
        if l.visible { l.waiting.push((share, Box::new(act))) } else { act(self) }
    }
    fn restored(&mut self, first: Value) {
        self.read_addons(&first["addons"]);
        self.use_settings(first["settings"].clone());
        self.theme = first["theme"].clone();
        self.pack = first["pack"].clone();
        self.pack_stamp = text(&self.pack, "stamp");
        // The first look of the window does not fade in from another one.
        self.look_key.clear();
        self.blocker = text(&first["multi"], "blocker");
        let show = !self.setting("Interface", "LoadingScreen").eq_ignore_ascii_case("false");
        if let Some(l) = &mut self.loading { l.first = first; l.visible = show; l.last = motion::now() }
        if show { motion::start(Id::new("load in")); motion::start(Id::new("load stage")) }
        self.reached(0.25, |app| {
            let first = app.loading.as_ref().map(|l| l.first.clone()).unwrap_or_default();
            app.read_places(&first["places"]);
            app.version = text(&first, "version");
            app.games = read_games(&first["games"]);
            app.place = app.setting("General", "SavedPlaceId").to_owned();
            app.target = app.setting("General", "SavedJobId").to_owned();
            let low = app.target.to_lowercase();
            app.join_by = if app.on("General", "JoinSaved") { SAVED } else if low.is_empty() { PLACE } else if low.starts_with("vip:") || low.contains("privateserverlinkcode") { PRIVATE } else { JOB };
            app.set.startup = flag(&first, "startup");
            app.read_memory();
            app.load_browsers(false);
            app.reached(0.5, |app| { app.art(&SHOWN); app.wait_art() })
        })
    }
    fn wait_art(&mut self) {
        let done = paint::look(|l| SHOWN.iter().filter(|n| l.art.contains_key(*n)).count());
        if let Some(l) = &mut self.loading { l.goal = l.goal.max(0.5 + 0.25 * done as f32 / SHOWN.len() as f32) }
        if done < SHOWN.len() { return self.later(0.01, |app| app.wait_art()) }
        self.reached(0.75, |app| app.ask("start.accounts", json!({}), |app, door| {
            let door = match door { Ok(door) => door, Err(e) => return app.start_failed(&e) };
            app.locked = flag(&door, "password") || text(&door, "state") == "locked";
            app.open_door(door.clone());
            if let Some(l) = &mut app.loading { l.goal = 0.92 }
            app.later(0.0, move |app| app.reached(1.0, move |app| {
                if !app.loading.as_ref().is_some_and(|l| l.visible) { return app.finish_loading(door) }
                app.later(0.5, move |app| {
                    sound::play("sparkle", 1.5);
                    if let Some(l) = &mut app.loading { l.leaving = true }
                    motion::start(Id::new("load out"));
                    sound::play("close", 1.0);
                    app.later(if motion::still() { 0.0 } else { 0.24 }, move |app| app.finish_loading(door))
                })
            }))
        }))
    }
    fn finish_loading(&mut self, door: Value) {
        self.look_at_themes();
        // They are only needed once.
        paint::look(|l| l.art.retain(|name, _| !name.starts_with("Loading")));
        crate::core::packs::forget();
        let first = self.loading.take().map(|l| l.first).unwrap_or_default();
        self.set_mode(Mode::Full);
        self.open_shell();
        let state = text(&door, "state");
        let ready = state == "ready";
        match state.as_str() { "locked" => self.later(0.45, move |app| app.ask_password(door)), "broken" => self.later(0.45, move |app| app.ask_backup(door)), _ => {} }
        if flag(&first, "gamesBroken") { self.toast(Toast::new("warn", "The game storage could not be read. A copy was kept as games.json.bak")) }
        if flag(&first, "updated") { self.ok(format!("Updated to {}", self.version)) }
        self.tell("start.ready", json!({}));
        if ready && self.on("AccountControl", "StartOnLaunch") { self.later(0.7, |app| app.open_control(Some(0))) }
    }
    /// Never leaves a loading screen that waits for nothing.
    fn start_failed(&mut self, e: &str) {
        self.ask("log", json!({"text": format!("Start: {e}")}), |_, _| {});
        if let Some(l) = &mut self.loading { l.visible = true; l.waiting.clear(); l.error = if e.is_empty() { "Caliburn could not start".into() } else { e.to_owned() } }
        sound::play("bad", 1.0)
    }

    pub fn draw_loading(&mut self, ui: &mut Ui, screen: Rect) {
        let now = motion::now();
        let Some(l) = &mut self.loading else { return };
        if !l.visible { return }
        let time = (now - l.last).clamp(0.0, 0.1) as f32;
        l.last = now;
        if l.shown < l.goal { l.shown = (l.shown + time * (0.35 + l.goal - l.shown)).min(l.goal) }
        while l.at < 4 && l.shown >= (l.at + 1) as f32 / 4.0 - 0.0001 {
            l.at += 1;
            if !motion::still() { l.sparks.push((LEFT + WIDE * l.at as f32 / 4.0, now)) }
            motion::start(Id::new("load swell"));
            motion::start(Id::new("load stage"));
            motion::start(Id::new(("gem", l.at)));
            sound::play("sparkle", 0.875 + l.at as f32 * 0.125)
        }
        l.sparks.retain(|s| now - s.1 < 0.65);
        let (shown, at_, error, leaving) = (l.shown, l.at, l.error.clone(), l.leaving);
        let sparks = l.sparks.clone();
        let broken = !error.is_empty();
        let mut due = vec![];
        while let Some(i) = l.waiting.iter().position(|w| shown >= w.0) { due.push(l.waiting.remove(i).1) }
        // Only a bar that is full and waits may rest.
        if !broken { motion::keep() }

        let r = Rect::from_center_size(screen.center(), vec2(480.0, 260.0));
        let (scale, down, alpha) = if leaving { let t = motion::part(Id::new("load out"), 0.24); let e = t * t; (1.0 - 0.12 * e, 0.0, 1.0 - e) } else { let t = motion::part(Id::new("load in"), 0.6); let s = motion::settle(t); (0.86 + 0.14 * s, 14.0 * (1.0 - s), (t / 0.3).min(1.0)) };
        let mut again = false;
        faded(ui, alpha, |ui| moved(ui, r.center(), scale, vec2(0.0, down), |ui| {
            let p = ui.painter().clone();
            let c = pal();
            shadow(&p, r, 22.0, 10.0, 26.0, rgba(0x050407b0));
            p.rect_filled(r, 22.0, rgb(0x150c18));
            let base = if c.night > 0.5 { "Loading-Dark" } else { "Loading-Light" };
            if let Some((t, size)) = art(base) { cover(&p, r, 22.0, t, size, Color32::WHITE) }
            // Astolfo has the name and the dark ground for the bar in the picture.
            if self.writes_logo(base) {
                if art(base).is_none() { p.rect_filled(r, 22.0, c.light); } else { gradient(&p, r, 22.0, 90.0, &[(0.0, fade(c.light, 0.94)), (0.26, fade(c.light, 0.8)), (0.58, fade(c.light, 0.0))]) }
                gradient(&p, r, 22.0, 180.0, &[(0.0, fade(c.shell, 0.0)), (0.5, fade(c.shell, 0.0)), (0.76, fade(c.shell, 0.9)), (1.0, c.shell)]);
                // Without a picture the small figure stands beside the name.
                let figure = art("Chibi").filter(|_| art(base).is_none());
                super::accounts::logo(ui, &p, r.min + vec2(30.0, 46.0), 43.0, 6.0);
                if let Some((t, _)) = figure {
                    let bob = motion::drift(ui.ctx(), 3.4, 0.0, 0.08);
                    turned(&p, r.min + vec2(372.0, 104.0 - 7.0 * bob), Vec2::splat(116.0), t, WHOLE, (6.0 - 5.0 * bob).to_radians(), Color32::WHITE)
                }
            }
            border(&p, r, 22.0, 1.0, rgba(0xffb4ce7a));
            let o = r.min;

            let (icon, text) = STAGES[at_];
            let t = motion::part(Id::new("load stage"), 0.5);
            let s = motion::bounce(t);
            Mark::new(icon, 21.0, rgb(0xffd9e6)).fill(true).turn(-40.0 * (1.0 - s)).grow(0.3 + 0.7 * s).draw(&p, o + vec2(33.5, 208.5));
            let e = motion::out((motion::part(Id::new("load stage"), 0.35)).min(1.0));
            let dark = if is_day() { NONE } else { rgba(0x00000099) };
            let line_ = at(o.x + 52.0, o.y + 197.0 + 10.0 * (1.0 - e), 330.0, 21.0);
            let shown_text = if broken { &error } else { text };
            text_in(&p, line_.translate(vec2(0.0, 1.0)), shown_text, outfit(16.0, 620), fade(dark, e));
            text_in(&p, line_, shown_text, outfit(16.0, 620), fade(rgb(0xffffff), e));
            let place = at(o.x + 300.0, o.y + 196.0, 480.0 - 300.0 - 23.0, 24.0);
            for (d, color) in [(1.0, dark), (0.0, rgb(0xffb4ce))] {
                let x = text_right(&p, place.translate(vec2(0.0, d + 2.0)), "%", exo(15.0, 700), color);
                text_right(&p, Rect::from_min_max(place.min, pos2(x, place.max.y)).translate(vec2(0.0, d)), &((shown * 100.0 + 0.001) as i32).to_string(), exo(20.0, 700), color);
            }

            // The bar
            let track = at(o.x + LEFT, o.y + 229.0, WIDE, 7.0);
            bar(&p, track, shown, broken);
            for i in 1..=4 {
                let q = pos2(o.x + LEFT + WIDE * i as f32 / 4.0, o.y + 232.5);
                let lit = at_ >= i;
                let t = motion::part(Id::new(("gem", i)), 0.8);
                let (s, turn) = if lit { (motion::keys(&[(0.0, 0.4), (0.12, 1.1), (0.25, 1.65), (0.4, 1.7), (0.6, 1.15), (0.75, 0.96), (1.0, 1.0)], t), -135.0 + 180.0 * motion::bounce(t)) } else { (1.0, 45.0) };
                if lit && !c.plain { glow(&p, q, Vec2::splat(26.0 * s), rgba(0xff6da0b0)) }
                diamond(&p, q, 9.0 * s, turn, if lit { rgb(0xffe1ed) } else { rgb(0x685569) }, if lit { rgb(0xee73a3) } else { rgb(0x2a1422) })
            }

            // The star at its end
            let Some((spark, _)) = art("Spark") else { return };
            // In a plain theme the star of the app is one color.
            let tint = if c.plain && look(|l| l.art["Spark"].as_ref().is_some_and(|a| a.inside)) { c.pink } else { Color32::WHITE };
            if !broken {
                let q = pos2(o.x + LEFT + WIDE * shown, o.y + 232.5);
                let t = motion::cycle(1.0);
                let wave = 1.0 - (2.0 * t - 1.0).abs();
                let swell = motion::part(Id::new("load swell"), 0.6);
                let s = if swell < 1.0 { motion::keys(&[(0.0, 1.0), (0.1, 1.7), (0.2, 2.1), (0.3, 2.15), (0.45, 1.7), (0.6, 1.1), (0.75, 0.94), (1.0, 1.0)], swell) } else { 1.0 + 0.25 * wave * wave * (3.0 - 2.0 * wave) };
                if !c.plain { glow(&p, q, Vec2::splat(46.0 * s), rgba(0xff6da090)) }
                turned(&p, q, Vec2::splat(28.0 * s), spark, WHOLE, std::f32::consts::TAU * motion::cycle(1.8), tint)
            }
            for (x, start) in &sparks {
                let q = pos2(o.x + x, o.y + 232.0);
                let t = ((now - start) / 0.65) as f32;
                let s = motion::keys(&[(0.0, 0.2), (0.46, 1.0), (1.0, 1.3)], t);
                turned(&p, q, Vec2::splat(50.0 * s), spark, WHOLE, motion::keys(&[(0.0, -180.0), (0.46, 0.0), (1.0, 180.0)], t).to_radians(), fade(tint, ((1.0 - t) / 0.54).min(1.0)));
                let e = motion::out(((now - start) / 0.6) as f32);
                if e < 1.0 { for i in 0..6 { let a = std::f32::consts::TAU * i as f32 / 6.0 + 0.4; turned(&p, q + vec2(a.cos() * 36.0, a.sin() * 26.0) * e, Vec2::splat(14.0 * (1.0 - 0.8 * e)), spark, WHOLE, std::f32::consts::PI * e, fade(tint, 1.0 - e)) } }
            }
            if broken {
                let b = Btn::new("Try again", "").pink();
                let w = b.width(ui);
                again = b.show(ui, at(r.right() - 20.0 - w, r.top() + 14.0, w, 38.0), Id::new("load again"))
            }
        }));
        for act in due { act(self) }
        if again { self.start() }
    }
}

fn diamond(p: &Painter, center: egui::Pos2, size: f32, degrees: f32, color: Color32, edge: Color32) {
    let turn = egui::emath::Rot2::from_angle(degrees.to_radians());
    let corners = |half: f32| [vec2(-half, -half), vec2(half, -half), vec2(half, half), vec2(-half, half)].into_iter().map(|v| center + turn * v).collect::<Vec<_>>();
    p.add(Shape::convex_polygon(corners(size / 2.0), edge, egui::Stroke::NONE));
    p.add(Shape::convex_polygon(corners(size / 2.0 - 1.5), color, egui::Stroke::NONE));
}

/// The pink line that fills, with stripes that run.
pub fn bar(p: &Painter, track: Rect, shown: f32, broken: bool) {
    gradient(p, track, 3.5, 180.0, &[(0.0, rgb(0x2c202c)), (1.0, rgb(0x463544))]);
    let fill = Rect::from_min_size(track.min, vec2(track.width() * shown, 7.0));
    if fill.width() > 0.5 {
        let round = 3.5f32.min(fill.width() / 2.0);
        if broken { p.rect_filled(fill, round, raw(0xa24a5a)); } else {
            shadow(p, fill, round, 0.0, 11.0, rgba(0xff4483b0));
            let stop = |x: f32| (x / shown.max(0.01)).min(20.0);
            gradient(p, fill, round, 90.0, &[(0.0, rgb(0xec4e8d)), (stop(0.6), rgb(0xff8db7)), (stop(1.0), rgb(0xffe1ee))]);
            let q = p.with_clip_rect(fill.intersect(p.clip_rect()));
            let run = motion::cycle(0.83) * 44.0;
            let mut x = fill.left() - 44.0 + run;
            while x < fill.right() {
                for d in [0.0, 22.0] { let a = x + d; q.add(Shape::convex_polygon(vec![pos2(a + 3.3, fill.top()), pos2(a + 11.0, fill.top()), pos2(a + 7.7, fill.bottom()), pos2(a, fill.bottom())], rgba(0xffffff47), egui::Stroke::NONE)); }
                x += 44.0
            }
        }
    }
}
