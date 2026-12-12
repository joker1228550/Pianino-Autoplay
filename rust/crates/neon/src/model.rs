use pianino_midi::Song;
use pianino_preview::RATE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys(pub [u8; 3]);

impl Keys {
    pub fn parse(s: &str) -> Result<Self, &'static str> {
        let mut result = [0; 3];
        let mut names = s.split(',');
        for i in 0..3 {
            let n = names
                .next()
                .and_then(|v| v.strip_prefix('F'))
                .and_then(|v| v.parse::<u8>().ok())
                .filter(|n| (1..=24).contains(n))
                .ok_or("Укажите три клавиши F1–F24")?;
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
    pub fn command(self, key: usize, repeat: bool, modified: bool) -> Option<usize> {
        if repeat || modified {
            return None;
        }
        self.0.iter().position(|&n| key == 111 + usize::from(n))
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
        Self {
            notes,
            ends,
            channels,
            low,
            high,
        }
    }
    pub fn visible(&self, from: u64, until: u64) -> impl Iterator<Item = &Tone> {
        let left = self.ends.partition_point(|e| *e <= from);
        let right = self.notes.partition_point(|n| n.start < until);
        self.notes[left.min(right)..right]
            .iter()
            .filter(move |n| n.end > from && from < until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_modifiers_and_repeat() {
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
}
