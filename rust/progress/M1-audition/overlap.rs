//! Integration check over actual SMF 1 bytes. Calculate times independently
//! in microseconds, encode either a constant clock or a tempo change.
#[path = "../../crates/neon/src/changes.rs"]
mod changes;
#[path = "../../crates/neon/src/keys.rs"]
mod keys;
use changes::Changes;
use pianino_assist::majestic::{Tempo, prepare, projection};
use pianino_midi::{Edit, NoteId, Project};
fn variable(dst: &mut Vec<u8>, n: u32) {
    if n >= 128 {
        variable(dst, n >> 7);
        *dst.last_mut().unwrap() |= 128;
    }
    dst.push((n & 127) as u8);
}
fn track(midi: &mut Vec<u8>, mut data: Vec<u8>) {
    data.extend([0, 255, 47, 0]);
    midi.extend(b"MTrk");
    midi.extend((data.len() as u32).to_be_bytes());
    midi.extend(data);
}
fn tick(us: u32, change: bool) -> u32 {
    if change && us > 104000 {
        104000 + 2 * (us - 104000)
    } else {
        us
    }
}
fn fixture(change: bool, same: bool, burst: bool, delta: u32, length: u32) -> Vec<u8> {
    // One tick per microsecond, then two ticks per microsecond.
    let mut out = b"MThd\0\0\0\x06\0\x01\0\x04\x27\x10".to_vec();
    let mut map = vec![0, 255, 81, 3, 0, 39, 16];
    if change {
        variable(&mut map, 104000);
        map.extend([255, 81, 3, 0, 19, 136]);
    }
    track(&mut out, map);
    for (port, channel, pitch, start, velocity) in [
        (1, 0, 60, 100000, 54),
        (2, 3, if same { 60 } else { 64 }, 100000 + delta, 99),
    ] {
        let mut layer = vec![0, 255, 33, 1, port];
        variable(&mut layer, tick(start, change));
        layer.extend([144 + channel, pitch, velocity]);
        variable(
            &mut layer,
            tick(start + length, change) - tick(start, change),
        );
        layer.extend([128 + channel, pitch, 65]);
        track(&mut out, layer);
    }
    let mut rhythm = vec![];
    if burst {
        let mut from = 0;
        for i in 0..21 {
            let t = 700000 + i * 12000;
            variable(&mut rhythm, tick(t, change) - from);
            rhythm.extend([145, 72, 70]);
            from = tick(t + 5000, change);
            variable(&mut rhythm, from - tick(t, change));
            rhythm.extend([129, 72, 0]);
        }
    }
    track(&mut out, rhythm);
    out
}
fn main() {
    let keys = keys::Mapping::Virtual.preparation();
    println!(
        "tempo_change,pressure,same_pitch,cases,group_merges,extended_merges,review_merges,separate_repeats,usable,blocked,edit_cycles"
    );
    for change in [false, true] {
        for burst in [false, true] {
            for same in [false, true] {
                let (
                    mut total,
                    mut short,
                    mut extended,
                    mut merged,
                    mut detached,
                    mut playable,
                    mut edits,
                ) = (0, 0, 0, 0, 0, 0, 0);
                for delta in [
                    0, 1, 4999, 5000, 5001, 9999, 10000, 10001, 49999, 50000, 50001, 59999, 60000,
                    60001,
                ] {
                    for length in [
                        5000, 10000, 249999, 250000, 250001, 299999, 300000, 300001, 400000,
                    ] {
                        let bytes = fixture(change, same, burst, delta, length);
                        let mut p = Project::new(&bytes).unwrap();
                        let id = NoteId {
                            track: 2,
                            ordinal: 1,
                        };
                        let origin = p.id_at(0).unwrap();
                        assert_eq!((origin.track, origin.ordinal), (1, 1));
                        assert_eq!(p.id_at(1), Some(id));
                        let before = (
                            p.event_bytes(id).unwrap().0.to_vec(),
                            p.event_bytes(id).unwrap().1.to_vec(),
                        );
                        assert_eq!(p.song().notes[1].start_us, 100000 + u64::from(delta));
                        assert_eq!(p.song().notes[1].port, 2);
                        let pair = same && delta <= 10000 && delta < length;
                        let long =
                            same && delta <= 60000 && length >= 250000 && delta * 5 <= length;
                        let a = projection::group_only(p.song(), &keys, 100).unwrap();
                        let b = projection::project(p.song(), &keys, 100).unwrap();
                        assert_eq!(a.merged, usize::from(pair));
                        assert_eq!(b.merged, usize::from(pair || long));
                        if !same {
                            assert_eq!(
                                a.notes[1].start_us,
                                if delta <= 10000 {
                                    100000
                                } else {
                                    100000 + delta as u64
                                }
                            );
                        }
                        if same && delta >= length {
                            detached += 1;
                            assert_eq!(b.notes[1].start_us, 100000 + delta as u64);
                        }
                        let r = prepare(&p, &keys, Tempo::Keep).unwrap();
                        let join = pair || (!r.report.before.fits() && long);
                        assert_eq!(r.report.merged, usize::from(join));
                        if burst {
                            assert!(!r.report.before.fits());
                        }
                        let mut c = Changes::new(p.song(), &r).unwrap();
                        c.choose(1);
                        assert_eq!(c.group().1, 1 + usize::from(join));
                        let j = c.output().unwrap();
                        if join {
                            assert_eq!(r.song.notes[j].velocity, 99);
                            assert_eq!(r.song.notes[j].end_us, 100000 + u64::from(delta + length));
                            c.relative(1);
                            assert_eq!(p.id_at(c.source()), Some(origin));
                            assert_eq!(c.output(), Some(j));
                        } else {
                            assert_eq!(r.sources[j].as_ref(), [1]);
                        }
                        let raw = r.midi().ok().map(|m| m.to_vec());
                        let positions = r.sources.clone();
                        assert!(
                            p.set(&[(
                                id,
                                Edit {
                                    transpose: 7,
                                    ..Default::default()
                                }
                            )])
                            .unwrap()
                        );
                        let shifted = prepare(&p, &keys, Tempo::Keep).unwrap();
                        let mut c = Changes::new(p.song(), &shifted).unwrap();
                        c.choose(1);
                        assert_eq!(c.group().1, 1);
                        assert_eq!(
                            shifted.song.notes[c.output().unwrap()].pitch,
                            if same { 67 } else { 71 }
                        );
                        assert_eq!(p.info(origin).unwrap().edited.pitch, 60);
                        assert!(p.undo().unwrap());
                        let restored = prepare(&p, &keys, Tempo::Keep).unwrap();
                        assert_eq!(restored.sources, positions);
                        assert_eq!(restored.midi().ok(), raw.as_deref());
                        assert!(p.redo().unwrap());
                        assert_eq!(p.info(id).unwrap().edited.pitch, if same { 67 } else { 71 });
                        assert_eq!(
                            p.event_bytes(id),
                            Some((before.0.as_slice(), before.1.as_slice()))
                        );
                        assert_eq!(p.bytes(), bytes);
                        total += 1;
                        short += a.merged;
                        extended += b.sustained;
                        merged += r.report.merged;
                        playable += usize::from(raw.is_some());
                        edits += 1;
                    }
                }
                println!(
                    "{change},{burst},{same},{total},{short},{extended},{merged},{detached},{playable},{},{edits}",
                    total - playable
                );
            }
        }
    }
}
