//! Compare attack 2/3 of the group shown in changes-repeat.png. This pair
//! is level-matched only for the report. Studio keeps the user's volume.
#[path = "../../crates/neon/src/changes.rs"]
mod changes;
#[path = "../../crates/neon/src/keys.rs"]
mod keys;
use changes::Changes;
use pianino_assist::majestic::{Tempo, prepare};
use pianino_midi::{Project, project_file::sha256};
use pianino_preview::{Preview, bank::Bank, wav};
use std::{env, fs, path::PathBuf, sync::atomic::AtomicBool};
fn main() {
    let dir = PathBuf::from(env::args_os().nth(1).unwrap());
    let bank = Bank::decode(&fs::read(env::var_os("PIANINO_LOOP_BANK").unwrap()).unwrap()).unwrap();
    let p = Project::open(include_bytes!("../../fixtures/t08-majestic.mid")).unwrap();
    let r = prepare(&p, &keys::Mapping::Virtual.preparation(), Tempo::Keep).unwrap();
    let mut nav = Changes::new(p.song(), &r).unwrap();
    nav.attack(1);
    nav.relative(1);
    assert_eq!((nav.source(), nav.output()), (2, Some(7)));
    let mut src = p.song().clone();
    src.notes.retain(|n| n.channel != 9);
    let cut = |after| {
        let song = if after { &r.song } else { &src };
        let length = Preview::prepare(song, &bank).unwrap().status().duration;
        let range = nav.excerpt(p.song(), &r, after, length).unwrap();
        assert_eq!(range, 72765..187425);
        Preview::prepare_range(song, &bank, 100, None, range).unwrap()
    };
    let cancel = AtomicBool::new(false);
    let gain = wav::match_levels(cut(false), cut(true), &cancel).unwrap();
    println!(
        "file,frames,raw_rms_dbfs,raw_peak_dbfs,gain,matched_rms_dbfs,matched_peak_dbfs,sha256"
    );
    for (i, name) in ["before.wav", "after.wav"].iter().enumerate() {
        let measure = |g| {
            let mut preview = cut(i == 1);
            preview.set_gain(g);
            let mut pcm = vec![0i16; preview.status().duration as usize];
            preview.play();
            assert_eq!(preview.render(&mut pcm), pcm.len());
            assert_eq!(preview.clipped(), 0);
            let line = |x: f64| 20. * (x / 32768.).log10();
            let rms = line(
                (pcm.iter().map(|&n| f64::from(n).powi(2)).sum::<f64>() / pcm.len() as f64).sqrt(),
            );
            let peak = line(pcm.iter().map(|&v| f64::from(v).abs()).fold(0., f64::max));
            format!("{rms:.5},{peak:.5}")
        };
        let raw = measure(1.);
        let matched = measure(gain[i]);
        let mut preview = cut(i == 1);
        preview.set_gain(gain[i]);
        let frames = preview.status().duration;
        let output = dir.join(name);
        wav::export(&output, preview, &cancel).unwrap();
        let hash = sha256(&fs::read(output).unwrap())
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect::<String>();
        println!("{name},{frames},{raw},{},{matched},{hash}", gain[i]);
    }
}
