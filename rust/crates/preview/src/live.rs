//! Single producer (the active local window), single consumer (the mixer).
//! No locks, allocation or device calls during render. The scoring path is
//! deliberately absent: only physical edges accepted by the window enter here.
use crate::{Bank, Event, MAX_VOICES, Preview, RATE, RELEASE, Tone, Voice};
use std::sync::{
    Arc, OnceLock,
    atomic::{
        AtomicBool, AtomicU64, AtomicUsize,
        Ordering::{AcqRel, Acquire, Relaxed, Release},
    },
};

const SLOTS: usize = 256;

/// A one-shot request, shared only by the two ends of a manual session.
/// The mixer replaces the request with the frame after the final release.
/// The transport waits for that frame to leave the device queue.
#[derive(Default)]
pub struct ManualEnd(AtomicU64);
const FINAL_HOLD: u64 = RATE as u64 * 3 / 10;

impl ManualEnd {
    pub fn request(&self) {
        let _ = self.0.compare_exchange(0, 1, Release, Relaxed);
    }

    pub fn requested(&self) -> bool {
        self.0.load(Acquire) != 0
    }

    pub fn drained(&self, played: u64) -> bool {
        let end = self.0.load(Acquire);
        end > 1 && played >= end
    }
}

impl<'a> Preview<'a> {
    /// A keyboard monitor has no backing events. Its output clock can keep
    /// running while the player's musical cursor waits on a single chord.
    pub fn manual(
        bank: &'a Bank,
        input: Receiver,
        finish: Arc<ManualEnd>,
        tone: Tone,
    ) -> Result<Self, &'static str> {
        let mut monitor = Monitor::new(input, &[], bank, 0)?;
        monitor.finish = Some(finish);
        if tone == Tone::Expressive {
            for voice in &mut monitor.timbres {
                voice.shape_velocity(80);
            }
        }
        Ok(Self {
            window: Default::default(),
            monitor: Some(monitor),
            plan: Vec::new(),
            active: Vec::new(),
            next: 0,
            // Reserve the low byte in the desktop snapshot for its state.
            // No buffer or data structure is sized from this upper bound.
            duration: u64::MAX >> 8,
            position: 0,
            state: crate::State::Ready,
            guard_peaks: true,
            clipped: 0,
            shortened: (0, 0),
            gain: 1.,
            curves: Vec::new(),
        })
    }
}

struct Shared {
    // High bits reserve every frame up to (exclusive) the end of the current
    // mix block. Bit 0 identifies the published page of note assignments.
    horizon: AtomicU64,
    owners: [Vec<AtomicBool>; 2],
    starts: OnceLock<Vec<u64>>,
    entries: [AtomicU64; SLOTS],
    posted: AtomicUsize,
    consumed: AtomicUsize,
    reset: AtomicU64,
}

/// Not Clone. The UI is the only writer of keys and future assignments.
pub struct Input(Arc<Shared>);
/// Transfer this end to one audio worker before opening the device.
pub struct Receiver(Arc<Shared>);

pub fn channel(human: &[bool]) -> (Input, Receiver) {
    let shared = Arc::new(Shared {
        horizon: AtomicU64::new(0),
        owners: std::array::from_fn(|_| human.iter().copied().map(AtomicBool::new).collect()),
        starts: OnceLock::new(),
        entries: std::array::from_fn(|_| AtomicU64::new(0)),
        posted: AtomicUsize::new(0),
        consumed: AtomicUsize::new(0),
        reset: AtomicU64::new(0),
    });
    (Input(shared.clone()), Receiver(shared))
}

impl Input {
    pub fn committed(&self) -> u64 {
        self.0.horizon.load(Acquire) >> 1
    }

    /// Stage only the changed suffix. A single atomic publication either
    /// commits the entire change before the mixer reaches it or rolls it back.
    /// On return both pages agree, ready for the next adaptation.
    pub fn reassign(&mut self, first: usize, human: &[bool]) -> bool {
        let s = &*self.0;
        let Some(&start) = s.starts.get().and_then(|v| v.get(first)) else {
            return false;
        };
        let state = s.horizon.load(Acquire);
        if start <= state >> 1 || human.is_empty() || human.len() > s.owners[0].len() - first {
            return false;
        }
        let page = (state & 1) as usize;
        let range = first..first + human.len();
        let old = &s.owners[page][range.clone()];
        let new = &s.owners[page ^ 1][range];
        for (slot, &value) in new.iter().zip(human) {
            slot.store(value, Relaxed);
        }
        let changed = s
            .horizon
            .fetch_update(AcqRel, Acquire, |v| (start > v >> 1).then_some(v ^ 1))
            .is_ok();
        let (from, to) = if changed { (new, old) } else { (old, new) };
        for (src, dst) in from.iter().zip(to) {
            dst.store(src.load(Relaxed), Relaxed);
        }
        changed
    }

