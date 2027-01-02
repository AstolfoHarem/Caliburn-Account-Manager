//! The window that installs the app, and the one that removes it.
use super::{accounts::logo, kit::*, layers::{Col, banner, stripe}, loading::bar, motion, paint::{self, *}, sound, window::Window};
use crate::core::{Fail, Out, clips, packs, program::TITLE, setup::{self, Package, Places, Wish}, shell};
use egui::{Color32, Id, Key, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use std::{path::PathBuf, sync::mpsc};
use windows::Win32::Foundation::HWND;

const LICENSE: &str = include_str!("../../LICENSE");
const SIZE: Vec2 = vec2(664.0, 474.0);
const PAD: f32 = 26.0;

/// What this window does. `Remove` also says whether the app opens again when it stays.
#[derive(Clone)]
pub enum Job { Install(Package), Remove(PathBuf, bool) }

/// How it is opened. Tests stay outside the screen, use other places and click by themselves.
pub struct Start { pub job: Job, pub places: Places, pub folder: Option<PathBuf>, pub away: Option<(i32, i32)>, pub shots: Vec<(f64, String)>, pub steps: Vec<(f64, String)>, pub sounds: bool }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page { License, Folder, Remove, Work, Done }

enum News { Art(&'static str, egui::ColorImage), Step(f32), Picked(PathBuf), Ready(Result<bool, String>) }

struct Setup {
    job: Job, places: Places, window: Window, page: Page, way: f32,
    accepted: bool, folder: String, menu: bool, desktop: bool, update: bool, everything: bool,
    /// The clip recorder, when this installer has it. And the clips that can be deleted, as "12 · 340 MB".
    clipping: Option<bool>, clips: bool, saved: String,
    goal: f32, shown: f32, last: f64, result: Option<Result<bool, String>>, error: String, kept: bool, picking: bool,
    tx: mpsc::Sender<News>, rx: mpsc::Receiver<News>, ctx: egui::Context,
    leaving: bool, close_at: f64, open_app: bool, shots: Vec<(f64, String)>, steps: Vec<(f64, String)>,
}

pub fn title_of(job: &Job) -> String { match job { Job::Install(_) => format!("{TITLE} Setup"), Job::Remove(..) => format!("Uninstall {TITLE}") } }

pub fn run(start: Start) -> eframe::Result {
    let ([x, y, w, h], dpi) = Window::start(1.0);
    let middle = [(x + w / 2) as f32 / dpi - SIZE.x / 2.0, (y + h / 2) as f32 / dpi - SIZE.y / 2.0];
    let place = start.away.map_or(middle, |(x, y)| [x as f32 / dpi, y as f32 / dpi]);
    let icon = super::themes::icon(packs::FIRST);
    let title = title_of(&start.job);
    let mut viewport = egui::ViewportBuilder::default().with_title(&title).with_transparent(true).with_decorations(false).with_has_shadow(false).with_resizable(false).with_maximize_button(false).with_drag_and_drop(false).with_icon(icon).with_inner_size(SIZE).with_position(place);
    if start.away.is_some() { viewport = viewport.with_taskbar(false).with_active(false) }
    let mut options = eframe::NativeOptions { viewport, persist_window: false, ..Default::default() };
    // `screen::pace` waits for the screen.
    options.glow_options.vsync = false;

    eframe::run_native(&title.clone(), options, Box::new(move |cc| {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let handle = match cc.window_handle()?.as_raw() { RawWindowHandle::Win32(h) => HWND(h.hwnd.get() as _), _ => return Err("no window".into()) };
        super::lang::choose("");
        paint::install(&cc.egui_ctx);
        super::closed::watch(&cc.egui_ctx);
        shell::set_owner(handle.0 as isize);
        sound::volume(if start.sounds { 50.0 } else { 0.0 });
        let (tx, rx) = mpsc::channel();
        for (name, bytes) in packs::ART.into_iter().filter(|a| ["Spark", "Banner-Light", "Chibi", "Background-Light"].contains(&a.0)) {
            let (tx, ctx) = (tx.clone(), cc.egui_ctx.clone());
            std::thread::spawn(move || { if let Some(p) = paint::decode(bytes, 1400) { tx.send(News::Art(name, p)).ok(); ctx.request_repaint() } });
        }
        let mut window = Window::new(handle);
        window.away = start.away;
        if start.away.is_some() { unsafe { use windows::Win32::UI::WindowsAndMessaging::*; SetWindowLongPtrW(handle, GWL_EXSTYLE, GetWindowLongPtrW(handle, GWL_EXSTYLE) | WS_EX_NOACTIVATE.0 as isize); } }

        // Installing again keeps what was chosen the last time.
        let before = setup::installed(&start.places);
        let link = |folder: &PathBuf| before.is_none() || folder.join(format!("{TITLE}.lnk")).is_file();
        let folder = match &start.job { Job::Remove(folder, _) => folder.clone(), Job::Install(_) => start.folder.unwrap_or_else(|| setup::usual_folder(&start.places)) };
        let (menu, desktop) = (link(&start.places.menu), link(&start.places.desktop));
        let clipping = match &start.job { Job::Install(package) => package.clipping().then(|| setup::has_clipping(&folder)), _ => None };
        let clips = match &start.job { Job::Remove(..) => clips::made(&start.places.clips, &folder.join("Clips.json")), _ => vec![] };
        let saved = if clips.is_empty() { String::new() } else { format!("{} · {}", clips.len(), super::app::size(clips.iter().map(|clip| clip.1).sum::<u64>().div_ceil(1 << 20) as i64)) };
        motion::start(Id::new("setup in"));
        sound::play("open", 1.0);
        Ok(Box::new(Setup {
            page: if matches!(start.job, Job::Install(_)) { Page::License } else { Page::Remove }, job: start.job, places: start.places, window, way: 1.0,
            accepted: false, folder: folder.to_string_lossy().into_owned(), menu, desktop, update: before.is_some(), everything: false, clipping, clips: false, saved,
            goal: 0.0, shown: 0.0, last: 0.0, result: None, error: String::new(), kept: false, picking: false,
            tx, rx, ctx: cc.egui_ctx.clone(), leaving: false, close_at: 0.0, open_app: false, shots: start.shots, steps: start.steps,
        }))
    }))
}

impl Setup {
    fn go(&mut self, page: Page) {
        self.way = if page as u8 >= self.page as u8 { 1.0 } else { -1.0 };
        self.page = page;
        motion::start(Id::new("page"));
        motion::start(Id::new(("page", page as u8)));
        sound::play("slide", 1.0);
    }
    fn fail(&mut self, error: String) { self.error = error; motion::start(Id::new("shake")); sound::play("bad", 1.0) }
    fn leave(&mut self) {
        if self.leaving || self.page == Page::Work { return }
        self.leaving = true;
        if self.page == Page::Remove && matches!(self.job, Job::Remove(_, true)) { self.open_app = true }
        self.close_at = motion::now() + 0.2;
        motion::start(Id::new("setup out"));
        sound::play("close", 1.0);
        self.ctx.request_repaint_after_secs(0.21);
    }

    /// Does the work on another thread.
    fn work(&mut self, act: impl FnOnce(&dyn Fn(f32)) -> Out<bool> + Send + 'static) {
        self.error.clear();
        (self.goal, self.shown, self.last, self.result) = (0.0, 0.0, motion::now(), None);
        self.go(Page::Work);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let step = { let (tx, ctx) = (tx.clone(), ctx.clone()); move |share| { tx.send(News::Step(share)).ok(); ctx.request_repaint() } };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| act(&step))).unwrap_or_else(|_| Err(Fail::Error("Something went wrong".into())));
            tx.send(News::Ready(result.map_err(|error| error.to_string()))).ok();
            ctx.request_repaint()
        });
    }
    fn install(&mut self) {
        let Job::Install(package) = self.job.clone() else { return };
        match setup::check_folder(&self.folder) {
            Err(error) => self.fail(error.to_string()),
            Ok(folder) => {
                self.folder = folder.to_string_lossy().into_owned();
                let (wish, places) = (Wish { folder, menu: self.menu, desktop: self.desktop, clipping: self.clipping == Some(true) }, self.places.clone());
                self.work(move |step| setup::install(&package, &wish, &places, step).map(|_| true))
            }
        }
    }
    fn remove(&mut self) {
        let Job::Remove(folder, _) = self.job.clone() else { return };
        let (everything, clips, places) = (self.everything, self.clips, self.places.clone());
        self.work(move |step| setup::remove(&folder, everything, clips, &places, step))
    }
    fn browse(&mut self) {
        if self.picking { return }
        self.picking = true;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || { tx.send(News::Picked(shell::pick_folder("Install into").unwrap_or_default())).ok(); ctx.request_repaint() });
    }

    fn receive(&mut self) {
        while let Ok(news) = self.rx.try_recv() {
            match news {
                News::Art(name, picture) => { let texture = paint::upload(&self.ctx, name, picture); paint::look(|l| l.art.insert(name, Some(Art { texture, place: [None; 3], inside: true, source: String::new() }))); }
                News::Step(share) => self.goal = self.goal.max(share),
                News::Picked(folder) => { self.picking = false; if !folder.as_os_str().is_empty() { self.folder = setup::own_folder(&folder).to_string_lossy().into_owned(); self.error.clear() } }
                News::Ready(result) => self.result = Some(result),
            }
        }
        if self.page != Page::Work { return }
        match &self.result {
            Some(Err(error)) => { let error = error.clone(); self.result = None; self.go(if matches!(self.job, Job::Install(_)) { Page::Folder } else { Page::Remove }); self.fail(error) }
            // The bar gets to the end first.
            Some(Ok(gone)) if self.shown >= 1.0 => { self.kept = !gone; self.result = None; self.go(Page::Done); motion::start(Id::new("burst")); sound::play("ok", 1.0); sound::play_in("sparkle", 1.3, 0.12) }
            _ => {}
        }
    }

    // Drawing

    fn draw(&mut self, ui: &mut Ui, r: Rect) {
        let c = pal();
        let p = ui.painter().clone();
        shadow(&p, r, 22.0, 6.0, 14.0, rgba(0x05040790));
        p.rect_filled(r, 22.0, c.shell);
        if let Some((t, size)) = art("Background-Light") { cover(&p, r, 22.0, t, size, Color32::from_white_alpha(150)) }
        gradient(&p, r, 22.0, 170.0, &[(0.0, fade(c.lib_a, 0.92)), (1.0, fade(c.lib_a, 0.72))]);

        let band = Rect::from_min_size(r.min, vec2(r.width(), 122.0));
        let resp = ui.interact(band, Id::new("setup header"), Sense::click_and_drag());
        if resp.drag_started_by(egui::PointerButton::Primary) { self.ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag) }
        let top = p.with_clip_rect(band.intersect(p.clip_rect()));
        let tall = Rect::from_min_size(band.min, vec2(band.width(), band.height() + 40.0));
        gradient(&top, tall, 22.0, 105.0, &[(0.0, c.light), (0.51, c.light), (1.0, c.band_end)]);
        let slide = motion::part(Id::new("setup in"), 0.9);
        let mut art_p = top.clone();
        art_p.multiply_opacity((slide * 2.0).min(1.0));
        banner(&art_p, band.expand2(vec2(0.0, 3.0)).translate(vec2(60.0 * (1.0 - motion::settle(slide)), 0.0)), tall, 1.06, 20.0, 0.5, [0.34, 0.6], [110.0, 20.0], 22.0);
        stripe(&top, band);
        let come = motion::part(Id::new("setup in"), 0.8);
        let mut name_p = top.clone();
        name_p.multiply_opacity((come * 3.0).min(1.0));
        logo(ui, &name_p, pos2(band.left() + 30.0 - 50.0 * (1.0 - motion::bounce(come)), band.top() + 17.0), 46.0, 5.0);
        if self.page != Page::Work && Ic::new("x", "Close").dark().mute().show(ui, at(band.right() - 46.0, band.top() + 13.0, 32.0, 32.0), Id::new("setup close")) { self.leave() }

        let foot = Rect::from_min_max(pos2(r.left(), r.bottom() - 66.0), r.max);
        let low = p.with_clip_rect(foot.intersect(p.clip_rect()));
        low.rect_filled(Rect::from_min_max(pos2(foot.left(), foot.top() - 30.0), foot.max), 22.0, rgb(0x140c17));
        p.hline(foot.x_range(), foot.top(), (1.0, c.edge));
        border(&p, r, 22.0, 1.0, rgba(0xffb8d476));

        // The page slides in from the side it comes from.
        let t = motion::part(Id::new("page"), 0.5);
        let shift = 46.0 * self.way * (1.0 - motion::settle(t));
        let shake = motion::keys(&[(0.0, 0.0), (0.2, -9.0), (0.4, 7.0), (0.6, -5.0), (0.8, 3.0), (1.0, 0.0)], motion::part(Id::new("shake"), 0.42));
        let body = Rect::from_min_max(pos2(r.left() + PAD, band.bottom()), pos2(r.right() - PAD, foot.top()));
        let mut child = ui.new_child(UiBuilder::new().max_rect(r).id_salt(("setup page", self.page as u8)));
        child.set_clip_rect(Rect::from_min_max(pos2(r.left(), band.bottom()), r.max).intersect(ui.clip_rect()));
        faded(&mut child, (t / 0.35).min(1.0), |ui| moved(ui, body.center(), 1.0, vec2(shift + shake, 0.0), |ui| match self.page {
            Page::License => self.draw_license(ui, body),
            Page::Folder => self.draw_folder(ui, body),
            Page::Remove => self.draw_remove(ui, body),
            Page::Work => self.draw_work(ui, body),
            Page::Done => self.draw_done(ui, body),
        }));
        self.draw_buttons(ui, foot);
    }

    /// Returns where the text ends.
    fn head(&self, ui: &Ui, body: Rect, text: &str, small: &str) -> f32 {
        let c = pal();
        let r = at(body.left(), body.top() + 15.0, body.width(), 24.0);
        text_right(ui.painter(), r, small, outfit(13.0, 540), c.dim);
        text_in(ui.painter(), r, text, outfit(17.0, 670), c.text)
    }
    fn draw_error(&self, ui: &Ui, body: Rect) {
        self.error_at(ui, at(body.left(), body.bottom() - 30.0, body.width(), 20.0))
    }
    fn error_at(&self, ui: &Ui, r: Rect) {
        if self.error.is_empty() { return }
        mark(ui.painter(), pos2(r.left() + 8.0, r.center().y), "alert", 16.0, raw(0xff91ad));
        text_in(ui.painter(), Rect::from_min_max(pos2(r.left() + 23.0, r.top()), r.max), &self.error, outfit(13.5, 540), raw(0xff91ad));
    }

    fn draw_license(&mut self, ui: &mut Ui, body: Rect) {
        let c = pal();
        self.head(ui, body, "License", "GNU GPL v3.0");
        let box_ = Rect::from_min_max(pos2(body.left(), body.top() + 48.0), pos2(body.right(), body.bottom() - 14.0));
        ui.painter().rect_filled(box_, 12.0, c.field);
        Col::scroll(ui, box_.shrink(1.0), Id::new("license"), vec2(16.0, 12.0), 0.0, |col| {
            let h = text_block(col.ui.painter(), pos2(col.x, col.y), 900.0, LICENSE, code(11.0), c.dim);
            col.y += h
        });
        border(ui.painter(), box_, 12.0, 1.0, c.edge);
    }

    fn draw_folder(&mut self, ui: &mut Ui, body: Rect) {
        let c = pal();
        let Job::Install(package) = &self.job else { return };
        let small = format!("{} MB", package.size().div_ceil(1 << 20));
        // An error takes the place of the size, because the rest of the page is full.
        let name = self.head(ui, body, "Folder", if self.error.is_empty() { &small } else { "" });
        self.error_at(ui, Rect::from_min_max(pos2(name + 16.0, body.top() + 17.0), pos2(body.right(), body.top() + 37.0)));
        let browse = Btn::new("Browse", "folder").busy(self.picking);
        let w = browse.width(ui);
        let y = body.top() + 48.0;
        let typed = Text::new("").radius(11.0).max(240).show(ui, at(body.left(), y, body.width() - w - 9.0, 40.0), Id::new("setup folder"), &mut self.folder);
        if typed.changed { self.error.clear() }
        if browse.show(ui, at(body.right() - w, y, w, 40.0), Id::new("setup browse")) { self.browse() }
        if typed.enter { self.install() }

        let (high, step) = if self.clipping.is_some() { (35.0, 40.0) } else { (40.0, 46.0) };
        let mut y = body.top() + if self.clipping.is_some() { 100.0 } else { 102.0 };
        for (i, (text, icon, on)) in [("Start menu shortcut", "list", self.menu), ("Desktop shortcut", "image", self.desktop)].into_iter().enumerate() {
            if self.switch(ui, at(body.left(), y, body.width(), high), text, "", icon, on, c.pink) { if i == 0 { self.menu = !on } else { self.desktop = !on } }
            y += step
        }
        if let Some(on) = self.clipping {
            let name = text_in(ui.painter(), at(body.left() + 2.0, y + 1.0, body.width(), 18.0), "Add Ons", outfit(13.0, 600), c.dim);
            ui.painter().hline(name + 10.0..=body.right(), y + 10.0, egui::Stroke::new(1.0, c.edge));
            if self.switch(ui, at(body.left(), y + 23.0, body.width(), high), "Clipping", "", "video", on, c.pink) { self.clipping = Some(!on) }
        }
    }
    /// A line with a switch. The whole line can be clicked. `note` stands next to the switch.
    #[allow(clippy::too_many_arguments)]
    fn switch(&self, ui: &mut Ui, r: Rect, text: &str, note: &str, icon: &'static str, on: bool, tone: Color32) -> bool {
        let c = pal();
        let id = Id::new(("setup switch", text));
        let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        hot(&resp);
        let was = motion::on(id.with("was"), resp.hovered());
        let p = ui.painter();
        blend(p, r, 11.0, 112.0, c.btn_a, c.btn_b);
        border(p, r, 11.0, 1.0, mix(c.edge, rgba(0xff9dc290), was));
        mark(p, pos2(r.left() + 21.0, r.center().y), icon, 17.0, tone);
        text_in(p, Rect::from_min_max(pos2(r.left() + 40.0, r.top()), r.max), text, outfit(14.0, 590), c.btn_text);
        text_right(p, Rect::from_min_max(r.min, pos2(r.right() - 60.0, r.bottom())), note, outfit(13.0, 500), c.dim);
        let clicked = resp.clicked();
        if clicked { sound::play("switch", if on { 0.88 } else { 1.12 }) }
        toggle(ui, pos2(r.right() - 29.0, r.center().y), id.with("knob"), on) || clicked
    }

    fn draw_remove(&mut self, ui: &mut Ui, body: Rect) {
        let c = pal();
        self.head(ui, body, "Uninstall the app?", "");
        let p = ui.painter().clone();
        text_in(&p, at(body.left(), body.top() + 42.0, body.width(), 20.0), &self.folder, outfit(13.5, 500), c.dim);
        let red = raw(0xff91ad);
        let tone = |on: bool| if on { red } else { c.pink };
        let on = self.everything;
        if self.switch(ui, at(body.left(), body.top() + 80.0, body.width(), 40.0), "Delete accounts and settings too", "", "trash", on, tone(on)) { self.everything = !on }
        let (on, some, saved) = (self.clips, !self.saved.is_empty(), self.saved.clone());
        if some && self.switch(ui, at(body.left(), body.top() + 126.0, body.width(), 40.0), "Delete clips too", &saved, "video", on, tone(on)) { self.clips = !on }
        let (text, color) = match (self.everything, self.clips) {
            (true, true) => ("Accounts, settings, game storage and clips are deleted. This cannot be undone.", red),
            (true, false) => ("Saved accounts, settings and game storage are deleted. This cannot be undone.", red),
            (false, true) => ("Your clips are deleted. This cannot be undone.", red),
            _ => ("Your accounts and settings stay in this folder.", c.dim),
        };
        text_in(&p, at(body.left() + 2.0, body.top() + if some { 176.0 } else { 130.0 }, body.width(), 20.0), text, outfit(13.5, 500), color);
        self.draw_error(ui, body)
    }

    fn draw_work(&mut self, ui: &mut Ui, body: Rect) {
        motion::keep();
        let c = pal();
        let now = motion::now();
        let time = (now - self.last).clamp(0.0, 0.1) as f32;
        self.last = now;
        if self.shown < self.goal { self.shown = (self.shown + time * (0.4 + self.goal - self.shown)).min(self.goal) }
        let p = ui.painter().clone();

        let track = at(body.left(), body.bottom() - 34.0, body.width(), 7.0);
        text_in(&p, at(track.left(), track.top() - 30.0, 300.0, 22.0), if matches!(self.job, Job::Install(_)) { "Installing" } else { "Uninstalling" }, outfit(16.0, 620), c.text);
        text_right(&p, at(track.right() - 90.0, track.top() - 30.0, 90.0, 22.0), &format!("{}%", (self.shown * 100.0 + 0.001) as i32), exo(18.0, 700), rgb(0xffb4ce));
        bar(&p, track, self.shown, false);
        // Two small hops, then a breath. The hands rest on the bar.
        let t = motion::cycle(1.3);
        let hop = motion::keys(&[(0.0, 0.0), (0.16, 1.0), (0.32, 0.0), (0.46, 0.55), (0.6, 0.0), (1.0, 0.0)], t);
        let flat = motion::keys(&[(0.0, 0.08), (0.08, -0.05), (0.32, 0.09), (0.42, 0.0), (0.6, 0.06), (0.74, 0.0), (0.92, 0.0), (1.0, 0.08)], t);
        self.chibi(ui, pos2(body.center().x, track.top() + 21.0 - 16.0 * hop), 122.0, 1.0 + flat, 1.0 - flat);
        if let Some((spark, _)) = art("Spark") {
            let q = pos2(track.left() + track.width() * self.shown, track.center().y);
            glow(&p, q, Vec2::splat(48.0), rgba(0xff6da090));
            turned(&p, q, Vec2::splat(30.0), spark, WHOLE, std::f32::consts::TAU * motion::cycle(1.8), Color32::WHITE)
        }
    }

    /// Stands on `feet`.
    fn chibi(&self, ui: &Ui, feet: egui::Pos2, tall: f32, wide: f32, high: f32) {
        let Some((t, size)) = art("Chibi") else { return };
        let (w, h) = (tall * size.x / size.y * wide, tall * high);
        turned(ui.painter(), pos2(feet.x, feet.y - h / 2.0), vec2(w, h), t, WHOLE, 0.0, Color32::WHITE)
    }

    fn draw_done(&mut self, ui: &mut Ui, body: Rect) {
        let c = pal();
        let id = Id::new(("page", Page::Done as u8));
        let s = motion::bounce(motion::part(id, 0.9));
        let feet = pos2(body.center().x, body.top() + 138.0);
        self.chibi(ui, feet, 122.0, 0.4 + 0.6 * s, (0.4 + 0.6 * s) * (1.0 + 0.015 * motion::drift(ui.ctx(), 2.6, 0.0, 0.08)));
        let p = ui.painter().clone();
        let t = motion::part(Id::new("burst"), 0.9);
        if t < 1.0 && let Some((spark, _)) = art("Spark") {
            let e = motion::out(t);
            for i in 0..10 {
                let a = std::f32::consts::TAU * i as f32 / 10.0 + 0.3;
                turned(&p, feet - vec2(0.0, 62.0) + vec2(a.cos() * 150.0, a.sin() * 78.0) * e, Vec2::splat(if i % 2 == 0 { 24.0 } else { 15.0 } * (1.0 - 0.7 * t)), spark, WHOLE, std::f32::consts::PI * e, fade(Color32::WHITE, (1.0 - t) / 0.5))
            }
        }
        let install = matches!(self.job, Job::Install(_));
        text_mid(&p, at(body.left(), body.top() + 148.0, body.width(), 28.0), if !install { "Uninstalled" } else if self.update { "Updated" } else { "Installed" }, outfit(21.0, 670), c.text);
        let small = if install { self.folder.clone() } else if self.kept && self.everything { format!("Some files are left in {}", self.folder) } else if self.kept { format!("Your accounts are still in {}", self.folder) } else { String::new() };
        text_mid(&p, at(body.left(), body.top() + 176.0, body.width(), 20.0), &small, outfit(13.5, 500), c.dim);
    }

    fn draw_buttons(&mut self, ui: &mut Ui, foot: Rect) {
        let enter = ui.input(|i| i.key_pressed(Key::Enter)) && ui.memory(|m| m.focused()).is_none() && !self.leaving;
        let y = foot.top() + 13.0;
        let mut x = foot.right() - 20.0;
        // From right to left. Returns whether it was clicked.
        let mut button = |ui: &mut Ui, b: Btn, name: &str| { let w = b.width(ui).max(94.0); x -= w; let hit = b.show(ui, at(x, y, w, 40.0), Id::new(("setup button", name))); x -= 9.0; hit };
        match self.page {
            Page::License => {
                let mut on = self.accepted;
                scope(ui, pos2(foot.left() + PAD - 3.0, y), 40.0, Id::new("accept"), &mut on, "I accept the license", 14.0);
                self.accepted = on;
                if button(ui, Btn::new("Next", "right").pink().off(!on), "next") || enter && on { self.go(Page::Folder) }
            }
            Page::Folder => {
                if button(ui, Btn::new(if self.update { "Update" } else { "Install" }, "drop").pink(), "install") || enter { self.install() }
                if button(ui, Btn::new("Back", ""), "back") { self.error.clear(); self.go(Page::License) }
            }
            Page::Remove => {
                if button(ui, Btn::new("Uninstall", "trash").danger(), "remove") { self.remove() }
                if button(ui, Btn::new("Cancel", ""), "cancel") { self.leave() }
            }
            Page::Work => {}
            Page::Done => {
                if matches!(self.job, Job::Install(_)) {
                    if button(ui, Btn::new("Open", "play").pink(), "open") || enter { self.open_app = true; self.leave() }
                    if button(ui, Btn::new("Close", "").mute(), "close") { self.leave() }
                } else if button(ui, Btn::new("Close", "").pink().mute(), "close") || enter { self.leave() }
            }
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) { self.leave() }
    }
}

