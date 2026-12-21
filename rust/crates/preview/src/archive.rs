//! Explicit offline audit of the full Dettato archive, never its separate
//! piano projection. No device, source rewrite, or automatic fallback.
use crate::{MAX_VOICES, Preview, RATE, State, Tone, bank::Bank};
use pianino_midi::{ControlMessage, Song};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

const PROBE_FRAMES: u64 = 257;

#[derive(Debug, PartialEq, Eq)]
pub struct Audit {
    pub notes: usize,
    pub routes: usize,
    pub ports: usize,
    pub split_programs: usize,
    pub frames: u64,
    pub probes: usize,
    pub nonzero_samples: u64,
    pub peak: u16,
    pub clipped_samples: u64,
    pub shortened_tails: usize,
    pub shortened_held_layers: usize,
}

impl Audit {
    /// Stable receipt for the offline harness. Counts are observations, not
    /// a claim about physical playback or external MIDI-port support.
    pub fn json(&self) -> String {
        format!(
            concat!(
                r#"{{"schema":"pianino-archive-audition-v1","notes":{},"routes":{},"ports":{},"split_programs":{},"#,
                r#""frames":{},"seek_probes":{},"nonzero_samples":{},"peak":{},"clipped_samples":{},"#,
                r#""shortened_tails":{},"shortened_held_layers":{},"sample_exact_seek":true,"physical_accepted":false}}"#
            ),
            self.notes,
            self.routes,
            self.ports,
            self.split_programs,
            self.frames,
            self.probes,
            self.nonzero_samples,
            self.peak,
            self.clipped_samples,
            self.shortened_tails,
            self.shortened_held_layers
        )
    }
}

fn routes(song: &Song) -> Result<(usize, usize, usize), &'static str> {
    const INVALID: &str = "invalid Dettato archive routes";
    if song.format != 1
        || song.ppq != 4800
        || !(2..=137).contains(&song.track_count)
        || !(1..=200_000).contains(&song.notes.len())
        || !(1..=17_280_000).contains(&song.duration_ticks)
        || song.duration_us > 1_800_000_000
    {
        return Err(INVALID);
    }
    let mut by_track = BTreeMap::new();
    let mut by_route = BTreeMap::new();
    let mut ports = BTreeSet::new();
    for n in &song.notes {
        let route = (n.port, n.channel);
        if n.track == 0
            || n.track >= song.track_count
            || n.port > 8
            || n.channel > 15
            || n.channel == 9 && n.port != 0
            || by_track
                .insert(n.track, route)
                .is_some_and(|old| old != route)
            || by_route
                .insert(route, n.track)
                .is_some_and(|old| old != n.track)
        {
            return Err(INVALID);
        }
        ports.insert(n.port);
    }
    if by_route.len() + 1 != usize::from(song.track_count) {
        return Err(INVALID);
    }
    let mut programs = BTreeMap::new();
    let mut program_counts = BTreeMap::<u8, usize>::new();
    for control in song.controls() {
        let route = (control.port, control.channel);
        let ControlMessage::Program(program) = control.message else {
            return Err(INVALID);
        };
        if control.tick != 0
            || control.channel == 9
            || program > 127
            || !by_route.contains_key(&route)
            || programs.insert(route, program).is_some()
        {
            return Err(INVALID);
        }
        *program_counts.entry(program).or_default() += 1;
    }
    if by_route
        .keys()
        .any(|route| route.1 != 9 && !programs.contains_key(route))
    {
        return Err(INVALID);
    }
    Ok((
        by_route.len(),
        ports.len(),
        program_counts.values().filter(|&&n| n > 1).count(),
    ))
}

/// Render all frames once in bounded stereo blocks. Save only small probe
/// windows, then verify that seeking reproduces every captured sample.
/// Shortened voices and clipping are reported, never silently normalized.
pub fn audit(song: &Song, bank: &Bank, tone: Tone) -> Result<Audit, &'static str> {
    audit_at_gain(song, bank, tone, 1.0)
}

