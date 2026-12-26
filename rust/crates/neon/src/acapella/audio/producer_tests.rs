//! Exercise the actual producer adapters. A later Stop may suppress a
//! successful block, but it cannot relabel an already returned source fault.
use super::{
    VocalRead, WavVocal,
    analysis::PreparedVocal,
    stream::{Decoder, ExactStream},
};
use pianino_output::OperationError;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU8, Ordering},
};

struct Reader {
    action: Arc<AtomicU8>,
}

impl VocalRead for Reader {
    fn frames(&self) -> u64 {
        4
    }

    fn read_at(&mut self, _: u64, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        dst.fill(123);
        match self.action.load(Ordering::Acquire) {
            1 => {
                stop.store(true, Ordering::Release);
                Ok(dst.len())
            }
            2 => {
                stop.store(true, Ordering::Release);
                Err("actual source read fault".into())
            }
            3 => {
                stop.store(true, Ordering::Release);
                Ok(dst.len() - 1)
            }
            4 => Err("Анализ вокала отменён.".into()),
            _ => Ok(dst.len()),
        }
    }
}

struct Packet {
    action: Arc<AtomicU8>,
    at: usize,
}

impl Decoder for Packet {
    fn read_frames(&mut self, dst: &mut [i16], stop: &AtomicBool) -> Result<usize, String> {
        let count = (4 - self.at).min(dst.len());
        dst[..count].fill(123);
        self.at += count;
        match self.action.load(Ordering::Acquire) {
            1 => {
                stop.store(true, Ordering::Release);
                Ok(count)
            }
            2 => {
                stop.store(true, Ordering::Release);
                Err("actual decoder fault".into())
            }
            3 => {
                stop.store(true, Ordering::Release);
                Ok(dst.len() + 1)
            }
            _ => Ok(count),
        }
    }
}

#[test]
fn typed_producer_prepared_checkpoint_cancel_is_not_a_read_fault() {
    let action = Arc::new(AtomicU8::new(0));
    let stop = AtomicBool::new(false);
    let mut reader = PreparedVocal::prepare(
        Reader {
            action: action.clone(),
        },
        false,
        &stop,
    )
    .unwrap();
    action.store(1, Ordering::Release);
    let mut dst = [99; 4];
    assert_eq!(
        reader.read_at_typed(0, &mut dst, &stop),
        Err(OperationError::Cancelled)
    );
    assert_eq!(dst, [0; 4]);
}

#[test]
fn typed_producer_prepared_preserves_source_fault_even_when_source_sets_stop() {
    for action_kind in [2, 3, 4] {
        let action = Arc::new(AtomicU8::new(0));
        let stop = AtomicBool::new(false);
        let mut reader = PreparedVocal::prepare(
            Reader {
                action: action.clone(),
            },
            false,
            &stop,
        )
        .unwrap();
        action.store(action_kind, Ordering::Release);
        let mut dst = [99; 4];
        let result = reader.read_at_typed(0, &mut dst, &stop);
        assert!(
            matches!(&result, Err(OperationError::Fault(_))),
            "{action_kind}: {result:?}"
        );
        if action_kind == 2 {
            assert_eq!(
                result,
                Err(OperationError::Fault("actual source read fault".into()))
            );
        }
        if action_kind == 4 {
            assert_eq!(
                result,
                Err(OperationError::Fault("Анализ вокала отменён.".into()))
            );
        }
        assert_eq!(dst, [0; 4]);
    }
}

#[test]
fn typed_producer_exact_stream_checkpoint_cancel_is_not_a_decoder_fault() {
    let action = Arc::new(AtomicU8::new(0));
    let stop = AtomicBool::new(false);
    let mut reader = ExactStream::prepare(
        |_: &AtomicBool| {
            Ok(Packet {
                action: action.clone(),
                at: 0,
            })
        },
        &stop,
    )
    .unwrap();
    action.store(1, Ordering::Release);
    let mut dst = [99; 4];
    assert_eq!(
        reader.read_at_typed(0, &mut dst, &stop),
        Err(OperationError::Cancelled)
    );
    assert_eq!(dst, [0; 4]);
}

#[test]
fn typed_producer_exact_stream_keeps_actual_decoder_fault_after_stop() {
    for action_kind in [2, 3] {
        let action = Arc::new(AtomicU8::new(0));
        let stop = AtomicBool::new(false);
        let mut reader = ExactStream::prepare(
            |_: &AtomicBool| {
                Ok(Packet {
                    action: action.clone(),
                    at: 0,
                })
            },
            &stop,
        )
        .unwrap();
        action.store(action_kind, Ordering::Release);
        let mut dst = [99; 4];
        let result = reader.read_at_typed(0, &mut dst, &stop);
        assert!(
            matches!(&result, Err(OperationError::Fault(_))),
            "{action_kind}: {result:?}"
        );
        if action_kind == 2 {
            assert_eq!(
                result,
                Err(OperationError::Fault("actual decoder fault".into()))
            );
        }
        assert_eq!(dst, [0; 4]);
    }
}

