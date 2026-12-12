#![forbid(unsafe_code)]
use pianino_preview::{Preview, Tone, bank::Bank, compare};
use std::{fs, sync::atomic::AtomicBool};
fn main() {
    let bank =
        Bank::decode(&fs::read(std::env::var_os("PIANINO_LOOP_BANK").unwrap()).unwrap()).unwrap();
    let midi = fs::read("fixtures/p06-dusk.mid").unwrap();
    let song = pianino_midi::parse(&midi).unwrap();
    let flag = AtomicBool::new(false);
    let levels = compare::analyze(&song, &bank, &flag).unwrap();

    let mut cue = String::from("tone,frame,samples,unequal\n");
    for tone in [Tone::Classic, Tone::Expressive] {
        let name = if tone == Tone::Classic {
            "classic"
        } else {
            "expressive"
        };
        let def = Preview::prepare_tone(&song, &bank, 100, None, None, tone).unwrap();
        let frames = def.status().duration;
        drop(def);
        let mut player = compare::plan(&song, &bank, levels, tone).unwrap();
        let file = fs::read(
            std::env::args_os()
                .nth(if tone == Tone::Classic { 1 } else { 2 })
                .unwrap(),
        )
        .unwrap();
        assert_eq!(file.len(), 44 + (levels.longest() as usize * 2));
        let pcm: Vec<i16> = file[44..]
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        assert!(pcm[frames as usize..].iter().all(|&v| v == 0));
        for at in [
            0,
            17640,
            44100,
            72765,
            72766,
            86877,
            220500,
            221119,
            440999,
            467460,
            frames - 8024,
            frames - 1,
        ] {
            player.seek(at).unwrap();
            player.play();
            let mut block = [0; 397];
            let mut i = at as usize;
            while i < frames as usize {
                let n = player.render(&mut block);
                assert!(n > 0);
                assert_eq!(&block[..n], &pcm[i..i + n]);
                i += n;
            }
            assert_eq!(player.clipped(), 0);
            cue += &format!("{name},{at},{},0\n", frames - at);
        }
    }
    print!("{cue}");
}
