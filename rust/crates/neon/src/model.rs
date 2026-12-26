use pianino_midi::Song;
use pianino_preview::RATE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys(pub [u8; 3]);

impl Keys {
    pub fn parse(s: &str) -> Result<Self, &'static str> {
        let mut result = [0; 3];
        let mut names = s.split(',');
        for i in 0..3 {
            let entry = names.next();
            if entry == Some("-") {
                continue;
            }
            let n = entry
                .and_then(|v| v.strip_prefix('F'))
                .and_then(|v| v.parse::<u8>().ok())
                .filter(|n| (1..=24).contains(n))
                .ok_or("Укажите три клавиши F1–F24 или «−»")?;
            if result[..i].contains(&n) {
                return Err("Назначения клавиш совпадают");
            }
            result[i] = n;
        }
        if names.next().is_some() {
            return Err("Лишняя клавиша");
        }
        Ok(Self(result))
    }
    #[cfg(test)]
    pub fn command(self, key: usize, repeat: bool, modified: bool) -> Option<usize> {
        if repeat || modified {
            return None;
        }
        self.0
            .iter()
            .position(|&n| n != 0 && key == 111 + usize::from(n))
    }
}

#[derive(Clone, Copy)]
pub struct Tone {
    pub start: u64,
    pub end: u64,
    pub pitch: u8,
    pub voice: u8,
    pub velocity: u8,
}

/// Sorted starts and prefix maxima preserve long notes across the left edge.
pub struct Chart {
    pub notes: Vec<Tone>,
    ends: Vec<u64>,
    pub channels: [bool; 16],
    pub low: u8,
    pub high: u8,
}

impl Chart {
    pub fn new(song: &Song) -> Self {
        let time = |t| song.tempo_map.tick_to_frame(t, RATE).expect("preflight");
        let mut notes = Vec::with_capacity(song.notes.len());
        let mut ends = Vec::with_capacity(song.notes.len());
        let (mut low, mut high) = (127, 0);
        let mut channels = [false; 16];
        let mut last_end = 0;
        for n in &song.notes {
            channels[n.channel as usize] = true;
            let start = time(n.start_tick);
            let end = time(n.end_tick);
            low = low.min(n.pitch);
            high = high.max(n.pitch);
            last_end = last_end.max(end);
            notes.push(Tone {
                start,
                end,
                pitch: n.pitch,
                voice: n.channel,
                velocity: n.velocity,
            });
            ends.push(last_end);
        }
        if notes.is_empty() {
            low = 36;
            high = 96;
        }
        Self {
            notes,
            ends,
            channels,
            low,
            high,
        }
    }
    #[cfg(any(windows, test))]
    pub fn retime(&mut self, original: &[(u64, u64)], speed: u8, crop: std::ops::Range<u64>) {
        let mut last = 0;
        for ((n, end), &(on, off)) in self.notes.iter_mut().zip(&mut self.ends).zip(original) {
            n.start =
                pianino_preview::scaled_frame(on.clamp(crop.start, crop.end) - crop.start, speed);
            n.end =
                pianino_preview::scaled_frame(off.clamp(crop.start, crop.end) - crop.start, speed);
            last = last.max(n.end);
            *end = last;
        }
    }

    pub fn visible(&self, from: u64, until: u64) -> impl Iterator<Item = &Tone> {
        self.visible_indexed(from, until).map(|(_, note)| note)
    }

    /// Keep original note indices after the prefix-maxima interval lookup.
    /// A visibility filter must use the current Session assignment, including
    /// sustained notes that began before the viewport and folded unisons.
    pub fn visible_indexed(&self, from: u64, until: u64) -> impl Iterator<Item = (usize, &Tone)> {
        let left = self.ends.partition_point(|e| *e <= from);
        let right = self.notes.partition_point(|n| n.start < until);
        let left = left.min(right);
        self.notes[left..right]
            .iter()
            .enumerate()
            .filter(move |(_, n)| n.start < n.end && n.end > from && from < until)
            .map(move |(index, note)| (left + index, note))
    }