impl eframe::App for Setup {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] { [0.0; 4] }
    fn persist_egui_memory(&self) -> bool { false }
    #[cfg(any(debug_assertions, feature = "checks"))]
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) { if self.window.away.is_some() { super::demo::play(&mut self.steps, &self.window, ctx, input); } }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if !self.open_app { return }
        let folder = PathBuf::from(&self.folder);
        let program = shell::Program { file: folder.join(setup::PROGRAM).to_string_lossy().into(), arguments: String::new(), shell: true, folder: Some(folder) };
        if let Err(error) = shell::start(&program) { crate::say_problem(&error.to_string()) }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let waited = super::screen::pace(self.window.handle, motion::calm());
        let ctx = self.ctx.clone();
        motion::begin(&ctx, false, self.window.minimized(), waited);
        super::kit::begin(&ctx);
        super::paint::more_fonts(&ctx);
        self.receive();
        // Windows asked to close it, for example from the taskbar.
        if ctx.input(|i| i.viewport().close_requested()) && !(self.leaving && motion::now() >= self.close_at) { ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose); self.leave() }

        let r = ctx.content_rect().shrink(16.0);
        let (scale, alpha) = if self.leaving { let t = motion::part(Id::new("setup out"), 0.19); (1.0 - 0.1 * t * t, 1.0 - t * t) } else { let t = motion::part(Id::new("setup in"), 0.6); (0.86 + 0.14 * motion::settle(t), (t / 0.3).min(1.0)) };
        faded(ui, alpha, |ui| moved(ui, r.center(), scale, Vec2::ZERO, |ui| self.draw(ui, r)));
        if self.leaving && motion::now() >= self.close_at { ctx.send_viewport_cmd(egui::ViewportCommand::Close) }

        super::closed::paint(&ctx, self.window.handle);
        let now = motion::now();
        while let Some(i) = self.shots.iter().position(|s| s.0 <= now) { let (_, path) = self.shots.remove(i); super::gallery::shoot(&ctx, path, false) }
        #[cfg(any(debug_assertions, feature = "checks"))]
        if let Some(next) = self.steps.iter().map(|s| s.0).chain(self.shots.iter().map(|s| s.0)).min_by(f64::total_cmp) { motion::wake(&ctx, next - ctx.input(|i| i.time)) }
        motion::end(&ctx);
    }
}

/// Opens the window. A second one shows the first.
pub fn open(job: Job) -> Out {
    let Some(_alone) = crate::core::program::alone("CaliburnSetup", &title_of(&job)) else { return Ok(()) };
    run(Start { job, places: Places::real(), folder: None, away: None, shots: vec![], steps: vec![], sounds: true }).map_err(|error| Fail::Error(error.to_string()))
}