fn wav_bytes() -> Vec<u8> {
    let mut bytes = b"RIFF".to_vec();
    bytes.extend(44u32.to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(44_100u32.to_le_bytes());
    bytes.extend(88_200u32.to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(8u32.to_le_bytes());
    for sample in [123i16, -456, 789, 0] {
        bytes.extend(sample.to_le_bytes());
    }
    bytes
}

#[test]
fn typed_producer_wav_checkpoint_cancel_is_not_an_input_fault() {
    let root = crate::acapella::test_fs::TestDir::new("typed-producer-wav");
    let path = root.file("source.wav", &wav_bytes());
    let stop = AtomicBool::new(false);
    let mut reader = WavVocal::open(&path, &stop).unwrap();
    stop.store(true, Ordering::Release);
    assert!(matches!(
        WavVocal::open_typed(&path, &stop),
        Err(OperationError::Cancelled)
    ));
    assert_eq!(
        reader.begin_seek_typed(0, &stop),
        Err(OperationError::Cancelled)
    );
    assert_eq!(
        reader.seek_ready_typed(&stop),
        Err(OperationError::Cancelled)
    );
    let mut dst = [99; 4];
    let result = VocalRead::read_at_typed(&mut reader, 0, &mut dst, &stop);
    drop(reader);
    assert_eq!(result, Err(OperationError::Cancelled));
    assert_eq!(dst, [0; 4]);
}

#[test]
fn typed_producer_preparation_keeps_source_outcome_without_publishing_a_report() {
    for action_kind in [1, 2, 3, 4] {
        let stop = AtomicBool::new(false);
        let result = PreparedVocal::prepare_typed(
            Reader {
                action: Arc::new(AtomicU8::new(action_kind)),
            },
            false,
            &stop,
        );
        if action_kind == 1 {
            assert!(matches!(result, Err(OperationError::Cancelled)));
        } else {
            assert!(matches!(result, Err(OperationError::Fault(_))));
        }
    }
}

#[test]
fn typed_producer_opener_distinguishes_explicit_cancel_and_fault_with_stop() {
    let stop = AtomicBool::new(false);
    let cancelled = ExactStream::prepare_typed(
        |_: &AtomicBool| Err::<Packet, _>(OperationError::Cancelled),
        &stop,
    );
    assert!(matches!(cancelled, Err(OperationError::Cancelled)));
    assert!(!stop.load(Ordering::Acquire));
    let failed = ExactStream::prepare_typed(
        |stop: &AtomicBool| {
            stop.store(true, Ordering::Release);
            Err::<Packet, _>(OperationError::Fault("actual opener fault".into()))
        },
        &stop,
    );
    assert!(
        matches!(failed, Err(OperationError::Fault(ref error)) if error == "actual opener fault")
    );
}

#[test]
fn typed_producer_first_stream_fault_survives_cancel_pending_and_seek() {
    let action = Arc::new(AtomicU8::new(0));
    let stop = AtomicBool::new(false);
    let mut reader = ExactStream::prepare(
        |_: &AtomicBool| {
            Ok(Packet {
                action: action.clone(),
                at: 0,
            })
        },
        &stop,
    )
    .unwrap();
    action.store(2, Ordering::Release);
    let expected = OperationError::Fault("actual decoder fault".into());
    let mut dst = [99; 4];
    assert_eq!(
        reader.read_at_typed(0, &mut dst, &stop),
        Err(expected.clone())
    );
    reader.cancel_pending();
    assert_eq!(reader.check_health_typed(), Err(expected.clone()));
    assert_eq!(reader.begin_seek_typed(0, &stop), Err(expected.clone()));
    assert_eq!(reader.seek_ready_typed(&stop), Err(expected.clone()));
    assert_eq!(reader.read_at_typed(0, &mut dst, &stop), Err(expected));
    assert_eq!(dst, [0; 4]);
}

#[test]
fn typed_producer_uses_typed_decoder_outcome_without_a_late_token() {
    struct TypedDecoder;
    impl Decoder for TypedDecoder {
        fn read_frames(&mut self, _: &mut [i16], _: &AtomicBool) -> Result<usize, String> {
            panic!("typed scan must not erase the producer outcome through its String wrapper")
        }
        fn read_frames_typed(
            &mut self,
            _: &mut [i16],
            _: &AtomicBool,
        ) -> Result<usize, OperationError> {
            Err(OperationError::Cancelled)
        }
    }
    let stop = AtomicBool::new(false);
    let result = ExactStream::prepare_typed(|_: &AtomicBool| Ok(TypedDecoder), &stop);
    assert!(matches!(result, Err(OperationError::Cancelled)));
    assert!(!stop.load(Ordering::Acquire));
}

#[test]
fn typed_producer_uses_typed_vocal_outcome_without_a_late_token() {
    struct TypedReader;
    impl VocalRead for TypedReader {
        fn frames(&self) -> u64 {
            1
        }
        fn read_at(&mut self, _: u64, _: &mut [i16], _: &AtomicBool) -> Result<usize, String> {
            panic!(
                "typed preparation must not erase the producer outcome through its String wrapper"
            )
        }
        fn read_at_typed(
            &mut self,
            _: u64,
            _: &mut [i16],
            _: &AtomicBool,
        ) -> Result<usize, OperationError> {
            Err(OperationError::Cancelled)
        }
    }
    let stop = AtomicBool::new(false);
    let result = PreparedVocal::prepare_typed(TypedReader, false, &stop);
    assert!(matches!(result, Err(OperationError::Cancelled)));
    assert!(!stop.load(Ordering::Acquire));
}

#[test]
fn typed_producer_verified_stream_retains_exact_pcm_and_typed_seek_cancellation() {
    let action = Arc::new(AtomicU8::new(0));
    let stop = AtomicBool::new(false);
    let report = super::stream::analyze_report(
        &mut Packet {
            action: action.clone(),
            at: 0,
        },
        &stop,
    )
    .unwrap();
    let mut reader = ExactStream::from_verified_report_typed(
        |_: &AtomicBool| {
            Ok(Packet {
                action: action.clone(),
                at: 0,
            })
        },
        report,
        &stop,
    )
    .unwrap()
    .with_recent_seek_cache()
    .unwrap();
    let mut dst = [99; 2];
    assert_eq!(reader.read_at_typed(0, &mut dst, &stop), Ok(2));
    assert_eq!(dst, [123; 2]);
    assert_eq!(reader.begin_seek_typed(0, &stop), Ok(()));
    assert_eq!(reader.seek_ready_typed(&stop), Ok(true));
    assert_eq!(reader.read_at_typed(0, &mut dst, &stop), Ok(2));
    assert_eq!(dst, [123; 2]);
    assert!(matches!(
        reader.begin_seek_typed(5, &stop),
        Err(OperationError::Fault(_))
    ));
    stop.store(true, Ordering::Release);
    assert_eq!(
        reader.begin_seek_typed(0, &stop),
        Err(OperationError::Cancelled)
    );
    assert_eq!(
        reader.seek_ready_typed(&stop),
        Err(OperationError::Cancelled)
    );
    assert_eq!(
        reader.read_at_typed(0, &mut dst, &stop),
        Err(OperationError::Cancelled)
    );
    assert_eq!(dst, [0; 2]);
    assert_eq!(reader.check_health_typed(), Err(OperationError::Cancelled));
}

#[test]
fn typed_producer_codec_fallback_cannot_erase_native_read_fault_with_late_stop() {
    let root = crate::acapella::test_fs::TestDir::new("typed-producer-fallback");
    let mut bytes = wav_bytes();
    bytes[20..22].copy_from_slice(&6u16.to_le_bytes()); // A-law uses the existing system-codec route.
    let path = root.file("unsupported-native.wav", &bytes);
    let stop = AtomicBool::new(false);
    let native_fault = match WavVocal::open_typed(&path, &stop) {
        Err(OperationError::Fault(error)) => error,
        _ => panic!("native reader must refuse unsupported encoded WAV"),
    };
    stop.store(true, Ordering::Release);
    let fallback = OperationError::check_stop(&stop).map(|()| 4usize);
    assert_eq!(
        super::analysis::finish_codec_fallback(native_fault.clone(), fallback),
        Err(OperationError::Fault(native_fault.clone())),
    );
    assert_eq!(
        super::analysis::finish_codec_fallback(native_fault.clone(), Ok(4)),
        Ok(4)
    );
    assert_eq!(
        super::analysis::finish_codec_fallback::<usize>(
            native_fault,
            Err(OperationError::Fault("actual system decoder fault".into())),
        ),
        Err(OperationError::Fault("actual system decoder fault".into())),
    );
}

#[cfg(windows)]
#[test]
fn typed_producer_pinned_preparation_preserves_identity_cancel_and_exact_pcm() {
    use super::analysis::{Preparation, ScanProgress};
    use crate::acapella::binding::{Binding, Settings, SongIdentity};
    let root = crate::acapella::test_fs::TestDir::new("typed-producer-preparation");
    let path = root.file("source.wav", &wav_bytes());
    let stop = AtomicBool::new(false);
    let binding = Binding::attach(
        SongIdentity {
            id: 1,
            digest: [42; 32],
        },
        path.clone(),
        Settings {
            enabled: true,
            volume: 100,
            offset_ms: 0,
            normalize: false,
        },
        &stop,
    )
    .unwrap();
    let progress = ScanProgress::default();
    let request = Preparation::tracked(&stop, &progress);
    let mut reader = request.open_typed(binding.clone()).unwrap();
    assert_eq!(reader.frames(), 4);
    let mut dst = [0; 4];
    assert_eq!(reader.read_at_typed(0, &mut dst, &stop), Ok(4));
    assert_eq!(dst, [123, -456, 789, 0]);
    assert!(reader.verified_report().unwrap().matches(&binding));
    drop(reader);
    stop.store(true, Ordering::Release);
    assert!(matches!(
        request.open_typed(binding.clone()),
        Err(OperationError::Cancelled)
    ));
    stop.store(false, Ordering::Release);
    let mut changed = wav_bytes();
    changed[44] ^= 1;
    std::fs::write(&path, changed).unwrap();
    assert!(matches!(
        request.open_typed(binding),
        Err(OperationError::Fault(_))
    ));
}
