//! Bounded offline stereo envelope of the actual native synthesizer.
//! No output device, generated approximation or temporary PCM archive.
use crate::{BankSelection, Preview, Tone, bank::Bank};
use pianino_midi::Song;
use std::sync::atomic::{AtomicBool, Ordering};

pub const MAX_BINS: usize = 512;
const BLOCK: usize = 2048;
const CANCELLED: &str = "Построение волны отменено.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peak {
    pub min: i16,
    pub max: i16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    pub frames: u64,
    pub frames_per_bin: u64,
    pub bins: Vec<Peak>,
}

impl Envelope {
    /// Conservative extrema of measured bins overlapping this time column.
    /// The final (possibly short) bin is positioned by actual frame bounds.
    /// No finer-grained PCM values are fabricated at zoomed widths.
    pub fn column(&self, index: usize, columns: usize) -> Option<Peak> {
        if columns == 0 || index >= columns || self.frames == 0 || self.frames_per_bin == 0 {
            return None;
        }
        let total = u128::from(self.frames);
        let width = columns as u128;
        let start = total * index as u128 / width;
        let end = (total * (index as u128 + 1)).div_ceil(width);
        let size = u128::from(self.frames_per_bin);
        let first = usize::try_from(start / size).ok()?;
        let last = usize::try_from(end.div_ceil(size))
            .ok()?
            .min(self.bins.len());
        let mut peaks = self.bins.get(first..last)?.iter().copied();
        let initial = peaks.next()?;
        Some(peaks.fold(initial, |a, b| Peak {
            min: a.min.min(b.min),
            max: a.max.max(b.max),
        }))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub tone: Tone,
    pub bank: BankSelection,
    pub gain: f32,
    pub duration: u64,
}

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

pub fn measure(
    song: &Song,
    bank: &Bank,
    options: Options,
    cancel: &AtomicBool,
) -> Result<Envelope, String> {
    check(cancel)?;
    let mut preview =
        Preview::prepare_selected_bank(song, bank, 100, None, None, options.tone, options.bank)
            .map_err(str::to_owned)?;
    preview.pad_to(options.duration).map_err(str::to_owned)?;
    preview.set_gain(options.gain);
    let frames = preview.status().duration;
    if frames == 0 || frames != options.duration {
        return Err("Длительность волны не совпадает с текущей партией.".into());
    }
    check(cancel)?;
    let frames_per_bin = frames.div_ceil(MAX_BINS as u64);
    let count = frames.div_ceil(frames_per_bin) as usize;
    let mut bins = vec![
        Peak {
            min: i16::MAX,
            max: i16::MIN,
        };
        count
    ];
    let mut pcm = [0i16; BLOCK * 2];
    let mut at = 0;
    preview.play();
    while at < frames {
        check(cancel)?;
        let wanted = (frames - at).min(BLOCK as u64) as usize;
        let got = preview
            .render_stereo(&mut pcm[..wanted * 2])
            .map_err(str::to_owned)?;
        if got != wanted {
            return Err("Синтезатор вернул неполный блок PCM.".into());
        }
        let mut from = 0usize;
        while from < got {
            let index = (at / frames_per_bin) as usize;
            let available = frames_per_bin - at % frames_per_bin;
            let take = available.min((got - from) as u64) as usize;
            let chunk = &pcm[from * 2..(from + take) * 2];
            let peak = &mut bins[index];
            for &sample in chunk {
                peak.min = peak.min.min(sample);
                peak.max = peak.max.max(sample);
            }
            at += take as u64;
            from += take;
        }
    }
    check(cancel)?;
    Ok(Envelope {
        frames,
        frames_per_bin,
        bins,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::test_bank;

    fn song() -> Song {
        pianino_midi::parse(
            b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x50\x60\x80\x3c\0\0\xff\x2f\0",
        )
        .unwrap()
    }

    #[test]
    fn display_columns_use_frame_boundaries_and_preserve_extrema() {
        let peaks = vec![
            Peak { min: -10, max: 11 },
            Peak { min: -20, max: 21 },
            Peak { min: -30, max: 31 },
        ];
        let report = Envelope {
            frames: 7,
            frames_per_bin: 3,
            bins: peaks.clone(),
        };
        let expected = [
            peaks[0], peaks[0], peaks[0], peaks[1], peaks[1], peaks[1], peaks[2],
        ];
        for (index, peak) in expected.into_iter().enumerate() {
            assert_eq!(report.column(index, 7), Some(peak));
        }
        assert_eq!(report.column(0, 1), Some(Peak { min: -30, max: 31 }));
        assert_eq!(report.column(0, 2), Some(Peak { min: -20, max: 21 }));
        assert_eq!(report.column(1, 2), Some(Peak { min: -30, max: 31 }));
        assert_eq!(report.column(13, 14), Some(peaks[2]));
        assert_eq!(report.column(7, 7), None);
        assert_eq!(report.column(0, 0), None);
        assert_eq!(
            Envelope {
                frames: 0,
                ..report
            }
            .column(0, 1),
            None
        );
    }

    #[test]
    fn exact_waveform_matches_independent_stereo_samples_and_padding() {
        let song = song();
        let bank = test_bank();
        for tone in [Tone::Classic, Tone::Expressive] {
            let mut reference = Preview::prepare_tone(&song, &bank, 100, None, None, tone).unwrap();
            let duration = reference.status().duration + 101;
            reference.pad_to(duration).unwrap();
            reference.set_gain(0.73);
            reference.play();
            let mut pcm = vec![0i16; duration as usize * 2];
            assert_eq!(reference.render_stereo(&mut pcm).unwrap() as u64, duration);
            let options = Options {
                tone,
                bank: BankSelection::Requested,
                gain: 0.73,
                duration,
            };
            let actual = measure(&song, &bank, options, &AtomicBool::new(false)).unwrap();
            assert_eq!(actual.frames, duration);
            assert!(actual.bins.len() <= MAX_BINS);
            let expected: Vec<_> = pcm
                .chunks(actual.frames_per_bin as usize * 2)
                .map(|samples| Peak {
                    min: *samples.iter().min().unwrap(),
                    max: *samples.iter().max().unwrap(),
                })
                .collect();
            assert_eq!(actual.bins, expected);
            assert!(
                actual
                    .bins
                    .iter()
                    .any(|peak| peak.min != 0 || peak.max != 0)
            );
            assert!(measure(&song, &bank, options, &AtomicBool::new(true)).is_err());
            assert!(
                measure(
                    &song,
                    &bank,
                    Options {
                        duration: 1,
                        ..options
                    },
                    &AtomicBool::new(false)
                )
                .is_err()
            );
        }
    }
}
