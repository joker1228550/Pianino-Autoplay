//! External diagnostic only; no device, game input, music output or product changes.
#[cfg(windows)]
#[test]
fn dot_c35_p09_full_cc0_mono() {
    use pianino_neon::acapella::{
        audio::{MediaReader, VocalRead, analysis::PreparedVocal},
        binding::{Settings, SongIdentity},
    };
    use std::{path::PathBuf, sync::atomic::AtomicBool};
    let path = PathBuf::from(std::env::var_os("PIANINO_CC0_MP3").unwrap());
    let native_frames: u64 = std::env::var("PIANINO_NATIVE_MONO_FRAMES").unwrap().parse().unwrap();
    let oversized: u64 = std::env::var("PIANINO_NATIVE_MONO_OVERSIZED").unwrap().parse().unwrap();
    assert!(path.is_absolute());
    assert_eq!(path.metadata().unwrap().len(), 2_806_765);
    assert!(native_frames > 44_100 * 100);
    let stop = AtomicBool::new(false);
    let mut direct = MediaReader::open(&path, &stop).expect("P09 mono decoder open");
    let mut data = [0i16; 4096];
    let mut count = 0u64;
    let mut blocks = 0u64;
    let mut max_block = 0usize;
    let direct_error = loop {
        data.fill(99);
        match direct.read_frames(&mut data, &stop) {
            Ok(n) => {
                assert!(n <= 4096);
                assert!(data[n..].iter().all(|x| *x == 0));
                if n == 0 {
                    break None;
                }
                count += n as u64;
                blocks += 1;
                max_block = max_block.max(n);
                assert_eq!(count, direct.position());
                assert!(count <= native_frames);
            }
            Err(e) => {
                assert!(data.iter().all(|x| *x == 0));
                data.fill(99);
                assert!(direct.read_frames(&mut data, &stop).is_err());
                assert!(data.iter().all(|x| *x == 0));
                println!("P09_MONO_DIRECT_ERROR frames={count};error={e};cleared_and_poisoned=true");
                break Some(e);
            }
        }
    };
    drop(direct);
    let result = PreparedVocal::attach(
        SongIdentity { id: 1, digest: [9; 32] },
        path.clone(), Settings::default(), &stop,
    );
    match (direct_error, result) {
        (None, Ok((_binding, mut prepared))) => {
            assert_eq!(oversized,0,"SDK oversized packet observed but product unexpectedly accepted");
            assert_eq!(count,native_frames);
            assert_eq!(prepared.frames(),native_frames);
            assert_eq!(prepared.report().analysis().frames,native_frames);
            let mut replay=MediaReader::open(&path,&stop).expect("P09 mono replay open");
            let mut replayed=[0i16;4096];
            let mut at=0u64;
            let mut compared=0u64;
            while at<native_frames {
                let n=(native_frames-at).min(4096) as usize;
                assert_eq!(prepared.read_at(at,&mut data[..n],&stop).unwrap(),n);
                assert_eq!(replay.read_frames(&mut replayed[..n],&stop).unwrap(),n);
                assert!(data[..n]==replayed[..n],"P09 PCM changed on replay");
                compared+=1;
                at+=n as u64;
            }
            assert_eq!(prepared.read_at(at,&mut data,&stop).unwrap(),0);
            assert!(data.iter().all(|x| *x==0));
            assert_eq!(replay.read_frames(&mut replayed,&stop).unwrap(),0);
            println!("P09_MONO_RESULT product=accepted;frames={at};blocks={blocks};max_block={max_block};exact_replay_blocks={compared};no_oversized_sdk_packets=true");
        }
        (Some(direct_error), Err(attach_error)) => {
            let expected="Media Foundation · недопустимый размер PCM-пакета";
            println!("P09_MONO_ATTACH_ERROR error={attach_error}");
            assert!(oversized>0,"Product rejected but independent SDK had no oversized packets");
            assert_eq!(direct_error,expected);
            assert!(attach_error.contains(expected),"Attach did not report same packet guard");
            assert!(count<native_frames);
            println!("P09_MONO_RESULT product=rejected-oversized;frames_before_failure={count};native_full_frames={native_frames};oversized_sdk_packets={oversized};no_partial_publication=true");
        }
        (a,b) => panic!("Product direct/attach outcomes disagree: direct_error={} attach_ok={}",a.is_some(),b.is_ok()),
    }
}
