//! The sounds inside of a clip. The first one is what every player plays. Behind it, the game, the system and the microphone can each be there on their own.
//! Most players take the first sound of a file, but the ones that are made with Windows take the last. So the finished one is listed once more at the end, and both point to the same data.
//! The file itself says which is which: every sound has a name, how loud it is played, and whether it is on.
use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom, Write};
use std::path::Path;

/// A sound nobody knows more about, like that of a clip from before they were kept apart.
pub const REST: &str = "Sound";
/// One sound of a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound { pub name: String, pub louder: f32 }

/// The index of a file: where it starts, and all of it. It is small, and the rest isn't read.
fn index(file: &mut File) -> Result<(u64, Vec<u8>)> {
    let (mut at, end) = (0, file.metadata()?.len());
    while at + 8 <= end {
        let mut head = [0u8; 16];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut head[..8])?;
        let size = match u32::from_be_bytes([head[0], head[1], head[2], head[3]]) { 0 => end - at, 1 => { file.read_exact(&mut head[8..])?; u64::from_be_bytes(head[8..].try_into().unwrap_or_default()) } size => size as u64 };
        if size < 8 || at.checked_add(size).is_none_or(|next| next > end) { break }
        if &head[4..8] == b"moov" {
            if size > 64 << 20 { break }
            let mut all = vec![0; size as usize];
            file.seek(SeekFrom::Start(at))?;
            file.read_exact(&mut all)?;
            return Ok((at, all))
        }
        at += size
    }
    Err(Error::new(ErrorKind::InvalidData, "This is no video"))
}
/// The boxes inside of a part: their names and where their contents are.
fn boxes(all: &[u8], from: usize, until: usize) -> Vec<([u8; 4], usize, usize)> {
    let (mut at, mut out) = (from, vec![]);
    while at + 8 <= until {
        let size = u32::from_be_bytes([all[at], all[at + 1], all[at + 2], all[at + 3]]) as usize;
        if size < 8 || at + size > until { break }
        out.push(([all[at + 4], all[at + 5], all[at + 6], all[at + 7]], at + 8, at + size));
        at += size
    }
    out
}
/// Where the box of every sound is, its head, and its name.
struct Place { whole: (usize, usize), head: usize, name: (usize, usize) }
fn places(all: &[u8]) -> Vec<Place> {
    let find = |from: usize, until: usize, name: &[u8; 4]| boxes(all, from, until).into_iter().find(|found| &found.0 == name).map(|found| (found.1, found.2));
    boxes(all, 8, all.len()).into_iter().filter(|found| &found.0 == b"trak").filter_map(|(_, from, until)| {
        let (head, head_end) = find(from, until, b"tkhd")?;
        let media = find(from, until, b"mdia")?;
        let (name, end) = find(media.0, media.1, b"hdlr")?;
        (head_end - head >= 84 && all[head] == 0 && end - name >= 24 && &all[name + 8..name + 12] == b"soun").then_some(Place { whole: (from - 8, until), head, name: (name + 24, end) })
    }).collect()
}

/// The sounds of a file in their order. One that is not ours has no name.
pub fn list(file: &Path) -> Vec<Sound> { File::open(file).and_then(|mut file| index(&mut file)).map_or(vec![], |(_, all)| read(&all)) }
fn read(all: &[u8]) -> Vec<Sound> {
    places(all).into_iter().map(|Place { head, name, .. }| {
        let text = String::from_utf8_lossy(&all[name.0..name.1]);
        let text = text.split('\0').next().unwrap_or("");
        Sound {
            name: crate::sound::NAMES.into_iter().chain([REST]).find(|known| *known == text).unwrap_or("").into(),
            louder: u16::from_be_bytes([all[head + 36], all[head + 37]]) as f32 / 256.0,
        }
    }).collect()
}

