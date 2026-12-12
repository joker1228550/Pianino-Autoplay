//! P06. Build sparse automation once per (port, channel), never per voice.
//! Integrating bend on the absolute timeline makes seeking deterministic
//! even after several bends inside a loop or a pedal-held release.
use crate::{Event, RELEASE};
use pianino_midi::{ControlMessage, Note, Song};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Segment {
    frame: u64,
    phase: f64,
    ratio: f64,
    gain: f32,
}

impl Segment {
    fn phase_at(self, frame: u64) -> f64 {
        self.phase + (frame - self.frame) as f64 * self.ratio
    }
}

pub(super) struct Curve(Vec<Segment>);

impl Default for Curve {
    fn default() -> Self {
        Self(vec![Segment {
            frame: 0,
            phase: 0.,
            ratio: 1.,
            gain: 1.,
        }])
    }
}

impl Curve {
    fn update(&mut self, frame: u64, channel: &Channel) {
        let last = self.0.last_mut().unwrap();
        let gain = f32::from(channel.volume) * f32::from(channel.expression) / (127. * 127.);
        // Both endpoints reach the selected range exactly. At MIDI center
        // the ratio is one, even after a sensitivity change under a note.
        let amount = f64::from(channel.bend) - 8192.;
        let wheel = amount / if amount < 0. { 8192. } else { 8191. };
        let range = f64::from(channel.semitones) + f64::from(channel.cents) / 100.;
        let ratio = (wheel * range / 12.).exp2();
        if last.ratio == ratio && last.gain == gain {
            return;
        }
        let next = Segment {
            frame,
            phase: last.phase_at(frame),
            ratio,
            gain,
        };
        if last.frame == frame {
            *last = next;
        } else {
            self.0.push(next);
        }
    }

    /// Scale bend timestamps along with notes, then reintegrate. Scaling
    /// an existing phase would also change the playback pitch.
    pub(super) fn retime(&mut self, map: impl Fn(u64) -> u64) {
        for i in 1..self.0.len() {
            let frame = map(self.0[i].frame);
            self.0[i].frame = frame;
            self.0[i].phase = self.0[i - 1].phase_at(frame);
        }
    }

    fn index(&self, frame: u64) -> usize {
        self.0.partition_point(|s| s.frame <= frame) - 1
    }

    pub(super) fn mix(&self, e: &Event<'_>, at: u64, samples: &mut [f32]) {
        let origin = self.0[self.index(e.start)].phase_at(e.start);
        let mut index = self.index(at);
        let mut segment = self.0[index];
        let mut next = self.0.get(index + 1).map_or(u64::MAX, |s| s.frame);
        for (i, sum) in samples.iter_mut().enumerate() {
            let t = at + i as u64;
            if t == next {
                index += 1;
                segment = self.0[index];
                next = self.0.get(index + 1).map_or(u64::MAX, |s| s.frame);
            }
            let env = (RELEASE - t.saturating_sub(e.off)) as f32 / RELEASE as f32;
            let age = segment.phase_at(t) - origin;
            *sum += e.voice.sample_at(age) * segment.gain * env * env;
        }
    }
}

struct Channel {
    index: usize,
    // Alternating down/up transitions in stable SMF order. A repeating
    // down message is not a new press and cannot cut an existing hold.
    pedal: Vec<(u64, u32)>,
    volume: u8,
    expression: u8,
    bend: u16,
    selector: [u8; 2],
    semitones: u8,
    cents: u8,
}

impl Channel {
    fn new(index: usize) -> Self {
        Self {
            index,
            pedal: Vec::new(),
            volume: 127,
            expression: 127,
            bend: 8192,
            selector: [127, 127],
            semitones: 2,
            cents: 0,
        }
    }

    fn set_pedal(&mut self, key: (u64, u32), down: bool) {
        if down != (self.pedal.len() % 2 != 0) {
            self.pedal.push(key);
        }
    }

    fn release(&self, n: &Note, end: u64) -> u64 {
        let key = (n.end_tick, n.release_order);
        let count = self.pedal.partition_point(|p| *p <= key);
        if count % 2 == 0 {
            n.end_tick
        } else {
            // No lift in the file: release at End of Track, then let the
            // full, unscaled 600 ms envelope run.
            self.pedal.get(count).map_or(end, |p| p.0)
        }
    }

    fn apply(&mut self, key: (u64, u32), msg: ControlMessage) {
        use ControlMessage::{Change, PitchBend};
        match msg {
            PitchBend(value) => self.bend = value,
            Change(7, v) => self.volume = v,
            Change(11, v) => self.expression = v,
            Change(64, v) => self.set_pedal(key, v >= 64),
            Change(101, v) => self.selector[0] = v,
            Change(100, v) => self.selector[1] = v,
            Change(98 | 99, _) => self.selector = [127, 127],
            Change(6, v) if self.selector == [0, 0] => self.semitones = v,
            Change(38, v) if self.selector == [0, 0] => self.cents = v,
            Change(121, _) => {
                self.set_pedal(key, false);
                self.bend = 8192;
                self.expression = 127;
                self.selector = [127, 127];
            }
            _ => {}
        }
    }
}

pub(super) struct Builder {
    channels: BTreeMap<(u8, u8), Channel>,
    curves: Vec<Curve>,
    end: u64,
}

impl Builder {
    pub(super) fn prepare(
        song: &Song,
        frame: impl Fn(u64) -> Result<u64, &'static str>,
    ) -> Result<Self, &'static str> {
        let mut channels = BTreeMap::new();
        // Route zero is shared by notes without automation.
        let mut curves = vec![Curve::default()];
        for c in song.controls() {
            let ch = channels.entry((c.port, c.channel)).or_insert_with(|| {
                curves.push(Curve::default());
                Channel::new(curves.len() - 1)
            });
            ch.apply((c.tick, c.prior_releases), c.message);
            curves[ch.index].update(frame(c.tick)?, ch);
        }
        Ok(Self {
            channels,
            curves,
            end: song.duration_ticks,
        })
    }

    pub(super) fn resolve(&self, n: &Note) -> (usize, u64) {
        self.channels
            .get(&(n.port, n.channel))
            .map_or((0, n.end_tick), |ch| (ch.index, ch.release(n, self.end)))
    }

    pub(super) fn finish(self) -> Vec<Curve> {
        self.curves
    }
}

#[cfg(test)]
mod tests;
