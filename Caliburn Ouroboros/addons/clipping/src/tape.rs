//! The last moments of a window, as finished video.
use std::collections::VecDeque;
use std::sync::Arc;
use windows::Win32::Media::MediaFoundation::IMFMediaType;
use windows::Win32::System::Performance::*;

/// Time in steps of 100 nanoseconds, like Windows gives it with pictures and sound.
pub const SECOND: i64 = 10_000_000;
pub fn now() -> i64 {
    static RATE: std::sync::LazyLock<i64> = std::sync::LazyLock::new(|| { let mut rate = 0; _ = unsafe { QueryPerformanceFrequency(&mut rate) }; rate.max(1) });
    let mut count = 0;
    _ = unsafe { QueryPerformanceCounter(&mut count) };
    (count as i128 * SECOND as i128 / *RATE as i128) as i64
}

/// How a video is written. It is only read after it was made, and its object may be used from every thread.
pub struct Format { pub wide: u32, pub high: u32, pub fps: u32, pub kind: IMFMediaType, /// What a player has to know before the first picture
    pub header: Vec<u8> }
unsafe impl Send for Format {}
unsafe impl Sync for Format {}
impl Format {
    /// Pictures of both can stand in one video, although they were not made in one go.
    fn fits(self: &Arc<Format>, other: &Arc<Format>) -> bool { Arc::ptr_eq(self, other) || (self.wide, self.high) == (other.wide, other.high) && !self.header.is_empty() && self.header == other.header }
}

/// One picture. `key` = it can be shown without the ones before.
#[derive(Clone)]
pub struct Piece { pub time: i64, pub key: bool, pub data: Arc<[u8]> }

/// Pictures that were made the same way.
#[derive(Clone)]
pub struct Part { pub format: Arc<Format>, pub pieces: VecDeque<Piece> }

#[derive(Default)]
pub struct Tape { pub parts: VecDeque<Part>, paused: bool, moved: Option<(i64, i64)> }

impl Tape {
    pub fn add(&mut self, format: &Arc<Format>, piece: Piece) {
        if self.paused && piece.key {
            let by = self.last().map_or(0, |last| (piece.time - SECOND / format.fps as i64 - last).max(0));
            for piece in self.parts.iter_mut().flat_map(|part| &mut part.pieces) { piece.time += by }
            (self.paused, self.moved) = (false, Some((by, piece.time)))
        }
        if self.paused { return }
        match self.parts.back_mut() {
            Some(part) if part.format.fits(format) => part.pieces.push_back(piece),
            _ => if piece.key { self.parts.push_back(Part { format: format.clone(), pieces: [piece].into() }) },
        }
    }
    /// No picture comes for a while. With the next one everything from before moves up to it, as if no time had passed.
    pub fn pause(&mut self) { self.paused = true }
    /// After a pause, once: how far everything moved, and when it went on.
    pub fn moved(&mut self) -> Option<(i64, i64)> { self.moved.take() }

    /// Forgets everything that is not needed to show this moment and the ones after it.
    pub fn forget_before(&mut self, time: i64) {
        while self.parts.len() > 1 && self.parts[1].pieces.front().is_some_and(|piece| piece.time <= time) { self.parts.pop_front(); }
        let Some(part) = self.parts.front_mut() else { return };
        while let Some(next) = part.pieces.iter().skip(1).position(|piece| piece.key) && part.pieces[next + 1].time <= time { part.pieces.drain(..=next); }
    }
    /// From the first to the last picture.
    pub fn long(&self) -> i64 { self.last().unwrap_or(0) - self.first().unwrap_or(0) }
    pub fn first(&self) -> Option<i64> { self.parts.front()?.pieces.front().map(|piece| piece.time) }
    pub fn last(&self) -> Option<i64> { self.parts.back()?.pieces.back().map(|piece| piece.time) }
    /// The newest picture that can be shown without the ones before.
    pub fn whole(&self) -> Option<i64> { self.parts.iter().rev().flat_map(|part| part.pieces.iter().rev()).find(|piece| piece.key).map(|piece| piece.time) }
    /// How much memory it takes
    pub fn size(&self) -> usize { self.parts.iter().flat_map(|part| &part.pieces).map(|piece| piece.data.len()).sum() }

