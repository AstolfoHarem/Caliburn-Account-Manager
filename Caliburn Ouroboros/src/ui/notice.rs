//! The cards on the screen: whether the settings count for a Roblox that was opened without this app, and news about clips.
//! The app is mostly minimized or behind the game then, so a card has a window and a thread of its own. It never takes the focus, and without anything to show neither of them exists.
use super::{app::{App, Msg, flag, int, list, text}, kit::{self, Btn}, lang::{self, own, tr}, layers::notice_back, motion, paint::{self, *}, raster::{self, Canvas}, sound, themes, tones::{self, Tones}};
use crate::core::{log, tools::lock};
use egui::{Color32, Id, Rect, Vec2, pos2, vec2};
use serde_json::{Value, json};
use std::{cell::{Cell, RefCell}, sync::{Arc, Mutex, Once}, time::{Duration, Instant}};
use windows::{Win32::{Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW, UI::{HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI}, Input::KeyboardAndMouse::{ReleaseCapture, SetCapture}, WindowsAndMessaging::*}}, core::w};
#[cfg(not(any(debug_assertions, feature = "checks")))]
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};

/// Without an answer the card leaves after this many seconds, and the window stays as it is.
const PATIENCE: f32 = if cfg!(test) { 6.0 } else { 30.0 };
/// The room for the card in points. What it does not fill is not there for the mouse either. News go above a question.
const ROOMS: [Vec2; 2] = [vec2(470.0, 200.0), vec2(470.0, 340.0)];
/// Questions and news each have a line of their own, so a question does not hold up the news.
const ASK: usize = 0;
const TELL: usize = 1;
const FACE: f32 = 50.0;

#[derive(Clone, PartialEq, Debug)]
pub enum About { Settings, /** A game is being recorded */ On, /** A clip, with its file */ Saved(String), /** Nothing was recorded yet */ Empty, Lost }
impl About {
    fn patience(&self) -> f32 { match self { About::Settings => PATIENCE, About::Saved(_) => 8.0, _ => 5.0 } }
    fn title(&self) -> &'static str { match self { About::Settings => "Apply Caliburn settings?", About::On => "Clipping is on", About::Saved(_) => "Clip saved", About::Empty => "Nothing to clip yet", About::Lost => "The clip was not saved" } }
    fn sound(&self) -> &'static str { match self { About::Saved(_) => "ok", About::Lost => "bad", _ => "info" } }
}
/// What one card is about. `window` tells them apart.
#[derive(Clone, PartialEq, Debug)]
pub struct Question { pub window: i64, pub about: About, pub name: String, /** The window itself, for its screen */ pub at: isize }
/// The app as it looks right now.
#[derive(Clone)]
pub struct Look { pub pal: Pal, pub tones: Tones, pub pack: Value, pub language: String, pub sounds: f32, pub still: bool, pub scale: f32, pub text: f32, pub hide: bool, pub away: Option<(i32, i32)> }
/// The window, and yes, no or no answer.
type Answer = Arc<dyn Fn(&Question, Option<bool>) + Send + Sync>;

/// `done` = answered here, while the list from before still has them.
struct Shared { questions: Vec<Question>, done: Vec<i64>, running: bool }
static SHARED: [Mutex<Shared>; 2] = [const { Mutex::new(Shared { questions: vec![], done: vec![], running: false }) }; 2];
/// The corner a question is in, and how high it is there.
static BELOW: Mutex<Option<(i32, i32, f32)>> = Mutex::new(None);

/// Asks these questions, one after the other. Ones that are not in the list anymore are taken back.
pub fn ask(questions: Vec<Question>, look: Look, answer: Answer) { show(ASK, questions, look, answer) }
/// Shows some news. The newest one takes the place of the one before.
pub fn tell(news: Question, look: Look, answer: Answer) { show(TELL, vec![news], look, answer) }
fn show(line: usize, questions: Vec<Question>, look: Look, answer: Answer) {
    let mut shared = lock(&SHARED[line]);
    shared.done.retain(|id| questions.iter().any(|question| question.window == *id));
    shared.questions = questions;
    if shared.running || next(&shared).is_none() { return }
    shared.running = true;
    std::thread::spawn(move || {
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(line, &look, &answer)));
        if line == ASK { *lock(&BELOW) = None }
        if !matches!(ended, Ok(Ok(()))) { lock(&SHARED[line]).running = false; log::warn("A card could not be shown") }
    });
}
fn next(shared: &Shared) -> Option<Question> { shared.questions.iter().find(|question| !shared.done.contains(&question.window)).cloned() }

