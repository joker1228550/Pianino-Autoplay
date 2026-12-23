//! P06. Build sparse automation once per (port, channel), never per voice.
//! Integrating bend on the absolute timeline makes seeking deterministic
//! even after several bends inside a loop or a pedal-held release.
use crate::Event;
use pianino_midi::{ControlMessage, Note, Song};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Segment {
    frame: u64,
    phase: f64,
    ratio: f64,
    gain: f32,
    pan: [f32; 2],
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
            pan: [1.; 2],
        }])
    }
}

impl Curve {
    fn update(&mut self, frame: u64, channel: &Channel) {
        let last = self.0.last_mut().unwrap();
        let gain = f32::from(channel.volume) * f32::from(channel.expression) / (127. * 127.);
        let pan = channel.pan();
        // Both endpoints reach the selected range exactly. At MIDI center
        // the ratio is one, even after a sensitivity change under a note.
        let amount = f64::from(channel.bend) - 8192.;
        let wheel = amount / if amount < 0. { 8192. } else { 8191. };
        let range = f64::from(channel.semitones) + f64::from(channel.cents) / 100.;
        let ratio = (wheel * range / 12.).exp2();
        if last.ratio == ratio && last.gain == gain && last.pan == pan {
            return;
        }
        let next = Segment {
            frame,
            phase: last.phase_at(frame),
            ratio,
            gain,
            pan,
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

    pub(super) fn mix(
        &self,
        e: &mut Event<'_>,
        at: u64,
        samples: &mut [f32],
        mut right: Option<&mut [f32]>,
    ) {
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
            let env = e.envelope(t);
            let age = segment.phase_at(t) - origin;
            let value = e.voice.sample(age, t - e.start) * segment.gain * env * env;
            if let Some(right) = right.as_deref_mut() {
                *sum += value * segment.pan[0];
                right[i] += value * segment.pan[1];
            } else {
                *sum += value;
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Edge {
    tick: u64,
    attacks: u32,
    releases: u32,
    order: u32,
}

impl Edge {
    fn release_key(self) -> (u64, u32) {
        (self.tick, self.releases)
    }
    fn position(self) -> (u64, u32) {
        (self.tick, self.order)
    }
}

struct Channel {
    index: usize,
    // Alternating down/up transitions in stable SMF order. A repeating
    // down message is not a new press and cannot cut an existing hold.
    pedal: Vec<Edge>,
    sostenuto: Vec<Edge>,
    volume: u8,
    expression: u8,
    pan: u8,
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
            sostenuto: Vec::new(),
            volume: 127,
            expression: 127,
            pan: 64,
            bend: 8192,
            selector: [127, 127],
            semitones: 2,
            cents: 0,
        }
    }

    fn set_pedal(&mut self, key: Edge, down: bool) {
        if down != (self.pedal.len() % 2 != 0) {
            self.pedal.push(key);
        }
    }

    fn set_sostenuto(&mut self, key: Edge, down: bool) {
        if down != (self.sostenuto.len() % 2 != 0) {
            self.sostenuto.push(key);
        }
    }

    fn pan(&self) -> [f32; 2] {
        // Equal-power balance, normalized to the existing unity/unity center.
        // The two halves meet at CC10=64; 0/127 reach the exact endpoints.
        use std::f64::consts::{FRAC_PI_4, SQRT_2};
        match self.pan {
            0 => [SQRT_2 as f32, 0.],
            64 => [1.; 2],
            127 => [0., SQRT_2 as f32],
            pan => {
                let angle = if pan < 64 {
                    f64::from(pan) / 64. * FRAC_PI_4
                } else {
                    FRAC_PI_4 + f64::from(pan - 64) / 63. * FRAC_PI_4
                };
                [(angle.cos() * SQRT_2) as f32, (angle.sin() * SQRT_2) as f32]
            }
        }
    }

    fn release(&self, n: &Note, end: u64) -> u64 {
        let key = (n.end_tick, n.release_order);
        let end = (end, u32::MAX);
        let count = self.pedal.partition_point(|p| p.release_key() <= key);
        let sustain = (count % 2 != 0).then(|| self.pedal.get(count).map_or(end, |p| p.position()));
        let count = self.sostenuto.partition_point(|p| p.release_key() <= key);
        let captured = count % 2 != 0 && {
            let down = self.sostenuto[count - 1];
            (down.tick, down.attacks) > (n.start_tick, n.attack_order)
        };
        if !captured {
            return sustain.map_or(n.end_tick, |p| p.0);
        }
        let held = self.sostenuto.get(count).map_or(end, |p| p.position());
        let until = sustain.map_or(held, |p| p.max(held));
        // Sustain may have been pressed while the captured note was held by
        // sostenuto. Preserve controller order even when both lift/press at
        // the same tick without an intervening note-off.
        let count = self.pedal.partition_point(|p| p.position() <= until);
        if count % 2 != 0 {
            self.pedal.get(count).map_or(end.0, |p| p.tick)
        } else {
            until.0
        }
    }

    fn apply(&mut self, key: Edge, msg: ControlMessage) {
        use ControlMessage::{Change, PitchBend};
        match msg {
            PitchBend(value) => self.bend = value,
            Change(7, v) => self.volume = v,
            Change(10, v) => self.pan = v,
            Change(11, v) => self.expression = v,
            Change(64, v) => self.set_pedal(key, v >= 64),
            Change(66, v) => self.set_sostenuto(key, v >= 64),
            Change(101, v) => self.selector[0] = v,
            Change(100, v) => self.selector[1] = v,
            Change(98 | 99, _) => self.selector = [127, 127],
            Change(6, v) if self.selector == [0, 0] => self.semitones = v,
            Change(38, v) if self.selector == [0, 0] => self.cents = v,
            Change(121, _) => {
                self.set_pedal(key, false);
                self.set_sostenuto(key, false);
                self.bend = 8192;
                self.expression = 127;
                self.selector = [127, 127];
            }
            // The local PCM model has no aftertouch response. Keep these
            // typed messages available to the explicit MIDI-output path.
            ControlMessage::ChannelPressure(_) | ControlMessage::PolyPressure(_, _) => {}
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
        Self::prepare_with(song, frame, true)
    }

    /// Keep the very same pedal/controller state machine and validate every
    /// timestamp, but omit render-only gain, pan and bend curve allocation.
    pub(super) fn prepare_timing(
        song: &Song,
        frame: impl Fn(u64) -> Result<u64, &'static str>,
    ) -> Result<Self, &'static str> {
        Self::prepare_with(song, frame, false)
    }

    fn prepare_with(
        song: &Song,
        frame: impl Fn(u64) -> Result<u64, &'static str>,
        render: bool,
    ) -> Result<Self, &'static str> {
        let mut channels = BTreeMap::new();
        // Route zero is shared by notes without automation.
        let mut curves = if render {
            vec![Curve::default()]
        } else {
            Vec::new()
        };
        for (order, c) in song.controls().iter().enumerate() {
            let ch = channels.entry((c.port, c.channel)).or_insert_with(|| {
                if render {
                    curves.push(Curve::default());
                }
                Channel::new(curves.len().saturating_sub(1))
            });
            ch.apply(
                Edge {
                    tick: c.tick,
                    attacks: c.prior_attacks,
                    releases: c.prior_releases,
                    order: order as u32,
                },
                c.message,
            );
            let at = frame(c.tick)?;
            if render {
                curves[ch.index].update(at, ch);
            }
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
