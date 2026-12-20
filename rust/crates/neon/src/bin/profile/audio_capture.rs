//! Durable sound-diagnostic inspection/recovery/analysis. Capture itself is
//! explicitly controlled by the native window's owned WASAPI thread.
use pianino_neon::audio_diagnostics::{self as audio, Inspection};
use std::{ffi::OsString, path::Path};

pub(super) fn command(args: &[OsString]) -> Option<Result<(), String>> {
    let command = args.first()?.to_str()?;
    let count = match command {
        "--audio-diagnostic-inspect" => 2,
        "--audio-diagnostic-recover" => 3,
        "--audio-diagnostic-analyze" => 6,
        "--audio-diagnostic-attach" => 5,
        _ => return None,
    };
    Some((|| {
        if args.len() != count {
            return Err("Неполная команда звуковой диагностики.".into());
        }
        let root = Path::new(&args[1]);
        let text = |i: usize| {
            args[i]
                .to_str()
                .ok_or_else(|| "Неверный параметр звуковой диагностики.".to_owned())
        };
        let report = match command {
            "--audio-diagnostic-inspect" => Inspection::open(root)?.report,
            "--audio-diagnostic-recover" => audio::recover(root, text(2)?)?.report,
            "--audio-diagnostic-analyze" => super::recognition_queue::diagnostic_audio_analyze(
                root,
                text(2)?,
                text(3)?,
                text(4)?,
                Path::new(&args[5]),
            )?,
            "--audio-diagnostic-attach" => {
                let b = super::recognition_queue::diagnostic_result_binding(
                    Path::new(&args[3]),
                    text(4)?,
                )?;
                audio::attach(
                    root,
                    text(2)?,
                    audio::AnalysisBinding {
                        engine: b.engine,
                        input_sha256: b.input_sha256,
                        input_bytes: b.input_bytes,
                        source_sha256: b.source_sha256,
                        source_bytes: b.source_bytes,
                        midi: b.midi,
                        midi_sha256: b.midi_sha256,
                        receipt: b.receipt,
                    },
                )?
                .report
            }
            _ => unreachable!(),
        };
        print!("{}", report.encode());
        Ok(())
    })())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_arguments_and_unbound_audio_cannot_be_analyzed() {
        for name in [
            "--audio-diagnostic-inspect",
            "--audio-diagnostic-recover",
            "--audio-diagnostic-analyze",
            "--audio-diagnostic-attach",
        ] {
            assert!(command(&[name.into()]).unwrap().is_err());
        }
        assert!(command(&["--capture-loopback".into()]).is_none());
        assert!(
            command(&[
                "--audio-diagnostic-analyze".into(),
                "missing".into(),
                "0".repeat(64).into(),
                "1".repeat(32).into(),
                "unknown".into(),
                "model".into()
            ])
            .unwrap()
            .is_err()
        );
    }
}