impl App {
    pub fn outside_news(&mut self, data: Value) { self.outside = Some(data) }
    /// Shows new questions as soon as the names and colors are known. Also runs while the window is minimized.
    pub fn ask_outside(&mut self) {
        if !self.open && !self.pill || self.loading.is_some() { return }
        let Some(data) = self.outside.take() else { return };
        let questions = list(&data).iter().map(|v| {
            let account = self.account(&text(v, "id"));
            Question { window: int(v, "window"), about: About::Settings, name: account.map_or(if flag(v, "other") { "Other account".into() } else { "Roblox".into() }, |account| own(&self.name(&account))), at: int(v, "at") as isize }
        }).collect();
        let (tx, ctx) = (Mutex::new(self.tx.clone()), self.ctx.clone());
        ask(questions, self.card_look(), Arc::new(move |question, yes| { lock(&tx).send(Msg::Event("answered".into(), json!({ "window": question.window, "on": yes == Some(true), "ignored": yes.is_none() }))).ok(); ctx.request_repaint() }))
    }
    fn card_look(&self) -> Look {
        let scale = self.number("General", "WindowScale", 1.0).clamp(0.5, 3.0);
        Look {
            pal: self.look_to.0, tones: self.look_to.1, pack: self.pack.clone(), language: self.setting("Interface", "Language").to_owned(), sounds: self.number("Interface", "Sounds", 50.0),
            still: self.setting("Interface", "Animations").eq_ignore_ascii_case("false"), scale, text: if self.setting("General", "ScaleFonts").eq_ignore_ascii_case("false") { 1.0 / scale } else { 1.0 },
            hide: self.on("General", "HideCapture"), away: self.window.away,
        }
    }
    /// What the clip recorder has to say. Open plays the clip.
    pub fn clip_news(&mut self, v: &Value) {
        static COUNT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);
        let about = match text(v, "kind").as_str() { "on" => About::On, "saved" => About::Saved(text(v, "file")), "empty" => About::Empty, _ => About::Lost };
        let news = Question { window: COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed), about, name: own(&text(v, "game")), at: int(v, "at") as isize };
        let (tx, ctx) = (Mutex::new(self.tx.clone()), self.ctx.clone());
        tell(news, self.card_look(), Arc::new(move |news, yes| if let (About::Saved(file), Some(true)) = (&news.about, yes) { lock(&tx).send(Msg::Event("watch".into(), json!(file))).ok(); ctx.request_repaint() }))
    }
    pub fn answered(&mut self, data: &Value) { self.follow_settings(int(data, "window"), flag(data, "on"), flag(data, "ignored")) }
}

// The window

thread_local! {
    static EVENTS: RefCell<Vec<egui::Event>> = const { RefCell::new(vec![]) };
    /// Pixels per point, and whether the mouse is on something that can be clicked.
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    static HAND: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    use egui::{Event, Modifiers, PointerButton};
    let place = || pos2(l.0 as i16 as f32, (l.0 >> 16) as i16 as f32) / SCALE.get();
    let tell = |event| EVENTS.with_borrow_mut(|events| events.push(event));
    unsafe {
        match message {
            // The game keeps the keyboard.
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                tell(Event::PointerMoved(place()));
                // A check has no real mouse, so Windows would say at once that it left.
                #[cfg(not(any(debug_assertions, feature = "checks")))]
                { _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 }); }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP => {
                let pressed = message == WM_LBUTTONDOWN;
                tell(Event::PointerMoved(place()));
                tell(Event::PointerButton { pos: place(), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
                if pressed { SetCapture(window); } else { _ = ReleaseCapture() }
                return LRESULT(0);
            }
            // WM_MOUSELEAVE
            0x02A3 => { tell(Event::PointerGone); return LRESULT(0) }
            WM_SETCURSOR => { SetCursor(LoadCursorW(None, if HAND.get() { IDC_HAND } else { IDC_ARROW }).ok()); return LRESULT(1) }
            WM_CLOSE => return LRESULT(0),
            _ => {}
        }
        DefWindowProcW(window, message, w, l)
    }
}