fn audit_at_gain(song: &Song, bank: &Bank, tone: Tone, gain: f32) -> Result<Audit, &'static str> {
    let (routes, ports, split_programs) = routes(song)?;
    let mut preview = Preview::prepare_tone(song, bank, 100, None, None, tone)?;
    preview.set_gain(gain);
    let frames = preview.status().duration;
    if frames == 0 || frames > u64::from(RATE) * 1801 {
        return Err("invalid archive audition duration");
    }
    let mut positions = BTreeSet::from([0, frames - 1]);
    for part in 1..8 {
        positions.insert(frames * part / 8);
    }
    for note in song.notes.iter().take(8) {
        for tick in [note.start_tick, note.end_tick] {
            let frame = song
                .tempo_map
                .tick_to_frame(tick, RATE)
                .ok_or("invalid archive clock")?;
            positions.insert(frame.min(frames - 1));
            positions.insert(frame.saturating_sub(1).min(frames - 1));
        }
    }
    let mut probes: Vec<_> = positions
        .into_iter()
        .map(|at| (at, Vec::<i16>::with_capacity(PROBE_FRAMES as usize * 2)))
        .collect();
    let mut block = [0i16; 1024];
    let mut nonzero_samples = 0u64;
    let mut peak = 0u16;
    preview.play();
    let mut at = 0;
    while at < frames {
        let count = preview.render_stereo(&mut block)?;
        let end = at + count as u64;
        if count == 0 || end > frames || preview.status().active > MAX_VOICES {
            return Err("archive audition interrupted");
        }
        for &sample in &block[..count * 2] {
            nonzero_samples += u64::from(sample != 0);
            peak = peak.max(sample.unsigned_abs());
        }
        for (start, samples) in &mut probes {
            let first = at.max(*start);
            let last = end.min(*start + PROBE_FRAMES);
            if first < last {
                samples.extend_from_slice(
                    &block[((first - at) as usize * 2)..((last - at) as usize * 2)],
                );
            }
        }
        at = end;
    }
    if preview.status().state != State::Finished || nonzero_samples == 0 {
        return Err("archive audition did not finish with audible samples");
    }
    let clipped_samples = preview.clipped();
    let (shortened_tails, shortened_held_layers) = preview.shortened();
    for (start, expected) in &probes {
        let size = ((frames - start).min(PROBE_FRAMES) * 2) as usize;
        if expected.len() != size {
            return Err("incomplete archive audition reference");
        }
        preview.seek(*start)?;
        preview.play();
        let count = preview.render_stereo(&mut block[..size])?;
        if count * 2 != size || block[..size] != expected[..] {
            return Err("archive seek changed rendered samples");
        }
    }
    Ok(Audit {
        notes: song.notes.len(),
        routes,
        ports,
        split_programs,
        frames,
        probes: probes.len(),
        nonzero_samples,
        peak,
        clipped_samples,
        shortened_tails,
        shortened_held_layers,
    })
}

/// Explicit offline static headroom, not a limiter or a changed default.
/// Preserve the unity receipt even if it clips; expose the exact gain.
#[derive(Debug)]
pub struct HeadroomAudit {
    pub unity: Audit,
    pub attenuated: Audit,
    pub gain: f32,
}

impl HeadroomAudit {
    pub fn json(&self) -> String {
        format!(
            r#"{{"schema":"pianino-archive-headroom-v1","gain":{},"unity":{},"attenuated":{},"physical_accepted":false}}"#,
            self.gain,
            self.unity.json(),
            self.attenuated.json()
        )
    }
}