    /// What is needed to show everything from one moment on. `inside` = nothing from before it, so it gets a little shorter instead of longer.
    pub fn cut(&self, from: i64, until: i64, inside: bool) -> Vec<Part> {
        let mut parts: Vec<Part> = self.parts.iter().map(|part| Part { format: part.format.clone(), pieces: part.pieces.iter().filter(|piece| piece.time <= until).cloned().collect() }).filter(|part| !part.pieces.is_empty()).collect();
        while parts.len() > 1 && parts[1].pieces[0].time <= from { parts.remove(0); }
        let Some(part) = parts.first_mut() else { return parts };
        let keys: Vec<usize> = (0..part.pieces.len()).filter(|i| part.pieces[*i].key).collect();
        let before = keys.iter().rev().find(|i| part.pieces[**i].time <= from).copied();
        let after = keys.iter().find(|i| part.pieces[**i].time >= from).copied();
        let start = if inside { after.or(before) } else { before.or(after) }.unwrap_or(0);
        part.pieces.drain(..start);
        // When nothing new came for long, for example while the PC slept, the clip doesn't get longer because of that. The last picture from before counts from here on.
        if let Some(last) = part.pieces.iter().rposition(|piece| piece.time <= from) && from - part.pieces[last].time > SECOND {
            let by = from - part.pieces[last].time;
            for piece in part.pieces.iter_mut().take(last + 1) { piece.time += by }
        }
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn format() -> Arc<Format> { unsafe { _ = windows::Win32::Media::MediaFoundation::MFStartup(windows::Win32::Media::MediaFoundation::MF_VERSION, 0); Arc::new(Format { wide: 16, high: 16, fps: 10, kind: windows::Win32::Media::MediaFoundation::MFCreateMediaType().unwrap(), header: vec![] }) } }
    fn fill(tape: &mut Tape, format: &Arc<Format>, times: std::ops::Range<i64>) { for time in times { tape.add(format, Piece { time: time * SECOND / 10, key: time % 20 == 0, data: vec![0; 10].into() }) } }
    fn times(parts: &[Part]) -> Vec<(i64, i64)> { parts.iter().map(|part| (part.pieces[0].time * 10 / SECOND, part.pieces.back().unwrap().time * 10 / SECOND)).collect() }

    #[test]
    fn keeps_only_what_is_needed() {
        let (mut tape, one, two) = (Tape::default(), format(), format());
        fill(&mut tape, &one, 5..100);
        assert_eq!(times(&tape.cut(0, i64::MAX, false)), [(20, 99)], "a video starts with a whole picture");
        tape.forget_before(5 * SECOND);
        assert_eq!(times(&tape.cut(0, i64::MAX, false)), [(40, 99)]);
        assert_eq!(times(&tape.cut(7 * SECOND, 9 * SECOND, false)), [(60, 90)], "a little more");
        assert_eq!(times(&tape.cut(7 * SECOND, 9 * SECOND, true)), [(80, 90)], "or a little less");

        fill(&mut tape, &two, 100..160);
        assert_eq!(times(&tape.cut(5 * SECOND, i64::MAX, false)), [(40, 99), (100, 159)], "both parts are needed");
        assert_eq!(times(&tape.cut(11 * SECOND, i64::MAX, false)), [(100, 159)]);
        tape.forget_before(11 * SECOND);
        assert_eq!((tape.parts.len(), tape.last()), (1, Some(159 * SECOND / 10)));
        tape.forget_before(99 * SECOND);
        assert_eq!(times(&tape.cut(0, i64::MAX, false)), [(140, 159)], "the newest pictures stay");
        assert_eq!(tape.size(), 200);
    }

    #[test]
    fn a_night_is_not_in_a_clip() {
        let (mut tape, one, two) = (Tape::default(), format(), format());
        fill(&mut tape, &one, 0..50);
        fill(&mut tape, &one, 288_000..288_050);
        let night = 28_800 * SECOND;
        assert_eq!(times(&tape.cut(night - 5 * SECOND, i64::MAX, false)), [(287_941, 288_049)], "the last picture stands still from the start of the clip on");
        assert_eq!(times(&tape.cut(night + SECOND, i64::MAX, false)), [(288_000, 288_049)]);
        fill(&mut tape, &two, 576_000..576_010);
        assert_eq!(times(&tape.cut(2 * night - 5 * SECOND, i64::MAX, false)), [(575_941, 575_950), (576_000, 576_009)], "also when the video is another one after that");
        assert_eq!(tape.whole(), Some(2 * night));
    }

    #[test]
    fn leaves_out_pauses() {
        let (mut tape, one, two) = (Tape::default(), format(), format());
        let same = |header: &[u8]| { let format = format(); Arc::new(Format { wide: 16, high: 16, fps: 10, kind: format.kind.clone(), header: header.into() }) };
        fill(&mut tape, &one, 0..50);
        tape.pause();
        fill(&mut tape, &two, 1050..1100);
        assert_eq!(times(&tape.cut(0, i64::MAX, false)), [(1010, 1059), (1060, 1099)], "it starts with the first whole picture, and the older ones end right before it");
        assert_eq!((tape.moved(), tape.moved()), (Some((101 * SECOND, 106 * SECOND)), None));
        fill(&mut tape, &two, 1100..1110);
        assert_eq!((times(&tape.cut(0, i64::MAX, false)), tape.moved()), (vec![(1010, 1059), (1060, 1109)], None), "after that it goes on as always");

        let mut tape = Tape::default();
        fill(&mut tape, &same(b"a"), 0..40);
        tape.pause();
        fill(&mut tape, &same(b"a"), 200..220);
        assert_eq!(times(&tape.cut(0, i64::MAX, false)), [(160, 219)], "the same kind of video goes on in the same part");
        tape.pause();
        fill(&mut tape, &same(b"b"), 300..310);
        assert_eq!(tape.parts.len(), 2);

        let mut tape = Tape::default();
        tape.pause();
        fill(&mut tape, &one, 20..30);
        assert_eq!((times(&tape.cut(0, i64::MAX, false)), tape.moved()), (vec![(20, 29)], Some((0, 2 * SECOND))), "nothing was there before");
    }
}