/// The window and the picture Windows shows in it.
struct Glass { window: HWND, dc: HDC, bitmap: HBITMAP, bits: *mut [u8; 4], size: [usize; 2] }
impl Drop for Glass { fn drop(&mut self) { unsafe { self.let_go(); _ = DestroyWindow(self.window) } } }
impl Glass {
    fn new() -> windows::core::Result<Glass> {
        static CLASS: Once = Once::new();
        unsafe {
            let program = HINSTANCE(GetModuleHandleW(None)?.0);
            CLASS.call_once(|| { RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: program, lpszClassName: w!("CaliburnQuestion"), ..Default::default() }); });
            let window = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("CaliburnQuestion"), w!("Caliburn Account Manager"), WS_POPUP, 0, 0, 1, 1, None, None, Some(program), None)?;
            Ok(Glass { window, dc: HDC::default(), bitmap: HBITMAP::default(), bits: std::ptr::null_mut(), size: [0; 2] })
        }
    }
    unsafe fn let_go(&mut self) { unsafe { if !self.dc.is_invalid() { _ = DeleteDC(self.dc) } if !self.bitmap.is_invalid() { _ = DeleteObject(self.bitmap.into()); } } (self.dc, self.bitmap, self.bits, self.size) = (HDC::default(), HBITMAP::default(), std::ptr::null_mut(), [0; 2]) }
    /// Shows a finished picture at this place.
    fn show(&mut self, canvas: &Canvas, at: POINT) -> windows::core::Result<()> {
        let [w, h] = canvas.size;
        unsafe {
            if self.size != canvas.size {
                self.let_go();
                let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
                let mut bits = std::ptr::null_mut();
                self.dc = CreateCompatibleDC(None);
                self.bitmap = CreateDIBSection(Some(self.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
                SelectObject(self.dc, self.bitmap.into());
                (self.bits, self.size) = (bits as _, canvas.size);
            }
            std::ptr::copy_nonoverlapping(canvas.pixels.as_ptr(), self.bits, w * h);
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
            UpdateLayeredWindow(self.window, None, Some(&at), Some(&SIZE { cx: w as i32, cy: h as i32 }), Some(self.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA)?;
            if !IsWindowVisible(self.window).as_bool() { _ = ShowWindow(self.window, SW_SHOWNOACTIVATE) }
        }
        Ok(())
    }
}

/// The corner at the bottom right of the screen the game is on, how large the picture is there, and pixels per point.
fn corner(line: usize, question: &Question, look: &Look) -> (POINT, [usize; 2], f32) {
    unsafe {
        let screen = MonitorFromWindow(HWND(question.at as _), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        _ = GetMonitorInfoW(screen, &mut info);
        let (mut x, mut y) = (96, 96);
        _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        let scale = x as f32 / 96.0 * look.scale;
        let size = [(ROOMS[line].x * scale).ceil() as i32, (ROOMS[line].y * scale).ceil() as i32];
        let at = look.away.map_or(POINT { x: info.rcWork.right - size[0], y: info.rcWork.bottom - size[1] }, |(x, y)| POINT { x, y: y + ((ROOMS[ASK].y - ROOMS[line].y) * scale) as i32 });
        (at, size.map(|size| size as usize), scale)
    }
}

/// The question that is shown now.
struct Shown { question: Question, left: f32, leaving: bool }

fn run(line: usize, look: &Look, answer: &Answer) -> windows::core::Result<()> {
    let ctx = egui::Context::default();
    lang::choose(&look.language);
    tones::choose(look.tones, look.tones, 1.0);
    paint::install(&ctx);
    paint::text_size(look.text);
    paint::look(|l| l.pal = look.pal);
    sound::volume(look.sounds);

    let mut glass = Glass::new()?;
    if look.hide { unsafe { _ = SetWindowDisplayAffinity(glass.window, WDA_EXCLUDEFROMCAPTURE) } }
    let (mut canvas, mut shown, mut before, mut place) = (Canvas::default(), None::<Shown>, Instant::now(), None);
    let (begin, mut face, mut new) = (Instant::now(), false, true);

    loop {
        let started = Instant::now();
        unsafe { let mut message = MSG::default(); while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&message); } }

        {
            let mut shared = lock(&SHARED[line]);
            match &mut shown {
                Some(now) if now.leaving => if !motion::running(Id::new(("question out", now.question.window)), 0.22) { shown = None },
                Some(now) => match shared.questions.iter().find(|question| question.window == now.question.window) {
                    // It turned out who joined.
                    Some(question) => if *question != now.question { now.question = question.clone(); new = true },
                    None => leave(now),
                },
                None => {}
            }
            if shown.is_none() {
                let Some(question) = next(&shared) else { shared.running = false; return Ok(()) };
                motion::start(Id::new(("question", question.window)));
                sound::play_in(question.about.sound(), 1.0, 0.12);
                shown = Some(Shown { left: question.about.patience(), question, leaving: false });
                unsafe { _ = SetWindowPos(glass.window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }
                new = true;
            }
        }
        let Some(now) = &mut shown else { continue };

        let there = corner(line, &now.question, look);
        let (at, size, scale) = there;
        if place != Some(there) { place = Some(there); new = true; SCALE.set(scale); canvas.resize(size) }
        if !std::mem::replace(&mut face, true) { bring_face(&ctx, look, scale) }

        let events = EVENTS.take();
        let step = before.elapsed().as_secs_f32();
        before = Instant::now();
        let mut whole = std::mem::take(&mut new) || !events.is_empty();
        let mut input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(size[0] as f32, size[1] as f32) / scale)), time: Some(begin.elapsed().as_secs_f64()), events, max_texture_side: Some(4096), ..Default::default() };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);

        let low = (at.x + size[0] as i32, at.y + size[1] as i32);
        let lift = if line == TELL { lock(&BELOW).filter(|below| (below.0 - low.0).abs() < 4 && (below.1 - low.1).abs() < 4).map_or(0.0, |below| below.2) } else { 0.0 };
        let (mut said, mut card, mut busy) = (None, Rect::NOTHING, false);
        let mut output = ctx.run_ui(input, |ui| {
            motion::begin(&ctx, look.still, false, 0.0);
            kit::begin(&ctx);
            paint::more_fonts(&ctx);
            (said, card) = draw(ui, now, step, lift);
            busy = motion::moving();
            motion::end(&ctx)
        });
        // Only the line at the bottom gets shorter most of the time.
        whole |= busy || output.textures_delta.set.values().any(|parts| parts.iter().any(|part| part.pos.is_none()));
        canvas.learn(&mut output.textures_delta);
        let rows = if whole { 0..size[1] } else { ((card.bottom() - 4.0) * scale) as usize..((card.bottom() + 1.0) * scale) as usize };
        canvas.draw(&ctx.tessellate(output.shapes, output.pixels_per_point), output.pixels_per_point, rows);
        canvas.forget(&mut output.textures_delta);
        glass.show(&canvas, at)?;
        HAND.set(output.platform_output.cursor_icon == egui::CursorIcon::PointingHand);
        #[cfg(any(debug_assertions, feature = "checks"))]
        check::seen(line, &canvas, glass.window, now, busy);
        if line == ASK { *lock(&BELOW) = (!now.leaving).then(|| (low.0, low.1, card.height() + 8.0)) }

        if !now.leaving && (said.is_some() || now.left <= 0.0) { lock(&SHARED[line]).done.push(now.question.window); answer(&now.question, said); leave(now) }
        // One more look after something moved, because the last step is drawn as a whole.
        new |= busy;
        let next = output.viewport_output.get(&egui::ViewportId::ROOT).map_or(Duration::MAX, |view| view.repaint_delay);
        let wait = if next.is_zero() || new || now.leaving { Duration::from_micros(16_600).saturating_sub(started.elapsed()) } else { next.min(Duration::from_millis(100)) };
        unsafe { MsgWaitForMultipleObjectsEx(None, wait.as_millis() as u32, QS_ALLINPUT, MWMO_INPUTAVAILABLE); }
    }
}
fn leave(now: &mut Shown) { now.leaving = true; motion::start(Id::new(("question out", now.question.window))) }