    /// A burst beyond the bounded queue silences the monitor. An overflowing
    /// release must never leave a sounding key behind.
    pub fn note(&mut self, pitch: u8, down: bool) {
        if pitch > 127 {
            return;
        }
        let s = &*self.0;
        let write = s.posted.load(Relaxed);
        if write.wrapping_sub(s.consumed.load(Acquire)) >= SLOTS {
            self.silence();
            return;
        }
        let edge = u64::from(pitch) | (u64::from(down) << 7);
        s.entries[write % SLOTS].store(s.reset.load(Relaxed) | edge, Relaxed);
        s.posted.store(write.wrapping_add(1), Release);
    }

    pub fn silence(&mut self) {
        self.0.reset.fetch_add(256, Release);
    }
}

struct Playing {
    pitch: u8,
    start: u64,
    off: Option<u64>,
}

pub(crate) struct Monitor<'a> {
    shared: Arc<Shared>,
    timbres: Vec<Voice<'a>>,
    voices: Vec<Playing>,
    generation: u64,
    reserved: u64,
    page: usize,
    finish: Option<Arc<ManualEnd>>,
}

impl<'a> Monitor<'a> {
    pub fn new(
        receiver: Receiver,
        events: &[Event<'a>],
        bank: &'a Bank,
        origin: u64,
    ) -> Result<Self, &'static str> {
        let shared = receiver.0;
        if shared.owners[0].len() != events.len() {
            return Err("practice assignments do not match MIDI");
        }
        let _ = shared.starts.set(
            events
                .iter()
                .map(|e| e.start.saturating_sub(origin))
                .collect(),
        );
        Ok(Self {
            shared,
            timbres: (0..=127).map(|p| bank.voice(p, 80).unwrap()).collect(),
            voices: Vec::with_capacity(MAX_VOICES),
            generation: 0,
            reserved: 0,
            page: 0,
            finish: None,
        })
    }

    pub fn human(&self, index: usize) -> bool {
        self.shared.owners[self.page][index].load(Relaxed)
    }

    /// Rewind only the rendered output. Discard held notes and pre-pause taps.
    /// Already rendered assignments remain committed even across a rewind.
    pub fn clear(&mut self) {
        self.voices.clear();
        self.shared
            .consumed
            .store(self.shared.posted.load(Acquire), Release);
    }

    pub fn begin_block(&mut self, at: u64, end: u64) {
        let delta = end.saturating_sub(self.reserved);
        self.reserved = self.reserved.max(end);
        let s = &*self.shared;
        self.page = (s.horizon.fetch_add(delta << 1, AcqRel) & 1) as usize;
        // Acquire before snapshotting the queue so the last key-down always
        // belongs to this block or an earlier one, even on weakly ordered CPUs.
        let finishing = self.finish.as_ref().filter(|f| f.0.load(Acquire) == 1);
        let mut cursor = s.consumed.load(Relaxed);
        let write = s.posted.load(Acquire);
        let current = s.reset.load(Acquire);
        if self.generation != current {
            self.generation = current;
            self.voices.clear();
        }
        while cursor != write {
            let word = s.entries[cursor % SLOTS].load(Relaxed);
            cursor = cursor.wrapping_add(1);
            if word & !255 != current {
                continue;
            }
            let pitch = (word & 127) as u8;
            let down = word & 128 != 0;
            if let Some(held) = self
                .voices
                .iter_mut()
                .find(|v| v.pitch == pitch && v.off.is_none_or(|off| off > at))
            {
                if !down {
                    held.off = Some(at);
                }
            } else if down {
                if self.voices.len() == MAX_VOICES {
                    // Keep held keys ahead of the oldest released tail.
                    let Some(index) = self.voices.iter().position(|v| v.off.is_some()) else {
                        continue;
                    };
                    self.voices.remove(index);
                }
                self.voices.push(Playing {
                    pitch,
                    start: at,
                    off: None,
                });
            }
        }
        if let Some(finish) = finishing {
            let off = at + FINAL_HOLD;
            for voice in &mut self.voices {
                voice.off.get_or_insert(off);
            }
            finish.0.store(off + RELEASE, Release);
        }
        s.consumed.store(cursor, Release);
    }

