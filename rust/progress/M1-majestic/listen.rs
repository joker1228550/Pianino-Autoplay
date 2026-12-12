//! From rust/, pass the verified stock bank as the first argument.
//! Match the offline listening pair, preserving the actual MIDI velocities.
use pianino_midi::parse;
use pianino_preview::{Preview, bank::Bank, wav};
use std::{env, fs, path::Path, sync::atomic::AtomicBool};
fn main() {
    let bank = Bank::decode(&fs::read(env::args_os().nth(1).unwrap()).unwrap()).unwrap();
    let files = [
        "fixtures/t08-majestic.mid",
        "progress/M1-majestic/majestic.mid",
    ];
    let cancel = AtomicBool::new(false);
    let songs = files.map(|path| {
        let mut s = parse(&fs::read(path).unwrap()).unwrap();
        s.notes.retain(|n| n.channel != 9);
        s
    });
    let prepare = |i: usize| Preview::prepare(&songs[i], &bank).unwrap();
    let gains = wav::match_levels(prepare(0), prepare(1), &cancel).unwrap();
    for (i, name) in ["before.wav", "after.wav"].iter().enumerate() {
        let mut preview = prepare(i);
        preview.set_gain(gains[i]);
        println!(
            "{name}  {} piano notes, {} frames, gain {}",
            songs[i].notes.len(),
            preview.status().duration,
            gains[i]
        );
        wav::export(Path::new(name), preview, &cancel).unwrap();
    }
}