pub fn audit_headroom(
    song: &Song,
    bank: &Bank,
    tone: Tone,
    cancel: &AtomicBool,
) -> Result<HeadroomAudit, String> {
    let unity = audit(song, bank, tone)?;
    let prepared = Preview::prepare_tone(song, bank, 100, None, None, tone)?;
    let gain = crate::wav::headroom_stereo(prepared, cancel)?;
    let attenuated = audit_at_gain(song, bank, tone, gain)?;
    if attenuated.clipped_samples != 0
        || attenuated.peak > 29_491
        || attenuated.notes != unity.notes
        || attenuated.routes != unity.routes
        || attenuated.ports != unity.ports
        || attenuated.split_programs != unity.split_programs
        || attenuated.frames != unity.frames
        || attenuated.probes != unity.probes
        || attenuated.shortened_tails != unity.shortened_tails
        || attenuated.shortened_held_layers != unity.shortened_held_layers
        || gain == 1.0 && attenuated != unity
    {
        return Err("archive headroom changed the plan or exceeded its peak bound".into());
    }
    Ok(HeadroomAudit {
        unity,
        attenuated,
        gain,
    })
}

/// A complete stereo file, verified before atomic publication. Gain is
/// constant over the entire render and never applied to the source MIDI.
#[derive(Debug, PartialEq)]
pub struct ArchiveExport {
    pub notes: usize,
    pub routes: usize,
    pub ports: usize,
    pub split_programs: usize,
    pub frames: u64,
    pub gain: f32,
    pub peak: u16,
    pub nonzero_samples: u64,
    pub pcm: crate::wav::ArchivePcm,
}

impl ArchiveExport {
    pub fn json(&self) -> String {
        format!(
            concat!(
                r#"{{"schema":"pianino-archive-wav-v1","notes":{},"routes":{},"ports":{},"split_programs":{},"#,
                r#""frames":{},"gain":{},"peak":{},"nonzero_samples":{},"#,
                r#""sample_rate":44100,"channels":2,"bits":16,"clipped_samples":0,"#,
                r#""shortened_tails":0,"shortened_held_layers":0,"physical_accepted":false}}"#
            ),
            self.notes,
            self.routes,
            self.ports,
            self.split_programs,
            self.frames,
            self.gain,
            self.peak,
            self.nonzero_samples
        )
    }
}

/// Two bounded passes: measure the actual floating-point stereo peak,
/// then publish a fresh full render with the measured linear headroom.
/// An overfull/shortened voice plan, clipping, cancellation or collision
/// refuses export; no fallback to a piano projection or another gain.
pub fn export_headroom(
    song: &Song,
    bank: &Bank,
    tone: Tone,
    path: &Path,
    cancel: &AtomicBool,
) -> Result<ArchiveExport, String> {
    use crate::wav;
    let check = || {
        if cancel.load(Ordering::Acquire) {
            Err(wav::CANCELLED.to_owned())
        } else {
            Ok(())
        }
    };
    check()?;
    if !path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
    {
        return Err("archive destination must be a WAV file".into());
    }
    if path.try_exists().map_err(|e| e.to_string())? {
        return Err("archive destination already exists".into());
    }
    let (routes, ports, split_programs) = routes(song)?;
    let prepare = || -> Result<Preview<'_>, String> {
        check()?;
        let preview = Preview::prepare_tone(song, bank, 100, None, None, tone)?;
        if preview.shortened() != (0, 0) {
            return Err("archive export requires every original voice and release tail".into());
        }
        let frames = preview.status().duration;
        if frames == 0 || frames > u64::from(RATE) * 1801 {
            return Err("invalid archive export duration".into());
        }
        Ok(preview)
    };
    let measured = prepare()?;
    let frames = measured.status().duration;
    let gain = wav::headroom_stereo(measured, cancel)?;
    if !gain.is_finite() || gain <= 0.0 || gain > 1.0 {
        return Err("invalid measured archive gain".into());
    }
    let mut preview = prepare()?;
    if preview.status().duration != frames {
        return Err("archive render duration changed".into());
    }
    preview.set_gain(gain);
    let stats = wav::export_stereo_with_ceiling(path, preview, cancel, 29_491)?;
    Ok(ArchiveExport {
        notes: song.notes.len(),
        routes,
        ports,
        split_programs,
        frames,
        gain,
        peak: stats.peak,
        nonzero_samples: stats.nonzero_samples,
        pcm: stats,
    })
}