/// The small figure of the theme.
fn bring_face(ctx: &egui::Context, look: &Look, scale: f32) {
    let dark = (look.pal.night > 0.5).then(|| themes::load(&look.pack, "Chibi-Dark")).flatten();
    let Some((picture, inside, source)) = dark.or_else(|| themes::load(&look.pack, "Chibi")) else { return };
    let texture = paint::upload(ctx, "Chibi", raster::smaller(picture, FACE * scale));
    paint::look(|l| l.art.insert("Chibi", Some(Art { texture, place: [None; 3], inside, source })));
}

/// Returns what was clicked and where the card is.
fn draw(ui: &mut egui::Ui, now: &mut Shown, step: f32, lift: f32) -> (Option<bool>, Rect) {
    let c = pal();
    let id = Id::new(("question", now.question.window));
    let p = ui.painter().clone();
    let (words, name) = (tr(now.question.about.title()), tr(&now.question.name).into_owned());
    read_letters(&words);
    read_letters(&name);
    let buttons = match now.question.about { About::Settings => vec![Btn::new("Yes", "check").small().pink(), Btn::new("No", "x").small()], About::Saved(_) => vec![Btn::new("Open", "play").small().pink()], _ => vec![] };
    let widths: Vec<f32> = buttons.iter().map(|button| button.width(ui).max(86.0)).collect();
    // A question has its buttons below the words. News stay low, with the button beside them.
    let news = now.question.about != About::Settings;
    let beside = if news { widths.iter().map(|wide| wide + 14.0).sum::<f32>() } else { 0.0 };
    let title = p.layout(words.into_owned(), outfit(15.0, 670), rgb(0xfff8fb), 320.0 - beside);
    let name = line(&p, &own(&name), outfit(13.5, 430), rgb(0xf1e2ec), 320.0 - beside);
    let texts = title.size().y + name.size().y;
    let text_wide = title.size().x.max(name.size().x);
    let row = if news { 0.0 } else { 43.0 };
    let size = vec2(if news { text_wide + beside } else { text_wide.max(widths.iter().map(|wide| wide + 8.0).sum::<f32>() - 8.0) } + 92.0, (texts + row + 28.0).max(FACE + 24.0));
    let lift = motion::spring(Id::new("card lift"), lift);
    let r = Rect::from_min_size(ui.max_rect().max - vec2(16.0, 16.0 + lift) - size, size);

    let (shift, scale, alpha) = if now.leaving { let t = motion::part(Id::new(("question out", now.question.window)), 0.22); (1.15 * t * t, 1.0, 1.0 - t) } else { let b = motion::bounce(motion::part(id, 0.6)); (1.2 * (1.0 - b), 0.8 + 0.2 * b, 1.0) };
    let over = ui.rect_contains_pointer(r);
    if !over && !now.leaving && !motion::running(id, 0.6) { now.left = (now.left - step).max(0.0) }
    ui.set_opacity(alpha);
    let mut said = None;
    let mut spots = [Rect::NOTHING; 2];
    moved(ui, r.center(), scale, vec2(shift * r.width(), 0.0), |ui| {
        let p = ui.painter().clone();
        // News go away with a click, like the messages in the app. A question waits for its answer.
        if news && ui.interact(r, id.with("card"), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { said = Some(false) }
        notice_back(&p, r);
        let low = p.with_clip_rect(Rect::from_min_max(pos2(r.left(), r.bottom() - 3.0), pos2(r.left() + r.width() * now.left / now.question.about.patience(), r.bottom())).intersect(p.clip_rect()));
        low.rect_filled(r, 17.0, c.pink);
        border(&p, r, 17.0, 1.0, rgba(0xff9bbc99));
        let middle = pos2(r.left() + 36.0, r.center().y);
        if let Some((texture, _)) = art("Chibi") { turned(&p, middle, Vec2::splat(FACE), texture, WHOLE, 0.0, Color32::WHITE) }
        let mark = middle + vec2(19.0, 19.0);
        p.circle_filled(mark, 10.0, c.pink);
        if now.question.about == About::Settings { Mark::new("spark", 12.0, rgb(0x201018)).thick(3.0).draw(&p, mark) } else { Mark::new("video", 12.0, rgb(0x201018)).thick(2.6).draw(&p, mark) }
        let (x, mut y) = (r.left() + 74.0, r.center().y - (texts + row) / 2.0 - 1.0);
        for words in [title, name] { let high = words.size().y; p.galley(pos2(x, y), words, Color32::WHITE); y += high }
        let mut x = x;
        for (i, (button, wide)) in buttons.iter().zip(&widths).enumerate() {
            spots[i] = if news { Rect::from_min_size(pos2(r.right() - 16.0 - wide, r.center().y - 17.0), vec2(*wide, 32.0)) } else { Rect::from_min_size(pos2(x, y + 11.0), vec2(*wide, 32.0)) };
            if button.show(ui, spots[i], id.with(("button", i))) { said = Some(i == 0) }
            x += wide + 8.0
        }
        if news { spots[1] = Rect::from_center_size(middle, Vec2::splat(20.0)) }
    });
    #[cfg(any(debug_assertions, feature = "checks"))]
    { *lock(&check::SPOTS[(now.question.about != About::Settings) as usize]) = spots.map(|spot| spot.center()) }
    #[cfg(not(any(debug_assertions, feature = "checks")))]
    { _ = spots }
    (said, r)
}

/// For demos and checks: takes a picture of the card and clicks its buttons.
#[cfg(any(debug_assertions, feature = "checks"))]
pub mod check {
    use super::*;
    /// Each for questions and for news
    pub static SPOTS: [Mutex<[egui::Pos2; 2]>; 2] = [const { Mutex::new([egui::Pos2::ZERO; 2]) }; 2];
    pub static SHOT: [Mutex<Option<String>>; 2] = [const { Mutex::new(None) }; 2];
    /// The window, the pixels per point, whose question it is, and whether it moves.
    pub static SEEN: [Mutex<Option<(isize, f32, i64, bool)>>; 2] = [const { Mutex::new(None) }; 2];

    pub(super) fn seen(line: usize, canvas: &Canvas, window: HWND, now: &Shown, busy: bool) {
        *lock(&SEEN[line]) = Some((window.0 as isize, SCALE.get(), now.question.window, busy || now.leaving));
        let Some(file) = lock(&SHOT[line]).take() else { return };
        // On a grey ground like a dark game
        let picture: Vec<u8> = canvas.pixels.iter().flat_map(|[b, g, r, a]| { let under = |x: u8| (x as u32 + 96 * (255 - *a as u32) / 255).min(255) as u8; [under(*r), under(*g), under(*b), 255] }).collect();
        if let Err(error) = image::save_buffer(&file, &picture, canvas.size[0] as u32, canvas.size[1] as u32, image::ColorType::Rgba8) { eprintln!("{file}: {error}") }
    }
    pub fn mouse(yes: bool, messages: &[u32]) { mouse_on(ASK, yes, messages) }
    pub fn mouse_on(line: usize, yes: bool, messages: &[u32]) {
        let Some((window, scale, ..)) = *lock(&SEEN[line]) else { return };
        let at = lock(&SPOTS[line])[!yes as usize] * scale;
        for message in messages { unsafe { _ = PostMessageW(Some(HWND(window as _)), *message, WPARAM(0), LPARAM(((at.y as isize) << 16) | at.x as isize & 0xffff)) } }
    }

    #[cfg(test)]
    #[test]
    fn asks_and_leaves_the_focus_alone() {
        let until = |what: &str, done: &dyn Fn() -> bool| { let end = Instant::now() + Duration::from_secs(12); while !done() { assert!(Instant::now() < end, "{what}"); std::thread::sleep(Duration::from_millis(15)) } };
        let resting = |id: i64| lock(&SEEN[ASK]).is_some_and(|seen| seen.2 == id && !seen.3);
        let look = Look { pal: Pal::day(), tones: tones::NONE, pack: crate::core::packs::view(crate::core::packs::FIRST), language: "en".into(), sounds: 0.0, still: false, scale: 1.0, text: 1.0, hide: false, away: Some((-4000, 60)) };
        let question = |window: i64, name: &str| Question { window, about: About::Settings, name: name.into(), at: 0 };
        let heard: Arc<Mutex<Vec<(i64, Option<bool>)>>> = Arc::default();
        let answer: Answer = { let heard = heard.clone(); Arc::new(move |question, yes| lock(&heard).push((question.window, yes))) };
        let gone = || !lock(&SHARED[ASK]).running;

        ask(vec![], look.clone(), answer.clone());
        assert!(gone(), "without a question there is no card");

        ask(vec![question(1, "Main"), question(2, "Roblox")], look.clone(), answer.clone());
        until("the first question", &|| resting(1));
        let id = lock(&SEEN[ASK]).unwrap().0;
        let window = HWND(id as _);
        unsafe {
            let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
            assert!(IsWindowVisible(window).as_bool() && [WS_EX_TOPMOST, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW].iter().all(|flag| style & flag.0 != 0));
            assert_eq!(SendMessageW(window, WM_MOUSEACTIVATE, None, None).0, MA_NOACTIVATE as isize);
        }
        let in_front = |id: isize| unsafe { GetForegroundWindow() }.0 as isize == id;
        assert!(!in_front(window.0 as _), "the game keeps the keyboard");
        mouse(true, &[WM_MOUSEMOVE]);
        std::thread::sleep(Duration::from_millis(300));
        mouse(true, &[WM_LBUTTONDOWN, WM_LBUTTONUP]);
        until("the second question", &|| resting(2));
        assert!(!in_front(window.0 as _), "also after a click");
        assert_eq!(*lock(&heard), [(1, Some(true))]);

        // The list from before comes once more, then it turns out who joined.
        ask(vec![question(1, "Main"), question(2, "Farm")], look.clone(), answer.clone());
        std::thread::sleep(Duration::from_millis(300));
        assert!(resting(2), "an answered one does not come back");
        mouse(false, &[WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP]);
        until("the end", &gone);
        assert_eq!(*lock(&heard), [(1, Some(true)), (2, Some(false))]);
        until("the window to be gone", &|| !unsafe { IsWindow(Some(HWND(id as _))) }.as_bool());

        // The game was closed before anyone answered.
        ask(vec![question(3, "Main")], look.clone(), answer.clone());
        until("the third question", &|| resting(3));
        ask(vec![], look.clone(), answer.clone());
        until("it is taken back", &gone);
        assert_eq!(lock(&heard).len(), 2, "nobody answered that one");

        // Nobody looks at it.
        ask(vec![question(4, "Main")], look.clone(), answer.clone());
        until("it leaves by itself", &gone);
        assert_eq!(*lock(&heard).last().unwrap(), (4, None));

        // News: the button opens the clip, a click anywhere else only sends the card away.
        let click = |window: i64, about: About, button: bool| {
            tell(Question { about, ..question(window, "Blox Fruits") }, look.clone(), answer.clone());
            until("the news", &|| lock(&SEEN[TELL]).is_some_and(|seen| seen.2 == window && !seen.3));
            mouse_on(TELL, button, &[WM_MOUSEMOVE]);
            std::thread::sleep(Duration::from_millis(100));
            let start = Instant::now();
            mouse_on(TELL, button, &[WM_LBUTTONDOWN, WM_LBUTTONUP]);
            until("the news to be gone", &|| !lock(&SHARED[TELL]).running);
            assert!(start.elapsed() < Duration::from_secs(2), "the click sent it away, not the time");
            *lock(&heard).last().unwrap()
        };
        assert_eq!(click(5, About::Saved("clip.mp4".into()), false), (5, Some(false)));
        assert_eq!(click(6, About::Saved("clip.mp4".into()), true), (6, Some(true)));
        assert_eq!(click(7, About::On, false), (7, Some(false)));
    }
}
