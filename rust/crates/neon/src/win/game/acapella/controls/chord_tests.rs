//! Own DIBs only: no game selection, Job, audio endpoint or input writer.
use super::*;
use crate::{
    canvas::{BG, CYAN, SURFACE},
    layer::Dib,
};
use pianino_midi::{Project, Song};
use pianino_neon::acapella::{
    audio::Timeline,
    chord_hint::CueState,
    commands::CommandGate,
    continuous_cue::{ContinuousCuePlan, CuePosition},
    manual_sync::ManualPlan,
};

fn fixture() -> Song {
    Project::open(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/t10-chords.mid"
    )))
    .unwrap()
    .song()
    .clone()
}

fn plan(song: &Song) -> ManualPlan {
    ManualPlan::prepare(
        song,
        Mapping::Virtual,
        Timeline::from_midi(song, 44_100, 0).unwrap(),
    )
    .unwrap()
}

fn hint(plan: &ManualPlan, phase: ControlPhase, waiting: bool) -> ChordHint {
    ChordHint::from_guide(
        Mapping::Virtual,
        phase,
        Some(plan.progress()),
        plan.chord_keys(),
        waiting,
    )
    .unwrap()
    .unwrap()
}

fn wide_plan() -> ManualPlan {
    let mut song = fixture();
    song.notes = (36..=96)
        .map(|pitch| pianino_midi::Note {
            pitch,
            ..song.notes[0].clone()
        })
        .collect();
    plan(&song)
}

fn sampled(dib: &mut Dib, geometry: Geometry, x: i32, y: i32) -> u32 {
    let scale = geometry.width as f32 / 376.0;
    let (x, y) = (
        (x as f32 * scale).round() as usize,
        (y as f32 * scale).round() as usize,
    );
    dib.pixels_mut()[y * geometry.width as usize + x] & 0x00ff_ffff
}

fn active_key_ink(dib: &mut Dib, geometry: Geometry, index: usize) -> usize {
    let [l, t, r, b] = geometry.key_pixels(index).unwrap();
    let pad = (4.0 * geometry.width as f32 / 376.0).round() as i32;
    let width = geometry.width as usize;
    let pixels = dib.pixels_mut();
    let mut count = 0;
    for y in t + pad..b - pad {
        for x in l + pad..r - pad {
            count += usize::from(pixels[y as usize * width + x as usize] & 0x00ff_ffff != CYAN);
        }
    }
    count
}

