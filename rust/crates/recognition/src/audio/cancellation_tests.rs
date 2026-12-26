use super::*;
use crate::dettato::resample::RangeRate;
use std::{path::PathBuf, sync::atomic::AtomicU64};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "pianino-typed-source-{}-{}.wav",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        // Original isolated diagnostic PCM values; no musical score or fetch.
        let samples = [-32768_i16, -1, 0, 1, 32767, 17, -17, 4096];
        let data: Vec<_> = samples.into_iter().flat_map(i16::to_le_bytes).collect();
        let bytes = super::tests::riff(&[
            super::tests::chunk(b"fmt ", &super::tests::fmt(1, 1, 44100)),
            super::tests::chunk(b"data", &data),
        ]);
        fs::write(&path, bytes).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
fn typed_source_open_and_rate_preparation_keep_explicit_cancel() {
    let fixture = Fixture::new();
    let stop = AtomicBool::new(true);
    assert!(matches!(
        SourceWav::open_typed(&fixture.0, &stop),
        Err(OperationError::Cancelled)
    ));
    assert!(matches!(
        RangeRate::new_typed(48000, 44100, 100, &stop),
        Err(OperationError::Cancelled)
    ));
}

#[test]
fn typed_pcm_and_float_reads_cancel_without_publishing_a_partial_block() {
    let fixture = Fixture::new();
    let stop = AtomicBool::new(false);
    let mut source = SourceWav::open_typed(&fixture.0, &stop).unwrap();
    stop.store(true, Ordering::Release);
    let mut scratch = [0; 16];
    let mut floats = [7.; 8];
    let mut pcm = [7; 8];
    assert_eq!(
        source.read_block_into_typed(0, &mut floats, &mut scratch, &stop),
        Err(OperationError::Cancelled)
    );
    assert_eq!(floats, [0.; 8]);
    assert_eq!(
        source.read_pcm16_into_typed(0, &mut pcm, &mut scratch, &stop),
        Err(OperationError::Cancelled)
    );
    assert_eq!(pcm, [0; 8]);
}

#[test]
fn typed_rate_render_cancels_without_publishing_a_partial_block() {
    let stop = AtomicBool::new(false);
    let pcm = [0.25; 100];
    let rate = RangeRate::new_typed(48000, 44100, pcm.len(), &stop).unwrap();
    let window = rate.source_window(0, 8).unwrap();
    stop.store(true, Ordering::Release);
    let mut output = [7.; 8];
    assert_eq!(
        rate.render_typed(0, &pcm[window], &mut output, &stop),
        Err(OperationError::Cancelled)
    );
    assert_eq!(output, [0.; 8]);
}

#[test]
fn typed_source_validation_and_success_keep_legacy_identity_and_pcm() {
    let fixture = Fixture::new();
    let stop = AtomicBool::new(false);
    let mut source = SourceWav::open_typed(&fixture.0, &stop).unwrap();
    let before = fs::read(&fixture.0).unwrap();
    assert_eq!((source.rate(), source.frames()), (44100, 8));
    let mut scratch = [0; 16];
    let mut pcm = [7; 8];
    source
        .read_pcm16_into_typed(0, &mut pcm, &mut scratch, &stop)
        .unwrap();
    assert_eq!(pcm, [-32768, -1, 0, 1, 32767, 17, -17, 4096]);
    assert!(matches!(
        source.read_pcm16_into_typed(1, &mut pcm, &mut scratch, &stop),
        Err(OperationError::Fault(_))
    ));
    assert_eq!(pcm, [0; 8]);
    assert_eq!(fs::read(&fixture.0).unwrap(), before);
    assert!(matches!(
        SourceWav::open_typed(&fixture.0.with_extension("missing"), &stop),
        Err(OperationError::Fault(_))
    ));
    assert!(matches!(
        RangeRate::new_typed(44100, 44100, 8, &stop),
        Err(OperationError::Fault(_))
    ));
}

#[test]
fn directory_keeps_read_seek_and_header_faults_before_later_stop() {
    use std::io::{self, Cursor};

    #[derive(Clone, Copy)]
    enum Trigger {
        ReadError,
        SeekError,
        InvalidHeader,
        SuccessfulHeader,
    }
    struct Interrupt<'a> {
        input: Cursor<Vec<u8>>,
        stop: &'a AtomicBool,
        trigger: Trigger,
        fired: bool,
    }
    impl Read for Interrupt<'_> {
        fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
            if !self.fired && !matches!(self.trigger, Trigger::SeekError) {
                self.fired = true;
                self.stop.store(true, Ordering::Release);
                if matches!(self.trigger, Trigger::ReadError) {
                    return Err(io::Error::other("read failed before cancellation"));
                }
            }
            self.input.read(dst)
        }
    }
    impl Seek for Interrupt<'_> {
        fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
            if !self.fired && matches!(self.trigger, Trigger::SeekError) {
                self.fired = true;
                self.stop.store(true, Ordering::Release);
                return Err(io::Error::other("seek failed before cancellation"));
            }
            self.input.seek(position)
        }
    }

    let fixture = Fixture::new();
    for (trigger, expected) in [
        (Trigger::ReadError, OperationError::Fault(READ.into())),
        (Trigger::SeekError, OperationError::Fault(READ.into())),
        (
            Trigger::InvalidHeader,
            OperationError::Fault(INVALID.into()),
        ),
        (Trigger::SuccessfulHeader, OperationError::Cancelled),
    ] {
        let stop = AtomicBool::new(false);
        let mut bytes = fs::read(&fixture.0).unwrap();
        if matches!(trigger, Trigger::InvalidHeader) {
            bytes[0] = b'X';
        }
        let size = bytes.len() as u64;
        let mut reader = Interrupt {
            input: Cursor::new(bytes),
            stop: &stop,
            trigger,
            fired: false,
        };
        let error = directory_bounded_typed(&mut reader, size, true, SECONDS, &stop)
            .err()
            .unwrap();
        assert!(stop.load(Ordering::Acquire));
        assert_eq!(error, expected);
    }
}

#[test]
fn typed_rate_and_float_validation_failures_are_faults_with_zero_output() {
    let stop = AtomicBool::new(false);
    let pcm = [f32::NAN; 100];
    let rate = RangeRate::new_typed(48000, 44100, pcm.len(), &stop).unwrap();
    let window = rate.source_window(0, 8).unwrap();
    let mut output = [7.; 8];
    assert!(matches!(
        rate.render_typed(0, &pcm[window], &mut output, &stop),
        Err(OperationError::Fault(_))
    ));
    assert_eq!(output, [0.; 8]);

    let fixture = Fixture::new();
    let bytes = super::tests::riff(&[
        super::tests::chunk(b"fmt ", &super::tests::fmt(3, 1, 44100)),
        super::tests::chunk(b"data", &f32::NAN.to_le_bytes()),
    ]);
    fs::write(&fixture.0, bytes).unwrap();
    let mut source = SourceWav::open_typed(&fixture.0, &stop).unwrap();
    let mut scratch = [0; 4];
    let mut floats = [7.];
    let mut mono = [7];
    assert_eq!(
        source.read_block_into_typed(0, &mut floats, &mut scratch, &stop),
        Err(OperationError::Fault(SAMPLE.into()))
    );
    assert_eq!(floats, [0.]);
    assert_eq!(
        source.read_pcm16_into_typed(0, &mut mono, &mut scratch, &stop),
        Err(OperationError::Fault(SAMPLE.into()))
    );
    assert_eq!(mono, [0]);
}
