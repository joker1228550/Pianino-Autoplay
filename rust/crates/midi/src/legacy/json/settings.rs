//! 3.18.7 CopyValidated rules for KeyboardExecutionProfile,
//! AudioCalibrationResult and MusicWorkspaceState.
use super::{Read, Reader, source, time};
use crate::legacy::{
    AudioEvidence, Bookmark, ExecutionProfile, MusicWorkspace, TrackPreset, WorkspaceTrack,
};
use std::collections::HashSet;

fn string(r: &mut Reader<'_>, max: usize) -> Read<String> {
    let s = r.string()?;
    if s.encode_utf16().count() > max {
        return Err("Слишком длинное текстовое поле");
    }
    Ok(s.into_owned())
}

fn label(r: &mut Reader<'_>, max: usize) -> Read<String> {
    let s = string(r, max)?;
    if s.trim().is_empty() {
        return Err("Пустое имя или идентификатор");
    }
    Ok(s)
}

fn bounded(r: &mut Reader<'_>, max: usize) -> Read<String> {
    if r.null() {
        Ok(String::new())
    } else {
        string(r, max)
    }
}

fn number(r: &mut Reader<'_>, min: f64, max: f64) -> Read<f64> {
    let n = r.real()?;
    if !(min..=max).contains(&n) {
        return Err("Значение за пределами диапазона");
    }
    Ok(n)
}

