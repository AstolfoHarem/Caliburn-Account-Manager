//! Times, numbers and the order of names, the way Windows is set up to show them.
use std::cmp::Ordering;

windows::core::link!("kernel32.dll" "system" fn lstrcmpW(one: *const u16, other: *const u16) -> i32);
windows::core::link!("kernel32.dll" "system" fn GetTimeFormatEx(locale: *const u16, flags: u32, time: *const core::ffi::c_void, format: *const u16, text: *mut u16, room: i32) -> i32);
windows::core::link!("kernel32.dll" "system" fn GetLocaleInfoEx(locale: *const u16, kind: u32, text: *mut u16, room: i32) -> i32);

pub fn wide(text: &str) -> Vec<u16> { text.encode_utf16().chain([0]).collect() }

pub fn compare(one: &str, other: &str) -> Ordering {
    let (one, other) = (wide(one), wide(other));
    unsafe { lstrcmpW(one.as_ptr(), other.as_ptr()) }.cmp(&0)
}

fn read(ask: impl Fn(*mut u16, i32) -> i32) -> Option<String> {
    let mut text = [0u16; 80];
    let length = ask(text.as_mut_ptr(), text.len() as i32);
    (length > 1).then(|| String::from_utf16_lossy(&text[..length as usize - 1]))
}

/// The time now, without seconds.
pub fn clock() -> String {
    const NO_SECONDS: u32 = 2;
    read(|text, room| unsafe { GetTimeFormatEx(std::ptr::null(), NO_SECONDS, std::ptr::null(), std::ptr::null(), text, room) }).unwrap_or_else(|| chrono::Local::now().format("%H:%M").to_string())
}

/// A number with its thousands apart.
pub fn thousands(number: i64) -> String {
    const THOUSAND: u32 = 0x0F;
    let between = read(|text, room| unsafe { GetLocaleInfoEx(std::ptr::null(), THOUSAND, text, room) }).unwrap_or_else(|| ",".into());
    let digits = number.unsigned_abs().to_string();
    let parts: Vec<_> = digits.as_bytes().rchunks(3).rev().map(String::from_utf8_lossy).collect();
    format!("{}{}", if number < 0 { "-" } else { "" }, parts.join(&between))
}
