use pianino_midi::{Project, project_file::sha256};
use pianino_preview::{Preview, Tone, bank::Bank};
use std::fs;
fn main() {
    let bank = Bank::decode(&fs::read(std::env::args().nth(1).unwrap()).unwrap()).unwrap();
    for arg in std::env::args().skip(2) {
        let p = Project::open(&fs::read(&arg).unwrap()).unwrap();
        let song = p.original();
        let id = &std::path::Path::new(&arg)
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()[..3];
        for tone in [Tone::Classic, Tone::Expressive] {
            let Ok(mut pr) = Preview::prepare_tone(song, &bank, 100, None, None, tone) else {
                println!("{id} {tone:?} rejected");
                continue;
            };
            if std::env::var_os("NEON_VERIFY_RAW").is_none() {
                pr.protect_peaks();
            }
            let mut pcm = vec![0; pr.status().duration as usize];
            let mut active = 0;
            pr.play();
            for b in pcm.chunks_mut(353) {
                assert_eq!(pr.render(b), b.len());
                active = active.max(pr.status().active);
            }
            for idx in 0..40 {
                let off = (idx * pcm.len() / 40).min(pcm.len() - 601);
                pr.seek(off as u64).unwrap();
                pr.play();
                let mut seek = [0; 601];
                pr.render(&mut seek);
                assert_eq!(&seek[..], &pcm[off..off + 601]);
            }
            let hash = sha256(
                &pcm.into_iter()
                    .flat_map(i16::to_le_bytes)
                    .collect::<Vec<_>>(),
            )
            .map(|b| format!("{b:02x}"))
            .concat();
            println!(
                "{id} {tone:?} {hash} {} {} {active} {} {} {}",
                song.notes.len(),
                pr.status().duration,
                pr.clipped(),
                pr.shortened().0,
                pr.shortened().1
            );
        }
    }
}
