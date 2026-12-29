//! Small rolling log file. Cookies, tickets and access codes are taken out of every line.
use super::tools::lock;
use super::{Fail, paths, secrets};
use std::io::Write;
use std::sync::Mutex;

const MAX_SIZE: u64 = 2 * 1024 * 1024;
static GATE: Mutex<()> = Mutex::new(());

pub fn info(text: &str) { write("INFO", text) }
pub fn warn(text: &str) { write("WARN", text) }
pub fn error(name: &str, fail: &Fail) { write("ERROR", &format!("{name}: {fail}")) }

fn write(level: &str, text: &str) {
    let line = format!("{} [{level}] {}\r\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"), secrets::hide(text));
    let file = paths::log();
    let _one = lock(&GATE);

    if std::fs::metadata(&file).is_ok_and(|file| file.len() > MAX_SIZE) { let _ = std::fs::rename(&file, paths::inside("log.txt.1")); }
    let _ = std::fs::OpenOptions::new().create(true).append(true).open(&file).and_then(|mut file| file.write_all(line.as_bytes()));
}