    pub fn mix(&mut self, at: u64, samples: &mut [f32]) {
        self.voices
            .retain(|v| v.off.is_none_or(|off| off + RELEASE > at));
        for v in &self.voices {
            let tone = self.timbres[v.pitch as usize];
            let off = v.off.unwrap_or(u64::MAX);
            for (i, sum) in samples.iter_mut().enumerate() {
                let t = at + i as u64;
                let decay = t.saturating_sub(off);
                if decay >= RELEASE {
                    break;
                }
                let gain = (RELEASE - decay) as f32 / RELEASE as f32;
                *sum += tone.sample(t - v.start) * gain * gain;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bank::test_bank, scaled_frame};
    use std::fmt::Write;

    #[test]
    fn manual_waits_without_backing_or_song_time_limit_and_finishes_on_played_audio() {
        let bank = test_bank();
        let mut block = [9; 512];
        let (mut keys, rx) = channel(&[]);
        let end = Arc::new(ManualEnd::default());
        let mut p = Preview::manual(&bank, rx, end.clone(), Tone::Classic).unwrap();
        p.play();
        for position in [0, RATE as u64 * 600, RATE as u64 * 3600 * 8] {
            p.seek(position).unwrap();
            assert_eq!(p.render(&mut block), block.len());
            assert_eq!(block, [0; 512]);
            assert_eq!(keys.committed(), position + 512);
        }
        let start = p.status().position;
        let len = FINAL_HOLD + RELEASE;
        keys.note(60, true);
        keys.note(72, true);
        end.request();
        assert!(end.requested());
        assert!(!end.drained(start + len));
        let mut tail = vec![0; len as usize + block.len()];
        for slice in tail.chunks_mut(377) {
            p.render(slice);
            end.request(); // a duplicate must never extend the tail
        }
        assert!(!end.drained(start + len - 1));
        assert!(end.drained(start + len));
        assert!(tail[0] > 0);
        assert!(tail[RELEASE as usize..len as usize].iter().any(|&x| x != 0));
        assert!(tail[len as usize..].iter().all(|&x| x == 0));
        assert_eq!(p.clipped(), 0);
    }

    #[test]
    fn manual_release_before_deadline_and_focus_reset_leave_no_held_keys() {
        let bank = test_bank();
        for tone in [Tone::Classic, Tone::Expressive] {
            let (mut keys, rx) = channel(&[]);
            let end = Arc::new(ManualEnd::default());
            let mut p = Preview::manual(&bank, rx, end.clone(), tone).unwrap();
            p.play();
            let mut block = [0; 256];
            keys.note(61, true);
            p.render(&mut block);
            assert!(block[0] > 0);
            keys.silence();
            p.render(&mut block);
            assert_eq!(block, [0; 256]);
            keys.note(60, true);
            end.request();
            p.render(&mut block);
            assert!(block[0] > 0);
            keys.note(60, false);
            p.render(&mut vec![0; RELEASE as usize]);
            p.render(&mut block);
            assert_eq!(block, [0; 256]);
            assert!(!end.drained(keys.committed()));
        }
    }

    #[test]
    fn speed_scales_both_edges_on_the_same_frame_clock() {
        let song = pianino_midi::parse(include_bytes!("../../../fixtures/dettato.mid")).unwrap();
        let bank = test_bank();
        let reference = Preview::prepare(&song, &bank).unwrap();
        for speed in [50, 70, 85, 100] {
            let scaled = Preview::prepare_at(&song, &bank, speed, None).unwrap();
            for (a, b) in reference.plan.iter().zip(&scaled.plan) {
                let rounded = |t: u64| (t as f64 * 100.0 / f64::from(speed)).round() as u64;
                assert_eq!((b.start, b.off), (rounded(a.start), rounded(a.off)));
            }
        }
        let (_, wrong_len) = channel(&[true, false]);
        assert!(Preview::prepare_at(&song, &bank, 100, Some(wrong_len)).is_err());
        assert!(Preview::prepare_at(&song, &bank, 80, None).is_err());
    }

    #[test]
    fn held_note_duplicate_release_quick_tap_and_flush_are_audible_exactly_once() {
        let song = pianino_midi::parse(include_bytes!("../../../fixtures/dettato.mid")).unwrap();
        let bank = test_bank();
        let (mut keys, receiver) = channel(&vec![true; song.notes.len()]);
        let mut p = Preview::prepare_at(&song, &bank, 100, Some(receiver)).unwrap();
        p.play();
        let mut block = [0; 128];
        let tone = bank.voice(60, 80).unwrap();
        let reference = |t| (tone.sample(t) * 0.65 * 32767.0).round() as i16;
        keys.note(60, true);
        for i in 0..2 {
            keys.note(60, true);
            p.render(&mut block);
            assert_eq!(
                block,
                std::array::from_fn(|j| reference((128 * i + j) as u64))
            );
        }
        keys.note(60, false);
        keys.note(60, false);
        let mut tail = vec![7; RELEASE as usize + 512];
        p.render(&mut tail);
        assert_eq!(tail[0], reference(256));
        assert!(tail[RELEASE as usize..].iter().all(|&s| s == 0));
        keys.note(60, true);
        keys.note(60, false);
        p.render(&mut block);
        assert_eq!(block[0], reference(0));
        keys.note(62, true);
        keys.silence();
        p.render(&mut block);
        assert_eq!(block, [0; 128]);
        keys.note(60, true);
        p.render(&mut block);
        assert_eq!(block[0], reference(0));
        // Even a release beyond a full queue cannot hang an earlier voice.
        for _ in 0..SLOTS {
            keys.note(60, true);
        }
        keys.note(60, false);
        p.render(&mut block);
        assert_eq!(block, [0; 128]);
        keys.note(60, true);
        p.stop();
        p.play();
        p.render(&mut block);
        assert_eq!(block, [0; 128]);
    }

    #[test]
    fn changed_accompaniment_matches_an_independent_render_at_all_speeds() {
        let song = pianino_midi::parse(include_bytes!("../../../fixtures/neon-etude.mid")).unwrap();
        let bank = test_bank();
        let base = Preview::prepare(&song, &bank).unwrap();
        let a = base.plan.partition_point(|n| n.start < u64::from(RATE) * 6);
        let b = base
            .plan
            .partition_point(|n| n.start < u64::from(RATE) * 12);
        assert!(0 < a && a < b && b < song.notes.len());
        let mut backing = song.clone();
        backing.notes.drain(a..b);
        let mut log = String::from(
            "fixture,bank,hz,speed_pct,frames,initial_piano,switch1_frame,switch1_index,switch2_frame,switch2_index,final_human,final_piano,changed_samples,reference_mismatches,clipped\n",
        );
        for speed in [50, 70, 85, 100] {
            let duration = scaled_frame(base.status().duration, speed);
            let first = scaled_frame(u64::from(RATE), speed) as usize;
            let second = scaled_frame(u64::from(RATE) * 7, speed) as usize;
            let (mut keys, rx) = channel(&vec![false; song.notes.len()]);
            let mut mix = Preview::prepare_at(&song, &bank, speed, Some(rx)).unwrap();
            mix.pad_to(duration).unwrap();
            let mut actual = vec![0; duration as usize];
            mix.play();
            mix.render(&mut actual[..first]);
            assert_eq!(keys.committed(), first as u64);
            assert!(!keys.reassign(0, &[true]));
            assert!(!keys.reassign(a, &[]));
            assert!(!keys.reassign(a, &vec![false; song.notes.len()]));
            assert!(keys.reassign(a, &vec![true; song.notes.len() - a]));
            mix.render(&mut actual[first..second]);
            assert_eq!(keys.committed(), second as u64);
            assert!(!keys.reassign(a, &[false]));
            assert!(keys.reassign(b, &vec![false; song.notes.len() - b]));
            mix.render(&mut actual[second..]);
            assert_eq!(keys.committed(), duration);

            let count_diff = |source| {
                let mut p = Preview::prepare_at(source, &bank, speed, None).unwrap();
                p.pad_to(duration).unwrap();
                p.play();
                let mut pcm = vec![0; actual.len()];
                for chunk in pcm.chunks_mut(997) {
                    p.render(chunk);
                }
                pcm.iter().zip(&actual).filter(|(x, y)| x != y).count()
            };
            let mismatches = count_diff(&backing);
            let changed = count_diff(&song);
            assert_eq!(mismatches, 0);
            assert!(changed > 0);
            assert_eq!(mix.clipped(), 0);
            writeln!(
                log,
                "neon-etude.mid,synthetic-PNPIANO1,{RATE},{speed},{duration},{},{first},{a},{second},{b},{},{},{changed},{mismatches},{}",
                song.notes.len(), b - a, backing.notes.len(), mix.clipped()
            ).unwrap();
        }
        if let Some(path) = std::env::var_os("PIANINO_AUDIO_REPORT") {
            std::fs::write(path, log).unwrap();
        }
    }
}
