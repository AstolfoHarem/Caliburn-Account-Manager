//! Makes the edited video: every picture goes through the chip once more, and the sounds are mixed again.
use super::mixer::{COUNT, Mixer, together};
use super::movie::{Film, Frame, Movie, copies, pieces};
use super::paper::{Paper, Text};
use super::plan::{Plan, VOICES, place_of, placed};
use crate::capture::Pace;
use crate::card::Card;
use crate::clip::{Writer, louder, peaks, quieter};
use crate::encoder::{Encoder, Scaler, rate};
use crate::sound::{AHEAD, Loud, RATE, even};
use crate::sounds;
use crate::tape::{Format, Piece, SECOND};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Media::MediaFoundation::IMFMediaType;
use windows::core::*;

pub struct Made { pub seconds: f64, /// The pictures were used as they are
    pub copied: bool }
/// Somebody stopped it.
pub fn stopped() -> Error { E_ABORT.into() }

/// The sound of the finished video, a second at a time.
struct Voices<'a> { plan: &'a Plan, mixer: Mixer, /// What was read but is not written yet: everything together, then each on its own
    waiting: [Vec<i32>; COUNT + 1], names: Vec<usize>, louder: Vec<u16>, by: f32, loud: Loud, at: i64, over: bool }
impl<'a> Voices<'a> {
    /// Listens to all of it once, to know how loud it gets and which sounds there are.
    fn new(plan: &'a Plan, movies: &HashMap<PathBuf, Movie>, stop: &AtomicBool) -> Result<Voices<'a>> {
        let (mut mixer, mut steps, mut most) = (Mixer::new(plan, movies, 0), vec![], [0u32; COUNT]);
        let mut all = vec![];
        while let Some(block) = mixer.next(RATE)? {
            crate::saving();
            if stop.load(Ordering::Acquire) { return Err(stopped()) }
            all.resize(block.count * 2, 0.0);
            together(&block, plan, &mut all);
            steps.extend(peaks(&whole(&all, 1.0)));
            for (name, voice) in block.voices.iter().enumerate() { let loud = plan.cuts[block.cut].loud[name]; most[name] = voice.iter().fold(most[name], |most, sample| most.max((sample * loud * 32_768.0).abs() as u32)) }
        }
        // One that can't be heard anywhere isn't kept, also so that nobody finds it in the file later.
        let names: Vec<usize> = (0..COUNT).filter(|name| most[*name] > 1).collect();
        Ok(Voices { plan, mixer: Mixer::new(plan, movies, 0), waiting: Default::default(), louder: names.iter().map(|name| louder(most[*name])).collect(), names, by: even(steps), loud: Loud::default(), at: 0, over: false })
    }
    /// How many sounds the file gets: none, one, or one with all of them and each on its own.
    fn count(&self) -> usize { match self.names.len() { 0 | 1 => self.names.len(), more => more + 1 } }
    /// Writes everything until this moment.
    fn write(&mut self, until: i64, to: &Writer) -> Result<()> {
        if self.names.is_empty() { return Ok(()) }
        let count = (place_of(until) - self.at).max(0) as usize;
        if count == 0 { return Ok(()) }
        // A little further, to see what is coming
        while !self.over && self.waiting[0].len() < (count + AHEAD) * 2 {
            let Some(block) = self.mixer.next(RATE)? else { self.over = true; break };
            let mut all = vec![0.0; block.count * 2];
            together(&block, self.plan, &mut all);
            self.waiting[0].extend(whole(&all, self.by));
            // A single one is already the finished sound.
            for name in self.names.iter().filter(|_| self.names.len() > 1) { let (voice, loud) = (&block.voices[*name], self.plan.cuts[block.cut].loud[*name]); if voice.is_empty() { self.waiting[name + 1].extend(std::iter::repeat_n(0, all.len())) } else { self.waiting[name + 1].extend(whole(voice, loud)) } }
        }
        let time = (self.at as i128 * SECOND as i128 / RATE as i128) as i64;
        let all = &mut self.waiting[0];
        all.resize(all.len().max((count + AHEAD) * 2), 0);
        // What comes after is only looked at, and it is softened when its turn comes.
        let after = all[count * 2..(count + AHEAD) * 2].to_vec();
        self.loud.soften(&mut all[..(count + AHEAD) * 2]);
        all[count * 2..(count + AHEAD) * 2].copy_from_slice(&after);
        to.sound(0, &all[..count * 2], time)?;
        all.drain(..count * 2);
        if self.names.len() > 1 {
            for (i, name) in self.names.iter().enumerate() {
                let own = &mut self.waiting[name + 1];
                own.resize(own.len().max(count * 2), 0);
                quieter(&mut own[..count * 2], self.louder[i]);
                to.sound(i + 1, &own[..count * 2], time)?;
                own.drain(..count * 2);
            }
        }
        self.at += count as i64;
        Ok(())
    }
    /// The file says which sound is which.
    fn name(&self, file: &Path) -> Result<()> {
        match self.names[..] {
            [] => {}
            [one] => if VOICES[one] != sounds::REST { _ = sounds::name_one(file, VOICES[one]) },
            _ => sounds::name(file, &self.names.iter().map(|name| VOICES[*name]).zip(self.louder.iter().copied()).collect::<Vec<_>>())?,
        }
        Ok(())
    }
}
fn whole(samples: &[f32], by: f32) -> Vec<i32> { samples.iter().map(|sample| (sample * by * 32_768.0).round().clamp(-1e9, 1e9) as i32).collect() }

/// The pictures on their way into the file. Each one waits until the next is there, because it is shown until then.
struct Pictures<'a> { file: &'a Path, voices: &'a mut Voices<'a>, writer: Option<Writer>, last: Option<Piece>, long: i64, sound: i64 }
impl Pictures<'_> {
    fn add(&mut self, kind: &IMFMediaType, piece: Piece) -> Result<()> {
        if self.writer.is_none() { self.writer = Some(Writer::new(self.file, kind, self.voices.count())?) }
        let time = piece.time;
        if let Some(last) = self.last.replace(piece) { self.give(last, time)? }
        Ok(())
    }
    fn give(&mut self, piece: Piece, until: i64) -> Result<()> {
        crate::saving();
        let Some(writer) = &self.writer else { return Ok(()) };
        writer.picture(&piece.data, piece.key, piece.time, (until - piece.time).max(1))?;
        // Picture and sound stay next to each other in the file.
        while self.sound + SECOND <= until { self.sound += SECOND; self.voices.write(self.sound, writer)? }
        Ok(())
    }
    fn finish(mut self) -> Result<()> {
        let Some(last) = self.last.take() else { return Err(Error::new(E_FAIL, "There is no picture")) };
        self.give(last, self.long)?;
        let Some(writer) = self.writer.take() else { return Err(E_FAIL.into()) };
        self.voices.write(self.long, &writer)?;
        writer.finish()?;
        self.voices.name(self.file)
    }
}

