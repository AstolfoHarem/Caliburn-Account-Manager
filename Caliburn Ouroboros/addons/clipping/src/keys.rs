//! Waits for the hotkey. It only ever asks Windows about the one or two chosen keys, and only while there is something to clip.
use crate::Event;
use std::sync::{Arc, Mutex, PoisonError, mpsc::Sender};
use std::time::Duration;
use windows::Win32::UI::{Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::GetForegroundWindow};

#[derive(Default)]
pub struct Watched { pub keys: Vec<u16>, pub windows: Vec<isize>, /// The window that was played in last can still be clipped, whatever is in front
    pub kept: bool, /// Other keys are being chosen right now. That happens in the app, so it doesn't count while a game is in front.
    pub picking: bool }
pub type Shared = Arc<Mutex<Watched>>;

/// In checks the windows are never really in front, so that nobody is disturbed.
#[cfg(debug_assertions)]
pub static PRETEND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// Nor are keys really pressed.
#[cfg(debug_assertions)]
pub static DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn down(key: u16) -> bool {
    #[cfg(debug_assertions)]
    if DOWN.load(std::sync::atomic::Ordering::Relaxed) { return true }
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}

pub fn front() -> isize {
    #[cfg(debug_assertions)]
    { let window = PRETEND.load(std::sync::atomic::Ordering::Relaxed); if window != 0 { return window } }
    unsafe { GetForegroundWindow() }.0 as isize
}

/// Whether the keys were already down, so that holding them makes only one clip.
#[derive(Default)]
struct Turn { keys: Vec<u16>, held: bool }
impl Turn {
    /// Returns whether this is a new press. Keys that were just chosen are still held down, and that doesn't count.
    fn hear(&mut self, keys: &[u16], down: bool) -> bool {
        if self.keys != keys { self.keys = keys.into(); self.held = true }
        !std::mem::replace(&mut self.held, down) && down
    }
}

pub fn watch(shared: Shared, to: Sender<Event>) {
    std::thread::spawn(move || {
        let mut turn = Turn::default();
        loop {
            let window = front();
            let (keys, playing, listens) = { let now = shared.lock().unwrap_or_else(PoisonError::into_inner); let playing = now.windows.contains(&window); (now.keys.clone(), playing, (playing || !now.picking) && !now.keys.is_empty() && (playing || now.kept)) };
            let down = listens && keys.iter().all(|key| down(*key));
            if turn.hear(&keys, down) && to.send(Event::Pressed(window)).is_err() { return }
            std::thread::sleep(Duration::from_millis(if !listens { 120 } else if playing { 15 } else { 25 }));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_press_is_one_clip() {
        let mut turn = Turn::default();
        let mut hear = |keys: &[u16], down| turn.hear(keys, down);
        assert_eq!([hear(&[119], false), hear(&[119], true), hear(&[119], true), hear(&[119], false), hear(&[119], true)], [false, true, false, false, true]);
        assert_eq!([hear(&[17, 70], true), hear(&[17, 70], true), hear(&[17, 70], false), hear(&[17, 70], true)], [false, false, false, true], "new keys count after they were let go");
    }
}