// The profile and calibration objects alone are read by the old
// case-insensitive DTO converter. Refuse conflicting spellings in one object.
fn properties(
    r: &mut Reader<'_>,
    mut field: impl FnMut(&mut Reader<'_>, &str) -> Read<()>,
) -> Read<()> {
    let mut seen = HashSet::new();
    r.object(&[], |r, key| {
        if key.len() > 64 {
            return r.skip(3);
        }
        let name = key.to_ascii_lowercase();
        if !seen.insert(name.clone()) {
            return Err("Повторное поле профиля");
        }
        field(r, &name)
    })
}

pub(super) fn profile(r: &mut Reader<'_>) -> Read<ExecutionProfile> {
    let mut p = ExecutionProfile::default();
    properties(r, |r, name| {
        match name {
            "id" => p.id = Some(label(r, 80)?),
            "name" => p.name = label(r, 120)?,
            "minimumholdms" => p.minimum_hold_ms = r.int(1, 200)? as u16,
            "minimumkeygapms" => p.minimum_key_gap_ms = r.int(1, 100)? as u16,
            "minimummodifierleadms" => p.minimum_modifier_lead_ms = r.int(0, 100)? as u16,
            "maximumchordkeys" => p.maximum_chord_keys = r.int(1, 128)? as u16,
            "minimumburstgapms" => p.minimum_burst_gap_ms = r.int(0, 100)? as u16,
            "measuredtimerp99ms" => p.measured_timer_p99_ms = number(r, 0., 60000.)?,
            "measuredtimermaxms" => p.measured_timer_max_ms = number(r, 0., 60000.)?,
            "measuredenvironment" => p.measured_environment = bounded(r, 400)?,
            "measuredutc" => p.measured_utc = bounded(r, 64)?,
            "gameconfirmedutc" => p.game_confirmed_utc = bounded(r, 64)?,
            "gameconfirmedfingerprint" => p.game_confirmed_fingerprint = bounded(r, 64)?,
            "gamewindowtitle" => p.game_window_title = bounded(r, 256)?,
            "layout" => p.layout = bounded(r, 120)?,
            "instrument" => p.instrument = bounded(r, 120)?,
            "processname" => p.process_name = bounded(r, 120)?,
            "audioevidence" => {
                if !r.null() {
                    p.audio_evidence = Some(evidence(r)?);
                }
            }
            _ => r.skip(2)?,
        }
        Ok(())
    })?;
    if p.measured_timer_max_ms < p.measured_timer_p99_ms {
        return Err("Максимум задержки таймера ниже P99");
    }
    Ok(p)
}

fn evidence(r: &mut Reader<'_>) -> Read<AudioEvidence> {
    let mut a = AudioEvidence {
        source: "Основной звуковой выход Windows; микрофон не используется".into(),
        ..AudioEvidence::default()
    };
    properties(r, |r, name| {
        match name {
            "utc" => a.utc = bounded(r, 64)?,
            "profilefingerprint" => a.profile_fingerprint = bounded(r, 64)?,
            "source" => a.source = bounded(r, 256)?,
            "reason" => a.reason = bounded(r, 2048)?,
            "expectedgroups" => a.expected_groups = r.int(0, 10_000)? as u16,
            "matchedgroups" => a.matched_groups = r.int(0, 10_000)? as u16,
            "detectedonsets" => a.detected_onsets = r.int(0, 12_000)? as u16,
            "discontinuities" => a.discontinuities = r.int(0, 100_000)? as u32,
            "confidence" => a.confidence = number(r, 0., 1.)?,
            "estimatedoffsetms" => a.estimated_offset_ms = number(r, -60_000., 60_000.)?,
            "averagetimingerrorms" => a.average_timing_error_ms = number(r, 0., 60_000.)?,
            "noisefloor" => a.noise_floor = number(r, 0., 2.)?,
            "clippedfraction" => a.clipped_fraction = number(r, 0., 1.)?,
            "trialcompleted" => a.trial_completed = r.boolean()?,
            _ => r.skip(3)?,
        }
        Ok(())
    })?;
    if a.matched_groups > a.expected_groups {
        return Err("Найдено больше групп, чем ожидалось");
    }
    Ok(a)
}

fn tracks(r: &mut Reader<'_>, preset: bool) -> Read<Vec<WorkspaceTrack>> {
    let mut tracks = Vec::new();
    let mut ids = HashSet::new();
    let required: &[&str] = if preset {
        &["Id", "Enabled", "OctaveOffset"]
    } else {
        &["Id", "Name", "Program", "Enabled", "OctaveOffset"]
    };
    r.array(|r| {
        if tracks.len() >= 1024 {
            return Err("Слишком много дорожек");
        }
        let mut t = WorkspaceTrack {
            program: -1,
            ..WorkspaceTrack::default()
        };
        r.object(required, |r, key| {
            match key {
                "Id" => t.id = r.int(0, 10015)? as u16,
                "Name" if !preset => t.name = string(r, 2048)?,
                "Program" if !preset => t.program = r.int(-1, 127)? as i16,
                "Enabled" => t.enabled = r.boolean()?,
                "OctaveOffset" => t.octave_offset = r.int(-3, 3)? as i8,
                _ => r.skip(if preset { 6 } else { 4 })?,
            }
            Ok(())
        })?;
        if !ids.insert(t.id) {
            return Err("Повторный номер дорожки");
        }
        tracks.push(t);
        Ok(())
    })?;
    Ok(tracks)
}

fn preset(r: &mut Reader<'_>) -> Read<TrackPreset> {
    let mut p = TrackPreset::default();
    r.object(&["Name", "Tracks"], |r, key| {
        match key {
            "Name" => p.name = label(r, 80)?,
            "Tracks" => p.tracks = tracks(r, true)?,
            _ => r.skip(4)?,
        }
        Ok(())
    })?;
    Ok(p)
}

fn bookmark(r: &mut Reader<'_>) -> Read<Bookmark> {
    let mut b = Bookmark::default();
    r.object(&["Name", "PositionMs"], |r, key| {
        match key {
            "Name" => b.name = string(r, 160)?,
            "PositionMs" => b.position_ms = time(r)?,
            _ => r.skip(4)?,
        }
        Ok(())
    })?;
    Ok(b)
}

pub(super) fn workspace(r: &mut Reader<'_>) -> Read<MusicWorkspace> {
    let mut state = MusicWorkspace::default();
    let mut data = String::new();
    r.object(
        &[
            "Version",
            "SourceData",
            "SourceDurationMs",
            "PositionMs",
            "RangeStartMs",
            "RangeEndMs",
            "RepeatRange",
            "Tracks",
            "Bookmarks",
        ],
        |r, key| {
            match key {
                "Version" => state.version = r.int(1, 1)? as u8,
                "SourceData" => data = string(r, crate::MAX_FILE_BYTES)?,
                "SourceDurationMs" => state.source_duration_ms = time(r)?,
                "PositionMs" => state.position_ms = time(r)?,
                "RangeStartMs" => state.range_start_ms = time(r)?,
                "RangeEndMs" => state.range_end_ms = time(r)?,
                "RepeatRange" => state.repeat_range = r.boolean()?,
                "OriginalMidiSha256" => {
                    let hash = string(r, 64)?;
                    if !hash.is_empty()
                        && (hash.len() != 64
                            || !hash.bytes().all(|v| matches!(v,b'0'..=b'9'|b'a'..=b'f')))
                    {
                        return Err("Некорректная контрольная сумма исходного MIDI");
                    }
                    state.original_midi_sha256 = hash;
                }
                "OriginalMidiFileName" => state.original_midi_file_name = string(r, 256)?,
                "Tracks" => state.tracks = tracks(r, false)?,
                "Bookmarks" => r.array(|r| {
                    if state.bookmarks.len() >= 1024 {
                        return Err("Слишком много закладок");
                    }
                    state.bookmarks.push(bookmark(r)?);
                    Ok(())
                })?,
                "TrackPresets" => r.array(|r| {
                    if state.track_presets.len() >= 16 {
                        return Err("Слишком много вариантов дорожек");
                    }
                    state.track_presets.push(preset(r)?);
                    Ok(())
                })?,
                _ => r.skip(2)?,
            }
            Ok(())
        },
    )?;
    let end = state.source_duration_ms + 0.001;
    if state.position_ms > end
        || state.range_start_ms > state.range_end_ms
        || state.range_end_ms > end
        || state.bookmarks.iter().any(|b| b.position_ms > end)
    {
        return Err("Позиция, метка или диапазон вне исходной партии");
    }
    let ids: HashSet<_> = state.tracks.iter().map(|t| t.id).collect();
    let mut names = HashSet::new();
    for p in &state.track_presets {
        if !names.insert(p.name.to_uppercase()) || p.tracks.iter().any(|t| !ids.contains(&t.id)) {
            return Err("Повторное имя варианта или ссылка на отсутствующую дорожку");
        }
    }
    state.source_events = source::events(&data, state.source_duration_ms)?;
    Ok(state)
}
