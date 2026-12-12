//! T10 exercises the entire ten-minute PCM interval, with no seeks or sleeps.
use pianino_preview::{Preview, RATE, RELEASE, State, Tone, bank::Bank, live};
use std::sync::Arc;

#[test]
#[ignore = "requires the verified stock bank in PIANINO_LOOP_BANK"]
fn all_keys_and_ten_minutes_without_backing_or_a_stuck_note() {
    let bytes = std::fs::read(std::env::var_os("PIANINO_LOOP_BANK").unwrap()).unwrap();
    let bank = Bank::decode(&bytes).unwrap();
    let (mut keys, rx) = live::channel(&[]);
    let end = Arc::new(live::ManualEnd::default());
    let mut p = Preview::manual(&bank, rx, end.clone(), Tone::Classic).unwrap();
    p.play();
    let mut block = [0; 2048];
    let mut release = vec![0; RELEASE as usize + 512];
    let mut middle_c = block;
    for pitch in 36..=96 {
        keys.note(pitch, true);
        assert_eq!(p.render(&mut block), block.len());
        assert!(block.iter().any(|&x| x != 0), "pitch {pitch}");
        if pitch == 60 {
            middle_c = block;
        }
        keys.note(pitch, false);
        assert_eq!(p.render(&mut release), release.len());
        assert!(release[RELEASE as usize..].iter().all(|&x| x == 0));
    }
    let from = p.status().position;
    let until = from + 600 * u64::from(RATE);
    while p.status().position < until {
        let n = block.len().min((until - p.status().position) as usize);
        assert_eq!(p.render(&mut block[..n]), n);
        assert!(block[..n].iter().all(|&x| x == 0));
    }
    assert_eq!(keys.committed(), until);
    assert_eq!(p.status().state, State::Playing);
    keys.note(60, true);
    end.request();
    assert_eq!(p.render(&mut block), block.len());
    assert_eq!(block, middle_c);
    assert!(!end.drained(keys.committed()));
    for _ in 0..20 {
        p.render(&mut block);
    }
    assert!(end.drained(keys.committed()));
    assert_eq!(block, [0; 2048]);
    assert_eq!(p.clipped(), 0);
}