/// Whether nothing of the picture changes, so that it doesn't have to be made again. That is faster, and it stays exactly as good.
fn stays(plan: &Plan, movies: &HashMap<PathBuf, Movie>, texts: &[Text]) -> bool {
    let [cut] = &plan.cuts[..] else { return false };
    let Some(movie) = movies.get(&cut.file) else { return false };
    let whole = placed(movie.size, plan.size, cut.zoom, cut.at);
    texts.is_empty() && cut.from == 0 && cut.speed == 1.0 && plan.size == (movie.size.0 & !1, movie.size.1 & !1) && whole.0 == RECT { left: 0, top: 0, right: movie.size.0 as i32, bottom: movie.size.1 as i32 } && copies(movie)
}

pub fn make(card: &Card, plan: &Plan, movies: &HashMap<PathBuf, Movie>, texts: &[Text], file: &Path, stop: &AtomicBool, tell: &mut dyn FnMut(f64)) -> Result<Made> {
    let long = plan.long();
    if plan.cuts.is_empty() || long < SECOND / 20 { return Err(Error::new(E_FAIL, "Nothing is left of it")) }
    let mut voices = Voices::new(plan, movies, stop)?;
    let mut pictures = Pictures { file, voices: &mut voices, writer: None, last: None, long, sound: 0 };
    let check = || if stop.load(Ordering::Acquire) { Err(stopped()) } else { Ok(()) };

    let copied = stays(plan, movies, texts);
    if copied {
        let cut = &plan.cuts[0];
        pieces(&movies[&cut.file], cut.until, &mut |kind, time, key, data| { check()?; tell(time as f64 / long as f64); pictures.add(kind, Piece { time, key, data: data.into() }) })?;
        pictures.finish()?;
        return Ok(Made { seconds: long as f64 / SECOND as f64, copied })
    }

    let size = plan.size;
    // At least as good as the clip was, because every time costs a little.
    let share = (size.0 * size.1) as f64;
    let before = plan.cuts.iter().filter_map(|cut| movies.get(&cut.file)).map(|movie| movie.kbps as f64 * 1.15 * (share / (movie.size.0 * movie.size.1) as f64).min(1.0)).fold(0.0, f64::max);
    let mut encoder = Encoder::when_free(card, size.0, size.1, plan.fps, rate(size, plan.fps).max(before as u32).min(60_000))?;
    let paper = if texts.is_empty() { None } else { Some(Paper::new(card, size, texts)?) };
    let edges: Vec<i64> = { let mut all: Vec<i64> = texts.iter().flat_map(|text| [text.from, text.until]).filter(|time| *time > 0 && *time < long).collect(); all.sort_unstable(); all };

    let mut ready: Vec<(Arc<Format>, Piece)> = vec![];
    let (starts, mut shown, mut films): (_, i64, Vec<Film>) = (plan.starts(), i64::MIN, vec![]);
    for (i, cut) in plan.cuts.iter().enumerate() {
        let movie = movies.get(&cut.file).ok_or_else(|| Error::new(E_FAIL, "A clip is missing"))?;
        // One that was just used goes on without being opened again.
        let at = films.iter().position(|film| film.file == cut.file);
        let mut film = match at { Some(at) => films.swap_remove(at), None => { films.clear(); Film::open(card, movie)? } };
        let mut scaler = Scaler::new(card, film.size, size, plan.fps, false)?;
        let (part, place) = placed(film.size, size, cut.zoom, cut.at);
        scaler.place(part, place);

        // Every piece shows its first picture, no matter when the last one came.
        let mut pace = Pace::new(plan.fps);
        let mut frame = film.at(cut.from, &mut || false)?;
        let mut before: Option<Frame> = None;
        while let Some(now) = frame.take() {
            if now.time >= cut.until { break }
            check()?;
            let time = starts[i] + ((now.time - cut.from).max(0) as f64 / cut.speed) as i64;
            if time >= starts[i + 1] { break }
            // A text that comes or goes while the picture stands still needs one of its own.
            let mut times: Vec<(i64, &Frame)> = before.iter().flat_map(|before| edges.iter().filter(|edge| **edge > shown + SECOND / plan.fps as i64 && **edge < time - SECOND / plan.fps as i64).map(move |edge| (*edge, before))).collect();
            if pace.wants(time) { pace.took(time); times.push((time, &now)) }
            for (time, frame) in times {
                if time <= shown { continue }
                let target = encoder.wait(|format, piece| ready.push((format.clone(), piece)))?;
                scaler.put(&frame.picture, frame.slice, &target)?;
                if let Some(paper) = &paper { paper.draw(time, &target)? }
                encoder.put(time)?;
                shown = time;
            }
            for (format, piece) in ready.drain(..) { pictures.add(&format.kind, piece)? }
            tell(time as f64 / long as f64);
            before = Some(now);
            frame = film.next()?;
        }
        // The same for one that stands still until the end of its piece.
        if let Some(before) = before {
            for edge in &edges {
                if *edge <= shown + SECOND / plan.fps as i64 || *edge >= starts[i + 1] { continue }
                let target = encoder.wait(|format, piece| ready.push((format.clone(), piece)))?;
                scaler.put(&before.picture, before.slice, &target)?;
                if let Some(paper) = &paper { paper.draw(*edge, &target)? }
                encoder.put(*edge)?;
                shown = *edge
            }
        }
        films.push(film)
    }
    encoder.finish(|format, piece| ready.push((format.clone(), piece)))?;
    for (format, piece) in ready.drain(..) { pictures.add(&format.kind, piece)? }
    pictures.finish()?;
    Ok(Made { seconds: long as f64 / SECOND as f64, copied })
}
