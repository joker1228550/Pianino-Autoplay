//! P06 blind audition on a shared time axis. Keep the original notes and the
//! user's output volume untouched. Invalidate these results on any song,
//! arrangement or bank change, even when the duration stays the same.
use crate::{BankSelection, Preview, Tone, bank::Bank, wav};
use pianino_midi::Song;
use std::sync::atomic::{AtomicBool, Ordering};

mod cue;
pub use cue::MusicalCue;

/// Both arrays are ordered classic, expressive. Frame counts include the
/// actual release of each performance, before any blind-test padding.
#[derive(Clone, Copy, Debug)]
pub struct Levels {
    pub gains: [f32; 2],
    pub frames: [u64; 2],
}

impl Levels {
    pub fn longest(self) -> u64 {
        self.frames[0].max(self.frames[1])
    }
}

fn prepare<'a>(
    song: &Song,
    bank: &'a Bank,
    tone: Tone,
    selection: BankSelection,
) -> Result<Preview<'a>, String> {
    if selection == BankSelection::Requested
        && let Some(issue) = crate::bank_issue(song)
    {
        return Err(issue.to_string());
    }
    Preview::prepare_selected_bank(song, bank, 100, None, None, tone, selection)
        .map_err(String::from)
}

/// Worker thread only. Measure both complete performances over the same
/// number of frames so the longer pedal tail contributes to matched RMS.
pub fn analyze(song: &Song, bank: &Bank, cancel: &AtomicBool) -> Result<Levels, String> {
    analyze_channels(song, bank, cancel, false, BankSelection::Requested)
}

/// Measure both actual output channels, retaining the mono API for stored
/// offline comparisons. Native stereo audition/export uses this entry point.
pub fn analyze_stereo(song: &Song, bank: &Bank, cancel: &AtomicBool) -> Result<Levels, String> {
    analyze_stereo_selected_bank(song, bank, cancel, BankSelection::Requested)
}

pub fn analyze_stereo_selected_bank(
    song: &Song,
    bank: &Bank,
    cancel: &AtomicBool,
    selection: BankSelection,
) -> Result<Levels, String> {
    analyze_channels(song, bank, cancel, true, selection)
}

fn analyze_channels(
    song: &Song,
    bank: &Bank,
    cancel: &AtomicBool,
    stereo: bool,
    selection: BankSelection,
) -> Result<Levels, String> {
    let build = |tone| {
        if cancel.load(Ordering::Acquire) {
            return Err(wav::CANCELLED.into());
        }
        prepare(song, bank, tone, selection)
    };
    let mut classic = build(Tone::Classic)?;
    let mut expressive = build(Tone::Expressive)?;
    let frames = [classic.status().duration, expressive.status().duration];
    let longest = frames[0].max(frames[1]);
    classic.pad_to(longest)?;
    expressive.pad_to(longest)?;
    let gains = if stereo {
        wav::match_levels_stereo(classic, expressive, cancel)?
    } else {
        wav::match_levels(classic, expressive, cancel)?
    };
    Ok(Levels { gains, frames })
}

/// Prepare a matched audition or export at native length. Only a blind-test
/// pair needs optional silence at the end to avoid revealing its identity.
pub fn plan<'a>(
    song: &Song,
    bank: &'a Bank,
    levels: Levels,
    tone: Tone,
) -> Result<Preview<'a>, String> {
    plan_selected_bank(song, bank, levels, tone, BankSelection::Requested)
}

pub fn plan_selected_bank<'a>(
    song: &Song,
    bank: &'a Bank,
    levels: Levels,
    tone: Tone,
    selection: BankSelection,
) -> Result<Preview<'a>, String> {
    let mut preview = prepare(song, bank, tone, selection)?;
    let index = usize::from(tone == Tone::Expressive);
    let gain = levels.gains[index];
    if preview.status().duration != levels.frames[index] || !(0.0..=1.0).contains(&gain) {
        return Err("Заново сравните звучание этой композиции".into());
    }
    preview.set_gain(gain);
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RELEASE, bank::test_bank};

    #[test]
    fn equal_window_levels_keep_native_tails_and_preserve_existing_previews() {
        // At 120 BPM one quarter is 22,050 frames. Pedal extends the note
        // one quarter beyond key-up, followed by the usual 600 ms release.
        let song = pianino_midi::parse(
            b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x14\0\xb0\x40\x40\0\x90\x15\x50\x60\x80\x15\0\x60\xb0\x40\x3f\0\xff\x2f\0",
        )
        .unwrap();
        let bank = test_bank();
        let snapshot = song.clone();
        let cancel = AtomicBool::new(false);
        let levels = analyze(&song, &bank, &cancel).unwrap();
        assert_eq!(levels.frames, [22_050 + RELEASE, 44_100 + RELEASE]);
        let mut energies = [0.0; 2];
        let mut rms = [0.0; 2];
        for (i, tone) in [Tone::Classic, Tone::Expressive].into_iter().enumerate() {
            let mut preview = plan(&song, &bank, levels, tone).unwrap();
            assert_eq!(preview.status().duration, levels.frames[i]);
            preview.pad_to(levels.longest()).unwrap();
            let mut pcm = vec![0; levels.longest() as usize];
            preview.play();
            let mut peak = 0.0;
            assert_eq!(
                preview.render_measure(&mut pcm, &mut energies[i], &mut peak),
                pcm.len()
            );
            assert!(peak > 0.0 && peak <= 0.9);
            assert_eq!(preview.clipped(), 0);
            let tail = &pcm[levels.frames[0] as usize..];
            assert_eq!(tail.iter().any(|&s| s != 0), tone == Tone::Expressive);
            let sum = pcm.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>();
            rms[i] = (sum / pcm.len() as f64).sqrt();
        }
        // Compare before rounding and after PCM16 conversion separately.
        // Each integer rounding contributes up to half a PCM unit of error.
        assert!((energies[0] / energies[1] - 1.0).abs() < 0.000001);
        assert!((rms[0] - rms[1]).abs() < 1.0);
        assert_eq!(song, snapshot);
        assert_eq!(Preview::prepare(&song, &bank).unwrap().gain, 1.0);
        let mut stale = levels;
        stale.frames[1] += 1;
        assert!(plan(&song, &bank, stale, Tone::Expressive).is_err());
        stale.gains[0] = f32::NAN;
        assert!(plan(&song, &bank, stale, Tone::Classic).is_err());
        cancel.store(true, Ordering::Release);
        assert_eq!(analyze(&song, &bank, &cancel).unwrap_err(), wav::CANCELLED);
    }
}