// Test-only deterministic PNG export of the exact native renderer result.
// Stored DEFLATE blocks avoid a new runtime dependency or altered pixels.
fn proof(name: &str, dpi: u32, geometry: Geometry, dib: &mut Dib) {
    use std::{fs::OpenOptions, io::Write, path::PathBuf};
    let Some(root) = std::env::var_os("PIANINO_P09_CONTROLS_PROOF_DIR").filter(|p| !p.is_empty())
    else {
        return;
    };
    assert!(geometry.width > 0 && geometry.height > 0);
    assert!(geometry.width <= 1600 && geometry.height <= 1200);
    let root = PathBuf::from(root).join(if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    });
    std::fs::create_dir_all(&root).unwrap();
    let mut raw =
        Vec::with_capacity((geometry.width * geometry.height * 3 + geometry.height) as usize);
    for row in dib.pixels_mut().chunks_exact(geometry.width as usize) {
        raw.push(0); // PNG filter None.
        for &pixel in row {
            raw.extend([(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8]);
        }
    }
    let mut zlib = vec![0x78, 0x01];
    let count = raw.len().div_ceil(u16::MAX as usize);
    for (index, block) in raw.chunks(u16::MAX as usize).enumerate() {
        zlib.push(u8::from(index + 1 == count));
        let length = block.len() as u16;
        zlib.extend(length.to_le_bytes());
        zlib.extend((!length).to_le_bytes());
        zlib.extend(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    zlib.extend(((b << 16) | a).to_be_bytes());
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8; 4], bytes: &[u8]| {
        png.extend((bytes.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend(kind);
        png.extend(bytes);
        png.extend(pianino_midi::deflate::crc32(&png[start..]).to_be_bytes());
    };
    let mut header = Vec::from((geometry.width as u32).to_be_bytes());
    header.extend((geometry.height as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    chunk(b"IHDR", &header);
    chunk(b"IDAT", &zlib);
    chunk(b"IEND", &[]);
    let path = root.join(format!("{name}-{dpi}.png"));
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap()
        .write_all(&png)
        .unwrap();
}

#[test]
fn native_chord_strip_renders_active_partial_paused_completed_and_compact_dpi() {
    let mut guide = plan(&fixture());
    let active = hint(&guide, ControlPhase::Playing, true);
    assert!(!guide.observe(true, 60, true, false));
    let partial = hint(&guide, ControlPhase::Playing, true);
    let paused = hint(&guide, ControlPhase::Paused, true);
    assert!(!guide.observe(true, 61, true, false));
    assert!(guide.observe(true, 64, true, false));
    let next = hint(&guide, ControlPhase::Playing, false);
    for _ in 0..guide.progress().1 {
        let Some(keys) = guide.chord_keys() else {
            break;
        };
        for (pitch, _) in keys.keys() {
            guide.observe(true, pitch, false, false);
            guide.observe(true, pitch, true, false);
        }
    }
    let completed = hint(&guide, ControlPhase::Playing, false);
    assert_eq!(completed.state, CueState::Completed);
    let mut wide = wide_plan();
    let all = hint(&wide, ControlPhase::Playing, true);
    for pitch in 36..60 {
        assert!(!wide.observe(true, pitch, true, false));
    }
    let wide_partial = hint(&wide, ControlPhase::Paused, true);
    let cases = [
        ("chords-active", ControlPhase::Playing, Some(&active)),
        ("chords-partial", ControlPhase::Playing, Some(&partial)),
        ("chords-paused", ControlPhase::Paused, Some(&paused)),
        ("chords-next", ControlPhase::Playing, Some(&next)),
        ("chords-completed", ControlPhase::Playing, Some(&completed)),
        ("chords-wide61", ControlPhase::Playing, Some(&all)),
        (
            "chords-wide61-paused",
            ControlPhase::Paused,
            Some(&wide_partial),
        ),
        ("chords-seeking", ControlPhase::Seeking, None),
    ];
    let mut painter = Painter::default();
    for dpi in [96, 120, 144, 192] {
        for (name, phase, cue) in cases {
            let geometry = Geometry::new(dpi, [1600, 1000], phase, cue).unwrap();
            let mut dib = Dib::new([geometry.width, geometry.height]).unwrap();
            let gate = CommandGate::new().unwrap();
            let view = gate.publish_phase(phase);
            assert!(painter.paint(
                dib.context(),
                geometry,
                view,
                "Pianino · выступление",
                false,
                cue
            ));
            assert_eq!(sampled(&mut dib, geometry, 8, 60), BG);
            assert_eq!(sampled(&mut dib, geometry, 300, 30), SURFACE);
            assert_eq!(
                sampled(&mut dib, geometry, 100, 30),
                if phase == ControlPhase::Seeking {
                    SURFACE
                } else {
                    CYAN
                }
            );
            if let Some(cue) = cue {
                for (index, key) in cue.keys().iter().enumerate() {
                    let [l, t, r, b] = geometry.key_pixels(index).unwrap();
                    assert!(l >= 0 && t > 56 && r <= geometry.width && b < geometry.height);
                    assert_eq!(geometry.hit((l + r) / 2, (t + b) / 2), None);
                    let x = ((l + r) / 2) as usize;
                    let y = (t + 2) as usize;
                    let pixel = dib.pixels_mut()[y * geometry.width as usize + x] & 0x00ff_ffff;
                    assert_eq!(
                        pixel,
                        if cue.state == CueState::Waiting && !key.accepted {
                            CYAN
                        } else {
                            SURFACE
                        }
                    );
                }
                assert!(geometry.key_pixels(cue.keys().len()).is_none());
            }
            if name == "chords-active" {
                // The first two positions are the same physical T with
                // and without Shift. The real native glyph raster must
                // include the extra visible arrow, not only a data flag.
                let plain = active_key_ink(&mut dib, geometry, 0);
                let shifted = active_key_ink(&mut dib, geometry, 1);
                assert!(
                    plain > 4 && shifted > plain + 2,
                    "DPI {dpi}: plain={plain}, shifted={shifted}"
                );
            }
            if dpi == 96 {
                proof(name, dpi, geometry, &mut dib);
            }
        }
    }
    // Full 61-key guide plus Pause seek controls in a typical compact
    // client; scale must never fall below readable 96-DPI geometry.
    for dpi in [96, 120, 144, 192, 384] {
        let geometry =
            Geometry::new(dpi, [816, 466], ControlPhase::Paused, Some(&wide_partial)).unwrap();
        assert!(geometry.width >= 376 && geometry.width <= 816);
        assert!(geometry.height <= 466);
        let mut dib = Dib::new([geometry.width, geometry.height]).unwrap();
        let gate = CommandGate::new().unwrap();
        let view = gate.publish_phase(ControlPhase::Paused);
        assert!(painter.paint(
            dib.context(),
            geometry,
            view,
            "Pianino · пауза",
            false,
            Some(&wide_partial)
        ));
        for index in 0..61 {
            let [l, t, r, b] = geometry.key_pixels(index).unwrap();
            assert!(l < r && t < b && r <= geometry.width && b < geometry.height);
        }
        if dpi == 120 {
            proof("chords-wide61-compact", dpi, geometry, &mut dib);
        }
    }
    assert!(Geometry::new(96, [376, 420], ControlPhase::Paused, Some(&wide_partial)).is_none());
    assert!(Geometry::new(96, [376, 421], ControlPhase::Paused, Some(&wide_partial)).is_some());
}

#[test]
fn chord_resize_and_seek_phase_cannot_reuse_an_old_mouse_gesture() {
    let guide = plan(&fixture());
    let chord = hint(&guide, ControlPhase::Paused, true);
    let gate = CommandGate::new().unwrap();
    let view = gate.publish_phase(ControlPhase::Paused);
    let geometry = Geometry::new(96, [816, 466], view.phase, Some(&chord)).unwrap();
    let press = Press {
        ticket: view.ticket,
        command: UiCommand::SeekForward,
        geometry,
        at: Instant::now(),
    };
    assert!(press.matches(view, UiCommand::SeekForward, geometry));
    assert!(!press.matches(view, UiCommand::SeekBackward, geometry));
    let changed = Geometry::new(120, [816, 466], view.phase, Some(&chord)).unwrap();
    assert!(!press.matches(view, UiCommand::SeekForward, changed));
    assert_eq!(geometry.hit(60, 78), Some(Hit::SeekBackward));
    assert_eq!(geometry.hit(250, 78), Some(Hit::SeekForward));
    gate.request(view.ticket, UiCommand::SeekForward).unwrap();
    assert!(!gate.state().enabled(UiCommand::Resume));
    let seeking = gate.publish_phase(ControlPhase::Seeking);
    assert!(!press.matches(seeking, UiCommand::SeekForward, geometry));
    for command in [
        UiCommand::Resume,
        UiCommand::SeekBackward,
        UiCommand::SeekForward,
    ] {
        assert!(!seeking.enabled(command));
        assert!(gate.request(seeking.ticket, command).is_err());
    }
    let seeking_geometry = Geometry::new(96, [816, 466], seeking.phase, None).unwrap();
    assert_eq!(seeking_geometry.hit(300, 40), Some(Hit::Stop));
    assert_eq!(seeking_geometry.hit(250, 78), Some(Hit::SeekForward));
    assert!(seeking_geometry.key_pixels(0).is_none());
    let resumed_pause = gate.publish_phase(ControlPhase::Paused);
    assert!(!press.matches(resumed_pause, UiCommand::SeekForward, geometry));
    let playing = Geometry::new(96, [816, 466], ControlPhase::Playing, None).unwrap();
    assert_eq!((playing.width, playing.height), (376, 66));
    assert_eq!(playing.hit(250, 78), None);
    assert_eq!(playing.hit(300, 40), Some(Hit::Stop));
}

#[test]
fn native_continuous_strip_renders_current_next_lead_pause_tail_and_compact_dpi() {
    let mut song = fixture();
    let base = song.notes[0].clone();
    song.notes = [(60, 0, 120), (61, 0, 120), (64, 480, 600), (67, 960, 1080)]
        .into_iter()
        .map(|(pitch, start_tick, end_tick)| pianino_midi::Note {
            pitch,
            start_tick,
            end_tick,
            start_us: song.tempo_map.tick_to_us(start_tick).unwrap(),
            end_us: song.tempo_map.tick_to_us(end_tick).unwrap(),
            ..base.clone()
        })
        .collect();
    song.duration_ticks = 1440;
    song.duration_us = song.tempo_map.tick_to_us(1440).unwrap();
    let timeline = Timeline::from_midi(&song, 10 * 44_100, -1000).unwrap();
    let plan = ContinuousCuePlan::prepare(&song, Mapping::Virtual, timeline).unwrap();
    let frame = |tick| timeline.midi_start() + song.tempo_map.tick_to_frame(tick, 44_100).unwrap();
    let cases = [
        (
            "continuous-current",
            ControlPhase::Playing,
            frame(0),
            CuePosition::Current,
        ),
        (
            "continuous-upcoming",
            ControlPhase::Playing,
            frame(120),
            CuePosition::Upcoming,
        ),
        (
            "continuous-before-midi",
            ControlPhase::Playing,
            0,
            CuePosition::BeforeMidi,
        ),
        (
            "continuous-paused",
            ControlPhase::Paused,
            frame(0),
            CuePosition::Current,
        ),
        (
            "continuous-rest",
            ControlPhase::Playing,
            frame(1080),
            CuePosition::Rest,
        ),
        (
            "continuous-completed",
            ControlPhase::Playing,
            frame(1440),
            CuePosition::Completed,
        ),
    ];
    let mut painter = Painter::default();
    for dpi in [96, 120, 144, 192] {
        for (name, phase, at, position) in cases {
            let cue = plan.at(at);
            assert_eq!(cue.position, position);
            let hint = ChordHint::from_continuous(Mapping::Virtual, phase, Some(cue))
                .unwrap()
                .unwrap();
            assert!(hint.keys().iter().all(|key| !key.accepted));
            assert!(hint.detail(phase).starts_with("Ориентир · без ожидания"));
            let geometry = Geometry::new(dpi, [1600, 1000], phase, Some(&hint)).unwrap();
            let mut dib = Dib::new([geometry.width, geometry.height]).unwrap();
            let gate = CommandGate::new().unwrap();
            assert!(painter.paint(
                dib.context(),
                geometry,
                gate.publish_phase(phase),
                "Pianino · ручное непрерывно",
                false,
                Some(&hint)
            ));
            assert_eq!(sampled(&mut dib, geometry, 300, 30), SURFACE);
            for index in 0..hint.keys().len() {
                let [l, t, r, b] = geometry.key_pixels(index).unwrap();
                assert!(l >= 0 && t > 56 && r <= geometry.width && b < geometry.height);
                assert_eq!(geometry.hit((l + r) / 2, (t + b) / 2), None);
                let pixel = dib.pixels_mut()
                    [(t + 2) as usize * geometry.width as usize + ((l + r) / 2) as usize]
                    & 0x00ff_ffff;
                // Orientation never borrows the fresh-attack fill or an
                // accepted underline from the Chords wait UI.
                assert_eq!(pixel, SURFACE);
            }
            if dpi == 96 {
                proof(name, dpi, geometry, &mut dib);
            }
        }
    }
    song.notes = (36..=96)
        .map(|pitch| pianino_midi::Note {
            pitch,
            ..song.notes[0].clone()
        })
        .collect();
    let plan = ContinuousCuePlan::prepare(&song, Mapping::Virtual, timeline).unwrap();
    let hint = ChordHint::from_continuous(
        Mapping::Virtual,
        ControlPhase::Paused,
        Some(plan.at(timeline.midi_start())),
    )
    .unwrap()
    .unwrap();
    assert_eq!(hint.keys().len(), 61);
    for dpi in [96, 120, 144, 192, 384] {
        let geometry = Geometry::new(dpi, [816, 466], ControlPhase::Paused, Some(&hint)).unwrap();
        let mut dib = Dib::new([geometry.width, geometry.height]).unwrap();
        let gate = CommandGate::new().unwrap();
        assert!(painter.paint(
            dib.context(),
            geometry,
            gate.publish_phase(ControlPhase::Paused),
            "Pianino · ручное непрерывно",
            false,
            Some(&hint)
        ));
        for index in 0..61 {
            let [l, t, r, b] = geometry.key_pixels(index).unwrap();
            assert!(l < r && t < b && r <= geometry.width && b < geometry.height);
        }
        if dpi == 120 {
            proof("continuous-wide61-compact", dpi, geometry, &mut dib);
        }
    }
}