    /// Training::assign maps the current player's part to voice 0. Outside
    /// Assist voices are MIDI channels, all of which belong in the HUD.
    pub fn hud_notes(&self, from: u64, until: u64, assist: bool) -> impl Iterator<Item = &Tone> {
        self.visible(from, until)
            .filter(move |n| !assist || n.voice == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_modifiers_and_repeat() {
        assert_eq!(
            Keys::parse("-,-,-").unwrap().command(111, false, false),
            None
        );
        let keys = Keys::parse("F6,F4,F3").unwrap();
        assert_eq!(keys.command(117, false, false), Some(0));
        assert_eq!(keys.command(115, false, false), Some(1));
        assert_eq!(keys.command(114, false, false), Some(2));
        assert_eq!(keys.command(115, true, false), None);
        assert_eq!(keys.command(115, false, true), None);
        for bad in ["F2,F2,F4", "F2,F3", "F0,F2,F3", "F2,F3,F25", "F2,F3,F4,"] {
            assert!(Keys::parse(bad).is_err());
        }
    }
    #[test]
    fn display_covers_held_notes_and_excludes_release_edge() {
        let song = pianino_midi::parse(include_bytes!("../../../fixtures/neon-etude.mid")).unwrap();
        let chart = Chart::new(&song);
        assert!(chart.high > chart.low);
        for n in &chart.notes {
            assert!((chart.low..=chart.high).contains(&n.pitch));
            assert!(n.velocity > 0 && n.voice <= 15);
            assert!(chart.channels[n.voice as usize]);
            assert!(chart.visible(n.end - 1, n.end).any(|x| std::ptr::eq(x, n)));
            assert!(!chart.visible(n.end, n.end + 1).any(|x| std::ptr::eq(x, n)));
            assert!(!chart.visible(0, n.start).any(|x| std::ptr::eq(x, n)));
        }
    }

    #[test]
    fn assist_hud_follows_ownership_even_for_unisons_and_long_tails() {
        let tone = |start, end, voice| Tone {
            start,
            end,
            pitch: 60,
            voice,
            velocity: 90,
        };
        let mut chart = Chart {
            notes: vec![tone(0, 90, 1), tone(5, 30, 0), tone(40, 50, 1)],
            ends: vec![90, 90, 90],
            channels: [true; 16],
            low: 60,
            high: 60,
        };
        let starts = |c: &Chart, from, until, assist| {
            c.hud_notes(from, until, assist)
                .map(|n| n.start)
                .collect::<Vec<_>>()
        };
        assert_eq!(starts(&chart, 10, 45, true), [5]);
        assert!(starts(&chart, 30, 45, true).is_empty());
        assert_eq!(starts(&chart, 10, 45, false), [0, 5, 40]);
        assert_eq!(chart.visible(10, 45).count(), 3);
        chart.notes[2].voice = 0;
        assert!(starts(&chart, 30, 40, true).is_empty());
        assert_eq!(starts(&chart, 30, 45, true), [40]);
        chart.notes[2].voice = 1;
        assert!(starts(&chart, 30, 45, true).is_empty());
    }

    #[test]
    fn visible_note_indices_keep_source_ownership_after_sustain_and_viewport_clipping() {
        let tone = |start, end| Tone {
            start,
            end,
            pitch: 60,
            voice: 0,
            velocity: 85,
        };
        let chart = Chart {
            notes: vec![
                tone(0, 100),
                tone(5, 10),
                tone(20, 30),
                tone(20, 35),
                tone(110, 120),
            ],
            ends: vec![100, 100, 100, 100, 120],
            channels: [true; 16],
            low: 60,
            high: 60,
        };
        let indices = |from, until| {
            chart
                .visible_indexed(from, until)
                .map(|(index, note)| {
                    assert!(std::ptr::eq(note, &chart.notes[index]));
                    index
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(indices(25, 40), [0, 2, 3]);
        assert_eq!(indices(30, 40), [0, 3]);
        assert_eq!(indices(100, 115), [4]);
        assert!(indices(30, 30).is_empty());
        assert!(indices(120, 140).is_empty());
        let assigned = [false, true, true, false, true];
        let mut view = crate::score_parts::Visibility::default();
        view.toggle(crate::score_parts::Part::Program);
        assert_eq!(
            chart
                .visible_indexed(25, 40)
                .filter(|(index, _)| view.allows(assigned.get(*index).copied()))
                .map(|(index, _)| index)
                .collect::<Vec<_>>(),
            [2]
        );
    }
}

/// One stable range per song. The endpoints are always white keys.
#[derive(Clone, Copy)]
pub struct Keyboard {
    pub first: u8,
    pub last: u8,
    pub left: i32,
    pub span: i32,
}

#[derive(Debug)]
pub struct Key {
    pub x: i32,
    pub width: i32,
    pub black: bool,
}

impl Keyboard {
    pub fn new(low: u8, high: u8, left: i32, span: i32) -> Self {
        let first = low.min(36) / 12 * 12;
        let last = (high.max(84).div_ceil(12) * 12).min(127);
        Self {
            first,
            last,
            left,
            span,
        }
    }

    pub fn key(self, pitch: u8) -> Key {
        let white = |n: u8| {
            i32::from(n / 12) * 7 + [0, 0, 1, 1, 2, 3, 3, 4, 4, 5, 5, 6][usize::from(n % 12)]
        };
        let count = white(self.last) - white(self.first) + 1;
        let index = white(pitch) - white(self.first);
        let boundary = |idx: i32| self.left + self.span * idx / count;
        let start = boundary(index);
        let end = boundary(index + 1);
        let black = matches!(pitch % 12, 1 | 3 | 6 | 8 | 10);
        let (x, width) = if black {
            let width = (end - start) * 3 / 5;
            (end - width / 2, width)
        } else {
            (start, end - start - 2)
        };
        Key { x, width, black }
    }
}

#[cfg(test)]
mod keyboard_tests {
    use super::*;
    #[test]
    fn every_song_range_keeps_bass_and_treble_inside_the_frame() {
        for low in 0..=127 {
            for high in low..=127 {
                let keys = Keyboard::new(low, high, 54, 742);
                assert!(keys.first <= low && keys.last >= high);
                assert!(!keys.key(keys.first).black && !keys.key(keys.last).black);
                let mut previous = 0;
                for pitch in keys.first..=keys.last {
                    let k = keys.key(pitch);
                    assert!(k.width > 0 && k.x >= 54 && k.x + k.width <= 796);
                    let centre = k.x + k.width / 2;
                    assert!(centre > previous);
                    previous = centre;
                }
            }
        }
    }

    #[test]
    fn etude_shows_notes_below_middle_keyboard_range() {
        let song = pianino_midi::parse(include_bytes!("../../../fixtures/neon-etude.mid")).unwrap();
        let chart = Chart::new(&song);
        let keys = Keyboard::new(chart.low, chart.high, 0, 1080);
        assert!(chart.low < 36);
        assert!(
            chart
                .notes
                .iter()
                .all(|n| (keys.first..=keys.last).contains(&n.pitch))
        );
        assert!(keys.key(30).black);
        assert!(!keys.key(35).black);
    }
}
