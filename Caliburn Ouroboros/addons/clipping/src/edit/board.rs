//! How the pictures get to the app: memory that both programs see. There are three places, so that nobody ever waits for the other one.
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::{Foundation::*, System::Memory::*};
use windows::core::*;

/// The largest picture that fits, in blue, green, red and one more byte for each dot.
pub const WIDE: u32 = 1920;
pub const HIGH: u32 = 1080;
const HEAD: usize = 64;
const PLACE: usize = HEAD + (WIDE * HIGH * 4) as usize;
pub const SIZE: usize = HEAD + PLACE * 3;
/// The place in the middle was filled and nobody took it yet.
const FRESH: u32 = 4;

/// The side that draws. `back` = the place nobody else touches.
pub struct Board { file: HANDLE, view: MEMORY_MAPPED_VIEW_ADDRESS, back: u32 }
unsafe impl Send for Board {}
impl Board {
    pub fn open(name: &str) -> Result<Board> {
        unsafe {
            let file = OpenFileMappingW(FILE_MAP_WRITE.0 | FILE_MAP_READ.0, false, &HSTRING::from(name))?;
            let view = MapViewOfFile(file, FILE_MAP_WRITE | FILE_MAP_READ, 0, 0, SIZE);
            if view.Value.is_null() { let error = Error::from_thread(); _ = CloseHandle(file); return Err(error) }
            Ok(Board { file, view, back: 0 })
        }
    }
    /// Draws a picture into the free place and shows it. `draw` gets a line of it at a time.
    pub fn show(&mut self, size: (u32, u32), mut draw: impl FnMut(usize, &mut [u8])) {
        if size.0 > WIDE || size.1 > HIGH { return }
        unsafe {
            let base = self.view.Value as *mut u8;
            let place = base.add(HEAD + PLACE * self.back as usize);
            (place as *mut u32).write(size.0);
            (place as *mut u32).add(1).write(size.1);
            let dots = std::slice::from_raw_parts_mut(place.add(HEAD), size.0 as usize * size.1 as usize * 4);
            for (i, line) in dots.chunks_exact_mut(size.0 as usize * 4).enumerate() { draw(i, line) }
            self.back = (*(base as *const AtomicU32)).swap(self.back | FRESH, Ordering::AcqRel) & 3
        }
    }
}
impl Drop for Board { fn drop(&mut self) { unsafe { _ = UnmapViewOfFile(self.view); _ = CloseHandle(self.file) } } }