/// How many pictures a second a video has while something moves. The usual number for a file counts the quiet moments too, when only a few come.
pub fn pace(file: &Path) -> Option<f64> {
    let (_, all) = File::open(file).and_then(|mut file| index(&mut file)).ok()?;
    let find = |(from, until): (usize, usize), name: &[u8; 4]| boxes(&all, from, until).into_iter().find(|found| &found.0 == name).map(|found| (found.1, found.2));
    let number = |at: usize| all.get(at..at + 4).map(|four| u32::from_be_bytes([four[0], four[1], four[2], four[3]]) as usize);
    let media = boxes(&all, 8, all.len()).into_iter().filter(|found| &found.0 == b"trak").filter_map(|found| find((found.1, found.2), b"mdia")).find(|media| find(*media, b"hdlr").is_some_and(|name| all.get(name.0 + 8..name.0 + 12) == Some(b"vide")))?;
    let about = find(media, b"mdhd")?.0;
    let scale = number(about + if all[about] == 1 { 20 } else { 12 })?;
    let times = find(find(find(media, b"minf")?, b"stbl")?, b"stts")?;
    // How many pictures, and how long each of them stays
    let mut runs: Vec<(usize, usize)> = (0..number(times.0 + 4)?.min((times.1 - times.0) / 8)).filter_map(|i| Some((number(times.0 + 12 + i * 8)?, number(times.0 + 8 + i * 8)?))).filter(|run| run.0 > 0).collect();
    runs.sort_unstable();
    let count: usize = runs.iter().map(|run| run.1).sum();
    let mut seen = 0;
    runs.into_iter().find(|run| { seen += run.1; seen * 4 >= count }).map(|run| scale as f64 / run.0 as f64)
}

/// A virus scanner can hold a new file for a moment.
fn change(file: &Path) -> Result<File> {
    for _ in 0..30 { match OpenOptions::new().read(true).write(true).open(file) { Err(_) if file.exists() => { crate::saving(); std::thread::sleep(std::time::Duration::from_millis(100)) } done => return done } }
    OpenOptions::new().read(true).write(true).open(file)
}

/// Names the only sound of a file.
pub fn name_one(file: &Path, text: &str) -> Result<()> {
    let mut file = change(file)?;
    let (at, all) = index(&mut file)?;
    let places = places(&all);
    let [Place { name: (name, end), .. }] = places[..] else { return Err(Error::new(ErrorKind::InvalidData, "There is not one sound")) };
    if end - name <= text.len() { return Err(Error::new(ErrorKind::InvalidData, "The name has no room")) }
    let mut new = vec![0; end - name];
    new[..text.len()].copy_from_slice(text.as_bytes());
    file.seek(SeekFrom::Start(at + name as u64))?;
    file.write_all(&new)
}

/// Names all sounds but the first one and turns them off, so that no player plays them on top of it.
pub fn name(file: &Path, others: &[(&str, u16)]) -> Result<()> {
    let mut file = change(file)?;
    let (at, mut all) = index(&mut file)?;
    let places = places(&all);
    // A file that was just written has its index at the end, where it can get longer.
    if places.len() != others.len() + 1 || at + all.len() as u64 != file.metadata()?.len() { return Err(Error::new(ErrorKind::InvalidData, "A sound is missing")) }
    for (i, Place { head, name: (name, end), .. }) in places.iter().enumerate() {
        let (head, name, end) = (*head, *name, *end);
        // The same group means: only one of them at a time.
        all[head + 34..head + 36].copy_from_slice(&1u16.to_be_bytes());
        let Some((text, louder)) = i.checked_sub(1).and_then(|i| others.get(i)) else { continue };
        if end - name <= text.len() { return Err(Error::new(ErrorKind::InvalidData, "The name has no room")) }
        all[head + 3] &= !1;
        all[head + 36..head + 38].copy_from_slice(&louder.to_be_bytes());
        all[name..end].fill(0);
        all[name..name + text.len()].copy_from_slice(text.as_bytes())
    }
    // The first one again, as the last one
    let (Some(first), Some(last), Some((_, about, end))) = (places.first(), places.last(), boxes(&all, 8, all.len()).into_iter().find(|found| &found.0 == b"mvhd")) else { return Err(Error::new(ErrorKind::InvalidData, "The index is not complete")) };
    let next = u32::from_be_bytes([all[end - 4], all[end - 3], all[end - 2], all[end - 1]]);
    if all[about] != 0 || next == 0 { return Err(Error::new(ErrorKind::InvalidData, "Another kind of index")) }
    all[end - 4..end].copy_from_slice(&(next + 1).to_be_bytes());
    let mut copy = all[first.whole.0..first.whole.1].to_vec();
    let head = first.head - first.whole.0;
    copy[head + 3] &= !1;
    copy[head + 12..head + 16].copy_from_slice(&next.to_be_bytes());
    all.splice(last.whole.1..last.whole.1, copy);
    let size = (all.len() as u32).to_be_bytes();
    all[..4].copy_from_slice(&size);
    file.seek(SeekFrom::Start(at))?;
    file.write_all(&all)?;
    file.flush()
}
