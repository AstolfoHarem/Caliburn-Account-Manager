//! What an edited video sounds like. Every sound of every piece comes on its own, so that each can have its volume.
use super::movie::{Movie, Voice};
use super::plan::{Plan, VOICES, place_of};
use crate::sound::RATE;
use std::collections::HashMap;
use std::path::PathBuf;
use windows::core::Result;

/// A few moments of one piece. A sound that isn't there is empty.
pub struct Block { pub cut: usize, pub count: usize, pub voices: [Vec<f32>; 4] }

/// Where two pieces meet it gets quiet for this long, because a sound that is cut off clicks.
const SOFT: i64 = RATE as i64 / 400;

pub struct Mixer { plan: Plan, movies: HashMap<PathBuf, Movie>, starts: Vec<i64>, voices: HashMap<(PathBuf, usize), Voice>, tempo: [Option<Tempo>; 4], cut: usize, at: i64 }
impl Mixer {
    /// From this sample of the finished video on.
    pub fn new(plan: &Plan, movies: &HashMap<PathBuf, Movie>, at: i64) -> Mixer {
        let starts: Vec<i64> = plan.starts().into_iter().map(place_of).collect();
        let cut = starts[1..].iter().position(|end| at < *end).unwrap_or(plan.cuts.len());
        Mixer { plan: plan.clone(), movies: movies.clone(), starts, voices: HashMap::new(), tempo: Default::default(), cut, at }
    }
    /// The next moments, at most `most` samples. Nothing at the end.
    pub fn next(&mut self, most: usize) -> Result<Option<Block>> {
        while self.cut < self.plan.cuts.len() && self.at >= self.starts[self.cut + 1] { self.cut += 1; self.tempo = Default::default() }
        let Some(cut) = self.plan.cuts.get(self.cut) else { return Ok(None) };
        let (start, end) = (self.starts[self.cut], self.starts[self.cut + 1]);
        let count = (end - self.at).min(most as i64) as usize;
        let mut block = Block { cut: self.cut, count, voices: Default::default() };
        for (name, stream, louder) in self.movies.get(&cut.file).map(|movie| movie.voices.clone()).unwrap_or_default() {
            let key = (cut.file.clone(), name);
            if !self.voices.contains_key(&key) { self.voices.insert(key.clone(), Voice::open(&cut.file, stream, louder)?); }
            let Some(voice) = self.voices.get_mut(&key) else { continue };
            let (mut out, from) = (vec![0.0; count * 2], place_of(cut.from));
            if cut.speed == 1.0 { voice.read(from + self.at - start, &mut out)? } else {
                let inside = from as f64 + (self.at - start) as f64 * cut.speed;
                self.tempo[name].get_or_insert_with(|| Tempo::new(cut.speed, inside)).read(voice, &mut out)?
            }
            let before = self.cut.checked_sub(1).and_then(|i| self.plan.cuts.get(i)).is_some_and(|before| !before.goes_on(cut));
            let after = self.plan.cuts.get(self.cut + 1).is_some_and(|after| !cut.goes_on(after));
            if before && self.at - start < SOFT || after && end - self.at - (count as i64) < SOFT {
                for (i, two) in out.chunks_mut(2).enumerate() {
                    let at = self.at + i as i64;
                    let by = if before { ((at - start) as f32 / SOFT as f32).min(1.0) } else { 1.0 } * if after { ((end - 1 - at) as f32 / SOFT as f32).min(1.0) } else { 1.0 };
                    if by < 1.0 { two[0] *= by; two[1] *= by }
                }
            }
            block.voices[name] = out
        }
        self.at += count as i64;
        Ok(Some(block))
    }
}
/// Everything of a block together, with the volumes of its piece.
pub fn together(block: &Block, plan: &Plan, out: &mut [f32]) {
    out.fill(0.0);
    let Some(cut) = plan.cuts.get(block.cut) else { return };
    for (voice, loud) in block.voices.iter().zip(cut.loud) { for (out, sample) in out.iter_mut().zip(voice) { *out += sample * loud } }
}
pub const COUNT: usize = VOICES.len();

/// Faster or slower without sounding higher or lower: short pieces that overlap, each moved a little to where it fits the one before.
struct Tempo { speed: f64, /// Where the next piece belongs, and where the last one really was taken from
    wanted: f64, last: i64, ready: Vec<f32>, used: usize }
/// Half of such a piece, and how far it may be moved.
const HALF: usize = RATE * 15 / 1000;
const MOVE: i64 = RATE as i64 / 100;
impl Tempo {
    /// It begins exactly with this moment. After that the middle of every piece is where it belongs, so that nothing comes early or late.
    fn new(speed: f64, inside: f64) -> Tempo { Tempo { speed, wanted: inside + HALF as f64 * (speed - 1.0), last: inside.round() as i64 - HALF as i64, ready: vec![], used: 0 } }
    fn read(&mut self, voice: &mut Voice, out: &mut [f32]) -> Result<()> {
        let mut done = 0;
        while done < out.len() {
            if self.used == self.ready.len() { self.step(voice)? }
            let count = (self.ready.len() - self.used).min(out.len() - done);
            out[done..done + count].copy_from_slice(&self.ready[self.used..self.used + count]);
            (self.used, done) = (self.used + count, done + count)
        }
        Ok(())
    }
    fn step(&mut self, voice: &mut Voice) -> Result<()> {
        // How the last piece would have gone on
        let (mut on, mut near) = (vec![0.0; HALF * 2], vec![0.0; (HALF + MOVE as usize * 2) * 2]);
        let first = self.wanted.round() as i64 - MOVE;
        // The one that lies further back is read first, so that it never has to jump.
        if self.last + (HALF as i64) < first { voice.read(self.last + HALF as i64, &mut on)?; voice.read(first, &mut near)? } else { voice.read(first, &mut near)?; voice.read(self.last + HALF as i64, &mut on)? }
        let by = best(&on, &near);
        let new = &near[by * 2..(by + HALF) * 2];
        self.ready.clear();
        for i in 0..HALF { let part = 0.5 - 0.5 * ((i as f32 + 0.5) / HALF as f32 * std::f32::consts::PI).cos(); for side in 0..2 { self.ready.push(on[i * 2 + side] * (1.0 - part) + new[i * 2 + side] * part) } }
        self.used = 0;
        self.last = first + by as i64;
        self.wanted += HALF as f64 * self.speed;
        Ok(())
    }
}
/// Where in `near` it sounds the most like `on`.
fn best(on: &[f32], near: &[f32]) -> usize {
    let mono = |all: &[f32]| all.chunks(2).map(|two| two[0] + two[1]).collect::<Vec<f32>>();
    let (on, near) = (mono(on), mono(near));
    let like = |by: usize, step: usize| {
        let (mut same, mut size) = (0.0f32, 1e-6f32);
        for i in (0..on.len()).step_by(step) { let x = near[by + i]; same += x * on[i]; size += x * x }
        same / size.sqrt()
    };
    let middle = MOVE as usize;
    let most = near.len() - on.len();
    // Silence fits everywhere, and then nothing is moved.
    let mut found = (like(middle, 4) * 1.001 + 1e-9, middle);
    for by in (0..=most).step_by(4) { let now = like(by, 4); if now > found.0 { found = (now, by) } }
    let around = found.1.saturating_sub(3)..=(found.1 + 3).min(most);
    if found.1 == middle { return middle }
    around.map(|by| (like(by, 1), by)).max_by(|a, b| a.0.total_cmp(&b.0)).map_or(middle, |found| found.1)
}
