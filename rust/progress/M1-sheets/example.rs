//! From rust/, pass a verified bank and an empty output directory.
use pianino_assist::majestic::{Tempo, prepare};
use pianino_midi::{Project, project_file};
use pianino_preview::{Preview, bank::Bank, wav};
use std::{env, fs, path::PathBuf, sync::atomic::AtomicBool};
#[allow(dead_code)]
#[path = "../../crates/neon/src/keys.rs"]
mod keys;
fn main() {
    let bank = Bank::decode(&fs::read(env::args_os().nth(1).unwrap()).unwrap()).unwrap();
    let dir = PathBuf::from(env::args_os().nth(2).unwrap());
    let p = Project::open(include_bytes!("../../fixtures/t05-dusk.autoplay")).unwrap();
    let r = prepare(&p, &keys::Mapping::Virtual.preparation(), Tempo::Keep).unwrap();
    project_file::save(&dir.join("dusk.pianino"), &p, "t05-dusk.autoplay", None).unwrap();
    r.save(&dir.join("dusk.majestic.mid")).unwrap();
    let abort = AtomicBool::new(false);
    let render = |s| Preview::prepare(s, &bank).unwrap();
    let gains = wav::match_levels(render(p.original()), render(&r.song), &abort).unwrap();
    for (i, (song, name)) in [(p.original(), "original.wav"), (&r.song, "majestic.wav")]
        .into_iter()
        .enumerate()
    {
        let mut v = render(song);
        v.set_gain(gains[i]);
        println!(
            "{}: notes={} frames={} gain={}",
            name,
            song.notes.len(),
            v.status().duration,
            gains[i]
        );
        wav::export(&dir.join(name), v, &abort).unwrap();
    }
}
