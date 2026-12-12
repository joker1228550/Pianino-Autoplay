//! Build with the three frozen Rust workspace crates. See README.md.
#[allow(dead_code)]
#[path = "../../crates/neon/src/keys.rs"]
mod keys;
use pianino_assist::majestic::{Profile, Tempo, prepare_with_tails};
use pianino_midi::Project;
use pianino_preview::{Preview, bank::Bank, wav};
use std::{env, fs, path::PathBuf, sync::atomic::AtomicBool};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let bank = Bank::decode(&fs::read(args.next().ok_or("Specify bank.bin")?)?)?;
    let out = PathBuf::from(args.next().ok_or("Specify destination directory")?);
    let p = Project::open(include_bytes!("../../fixtures/t08-tail.autoplay"))?;
    let layout = keys::Mapping::Virtual.preparation();
    let render = |fill| -> Result<_, Box<dyn std::error::Error>> {
        let prepared =
            prepare_with_tails(&p, &layout, Tempo::Keep, Profile::Preparation, Some(fill))?;
        let score = Project::new(prepared.midi()?)?;
        let onsets: Vec<_> = score
            .song()
            .notes
            .iter()
            .map(|n| (n.pitch, n.start_us))
            .collect();
        println!("fill={fill} onsets={onsets:?}");
        assert_eq!(onsets.len(), if fill { 4 } else { 2 });
        let preview = Preview::prepare(score.song(), &bank)?;
        assert_eq!(preview.shortened(), (0, 0));
        Ok(preview)
    };
    let cancel = AtomicBool::new(false);
    let gains = wav::match_levels(render(false)?, render(true)?, &cancel)?;
    for (gain, (name, fill)) in gains
        .into_iter()
        .zip([("A-classic", false), ("B-repeats", true)])
    {
        let mut preview = render(fill)?;
        println!("{name} frames={} gain={gain}", preview.status().duration);
        preview.set_gain(gain);
        wav::export(&out.join(format!("{name}.wav")), preview, &cancel)?;
    }
    Ok(())
}
