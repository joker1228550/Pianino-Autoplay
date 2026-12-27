//! View-only pitch navigation. A viewport never owns a musical edit or history.

const PITCH_SPANS: [i32; 5] = [12, 24, 48, 96, 127];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub start: u64,
    pub stop: u64,
    pub low: i32,
    pub high: i32,
    // Keep the intended centre even when a wide view reaches MIDI 0/127.
    // Zooming back in must recover the same register, not drift to C4.
    pitch_centre: i32,
}

impl View {
    pub fn around_note(tick: u64, pitch: u8, ppq: u16) -> Self {
        let quarter = u64::from(ppq);
        let span = quarter * 8;
        let start = (tick.saturating_sub(quarter * 2) / quarter * quarter).min(u64::MAX - span);
        let low = (i32::from(pitch) - 12).clamp(0, 103);
        Self {
            start,
            stop: start + span,
            low,
            high: low + 24,
            pitch_centre: low * 2 + 24,
        }
    }

    pub fn pitch_span(self) -> i32 {
        self.high - self.low
    }

    /// Zoom about the chosen pitch centre. At MIDI 0/127 the viewport shifts
    /// just enough to retain the requested span, without inventing pitches.
    /// Odd spans choose the lower of the two possible half-semitone centres.
    pub fn zoom_pitch(self, closer: bool) -> Option<Self> {
        let current = self.pitch_span();
        let span = if closer {
            PITCH_SPANS.into_iter().rev().find(|&span| span < current)
        } else {
            PITCH_SPANS.into_iter().find(|&span| span > current)
        }?;
        let low = (self.pitch_centre - span)
            .div_euclid(2)
            .clamp(0, 127 - span);
        Some(Self {
            low,
            high: low + span,
            ..self
        })
    }

    /// The arrows move by an octave and retain the zoom. An explicit pan
    /// chooses the new visible centre, retiring any earlier edge-clamped anchor.
    pub fn pan_pitch(self, higher: bool) -> Option<Self> {
        let span = self.pitch_span();
        let low = (self.low + if higher { 12 } else { -12 }).clamp(0, 127 - span);
        (low != self.low).then_some(Self {
            low,
            high: low + span,
            pitch_centre: low * 2 + span,
            ..self
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn initial(low: i32, high: i32) -> View {
        View {
            start: u64::MAX - 300,
            stop: u64::MAX - 20,
            low,
            high,
            pitch_centre: low + high,
        }
    }

    #[test]
    fn octave_zoom_and_full_midi_range_keep_time_and_visible_centre() {
        let original = initial(48, 72);
        let close = original.zoom_pitch(true).unwrap();
        assert_eq!((close.low, close.high), (54, 66));
        assert_eq!(close.zoom_pitch(true), None);
        assert_eq!(close.zoom_pitch(false), Some(original));
        let wide = original.zoom_pitch(false).unwrap();
        assert_eq!((wide.low, wide.high), (36, 84));
        let wider = wide.zoom_pitch(false).unwrap();
        assert_eq!((wider.low, wider.high), (12, 108));
        let full = wider.zoom_pitch(false).unwrap();
        assert_eq!((full.low, full.high), (0, 127));
        assert_eq!(full.zoom_pitch(false), None);
        assert_eq!(full.pan_pitch(false), None);
        assert_eq!(full.pan_pitch(true), None);
        for view in [close, wide, wider, full] {
            assert_eq!((view.start, view.stop), (original.start, original.stop));
        }
    }

    #[test]
    fn zoom_edges_preserve_span_and_all_pitches_remain_in_midi_range() {
        let bottom = initial(0, 24).zoom_pitch(false).unwrap();
        assert_eq!((bottom.low, bottom.high), (0, 48));
        assert_eq!(bottom.zoom_pitch(true), Some(initial(0, 24)));
        let top = initial(103, 127).zoom_pitch(false).unwrap();
        assert_eq!((top.low, top.high), (79, 127));
        assert_eq!(top.zoom_pitch(true), Some(initial(103, 127)));
        for span in PITCH_SPANS {
            for low in 0..=127 - span {
                let view = initial(low, low + span);
                for closer in [false, true] {
                    let Some(next) = view.zoom_pitch(closer) else {
                        assert_eq!(span, if closer { 12 } else { 127 });
                        continue;
                    };
                    assert!(0 <= next.low && next.low < next.high && next.high <= 127);
                    assert_eq!((next.start, next.stop), (view.start, view.stop));
                    assert_eq!(next.pitch_span() < span, closer);
                    assert!(PITCH_SPANS.contains(&next.pitch_span()));
                    if next.low != 0 && next.high != 127 {
                        assert!((next.low + next.high - view.low - view.high).abs() <= 1);
                    }
                }
            }
        }
    }

    #[test]
    fn pan_keeps_each_zoom_and_stops_at_both_edges() {
        for span in PITCH_SPANS {
            let mut view = initial(0, span);
            assert_eq!(view.pan_pitch(false), None);
            while let Some(next) = view.pan_pitch(true) {
                assert!((1..=12).contains(&(next.low - view.low)));
                assert_eq!(next.pitch_span(), span);
                assert_eq!((next.start, next.stop), (view.start, view.stop));
                view = next;
            }
            assert_eq!(view.high, 127);
            while let Some(next) = view.pan_pitch(false) {
                assert!((1..=12).contains(&(view.low - next.low)));
                assert_eq!(next.pitch_span(), span);
                view = next;
            }
            assert_eq!((view.low, view.high), (0, span));
        }
    }

    #[test]
    fn full_range_zoom_roundtrip_recovers_each_original_register() {
        for low in 0..=103 {
            let original = initial(low, low + 24);
            let mut view = original;
            while let Some(wider) = view.zoom_pitch(false) {
                view = wider;
            }
            assert_eq!((view.low, view.high), (0, 127));
            while view.pitch_span() > 24 {
                view = view.zoom_pitch(true).unwrap();
            }
            assert_eq!(view, original);
        }
    }

    #[test]
    fn panning_after_an_edge_clamp_chooses_the_new_visible_centre() {
        let low = initial(0, 24)
            .zoom_pitch(false)
            .unwrap()
            .zoom_pitch(false)
            .unwrap();
        assert_eq!((low.low, low.high), (0, 96));
        let moved = low.pan_pitch(true).unwrap();
        assert_eq!((moved.low, moved.high), (12, 108));
        let zoomed = moved.zoom_pitch(true).unwrap();
        assert_eq!((zoomed.low, zoomed.high), (36, 84));

        let high = initial(103, 127)
            .zoom_pitch(false)
            .unwrap()
            .zoom_pitch(false)
            .unwrap();
        assert_eq!((high.low, high.high), (31, 127));
        let moved = high.pan_pitch(false).unwrap();
        assert_eq!((moved.low, moved.high), (19, 115));
        let zoomed = moved.zoom_pitch(true).unwrap();
        assert_eq!((zoomed.low, zoomed.high), (43, 91));
    }

    #[test]
    fn note_view_handles_midi_pitch_edges_and_final_tick_without_overflow() {
        for pitch in [0, 60, 127] {
            for tick in [0, 510, u64::MAX] {
                let view = View::around_note(tick, pitch, 480);
                assert_eq!(view.stop - view.start, 3840);
                assert!(view.low <= i32::from(pitch) && i32::from(pitch) <= view.high);
                assert_eq!(view.pitch_span(), 24);
            }
        }
    }
}
