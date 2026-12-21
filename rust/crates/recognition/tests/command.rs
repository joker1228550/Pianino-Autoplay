use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
const HOST: &str = env!("CARGO_BIN_EXE_pianino-recognize");
struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("pianino-{tag}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn stop_and_input_errors_never_damage_existing_files() {
    let tmp = Tmp::new("fail");
    let root = &tmp.0;
    let out = root.join("export.mid");
    let flag = root.join("cancel");
    fs::write(&flag, []).unwrap();
    let mut cmd = Command::new(HOST);
    cmd.args(["--basic-pitch", "missing.onnx", "missing.wav"])
        .arg(&out)
        .arg("--cancel-file")
        .arg(&flag);
    let result = cmd.output().unwrap();
    assert_eq!(result.status.code(), Some(130));
    assert!(!out.exists());
    fs::remove_file(&flag).unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(1));
    assert!(!out.exists());
    fs::write(&out, b"user bytes").unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(1));
    assert_eq!(fs::read(&out).unwrap(), b"user bytes");
}

#[test]
#[ignore = "requires the pinned model and the unmodified P06 piano render"]
fn reference_and_cancellation() {
    let model = PathBuf::from(std::env::var_os("PIANINO_PITCH_MODEL").unwrap());
    let wav = PathBuf::from(std::env::var_os("PIANINO_PITCH_TEST_WAV").unwrap());
    let tmp = Tmp::new("t18");
    let out = tmp.0.join("Тест.mid");
    let part = tmp.0.join("Тест.mid.partial");
    let mut cmd = Command::new(HOST);
    cmd.arg("--basic-pitch").arg(&model).arg(&wav).arg(&out);
    let sound = fs::read(&wav).unwrap();
    fs::write(&part, b"busy").unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(1));
    assert_eq!(fs::read(&part).unwrap(), b"busy");
    assert!(!out.exists());
    fs::remove_file(&part).unwrap();
    let result = cmd.output().unwrap();
    assert!(result.status.success(), "{result:?}");
    let bytes = fs::read(&out).unwrap();
    assert_eq!(
        bytes,
        include_bytes!("../../../fixtures/p06-transcribed.mid").as_slice()
    );
    assert_eq!(pianino_midi::parse(&bytes).unwrap().notes.len(), 53);
    assert_eq!(cmd.output().unwrap().status.code(), Some(1));
    assert_eq!(fs::read(&out).unwrap(), bytes);
    assert!(!part.exists());
    assert_eq!(fs::read(&wav).unwrap(), sound);
    use std::sync::atomic::{AtomicBool, Ordering};
    let stop = AtomicBool::new(false);
    let m = pianino_recognition::Model::open(Path::new(&model)).unwrap();
    let pcm = pianino_recognition::audio::read_wav(&wav, &stop).unwrap();
    let n = m.recognize(&pcm, &stop, |i, total| {
        assert_eq!((i, total), (1, 7));
        stop.store(true, Ordering::Release)
    });
    assert_eq!(n.unwrap_err(), pianino_recognition::CANCELLED);
    stop.store(false, Ordering::Release);
    // The one-second real-model silence regression now runs in the
    // durable native queue checkpoint probe of the same Windows workflow.
    // It also proves exact restoration without a second graph evaluation.
    assert!(m.recognize(&[f32::NAN], &stop, |_, _| {}).is_err());
}

#[test]
fn dettato_graph_check_is_read_only_and_fails_closed_without_pinned_models() {
    let tmp = Tmp::new("dettato-missing");
    let keep = tmp.0.join("user.mid");
    fs::write(&keep, b"user bytes").unwrap();
    for flag in ["--dettato-check-models", "--dettato-check-graph"] {
        let result = Command::new(HOST).arg(flag).arg(&tmp.0).output().unwrap();
        assert_eq!(result.status.code(), Some(1));
        let stdout = String::from_utf8(result.stdout).unwrap();
        assert!(!stdout.contains("status=verified"));
        assert_eq!(fs::read(&keep).unwrap(), b"user bytes");
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
    }
}

#[test]
fn experimental_dettato_host_is_explicit_and_never_overwrites_on_failure() {
    let tmp = Tmp::new("dettato-native");
    let output = tmp.0.join("out.mid");
    let flag = tmp.0.join("cancel");
    let input = tmp.0.join("source.wav");
    fs::write(&input, b"not a WAV").unwrap();
    let mut cmd = Command::new(HOST);
    cmd.arg("--dettato-native")
        .arg(&tmp.0)
        .arg(&input)
        .arg(&output)
        .arg("--cancel-file")
        .arg(&flag);
    fs::write(&flag, []).unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(130));
    fs::remove_file(&flag).unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(1));
    assert!(!output.exists());
    assert!(!tmp.0.join("out.mid.partial").exists());
    fs::write(&output, b"user bytes").unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(1));
    assert_eq!(fs::read(&output).unwrap(), b"user bytes");
    assert_eq!(fs::read(&input).unwrap(), b"not a WAV");
}

#[test]
fn experimental_acoustic_mode_never_overwrites_or_uses_basic_pitch_fallback() {
    let tmp = Tmp::new("dettato-acoustic");
    let output = tmp.0.join("new.mid");
    let source = tmp.0.join("source.wav");
    let cancel = tmp.0.join("cancel");
    fs::write(&source, b"invalid").unwrap();
    let mut cmd = Command::new(HOST);
    cmd.arg("--dettato-native-acoustic")
        .arg(&tmp.0)
        .arg(&source)
        .arg(&output)
        .arg("--cancel-file")
        .arg(&cancel);
    fs::write(&cancel, []).unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(130));
    fs::remove_file(&cancel).unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(1));
    assert!(!output.exists());
    assert!(!tmp.0.join("new.mid.partial").exists());
    fs::write(&output, b"existing").unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(1));
    assert_eq!(fs::read(&output).unwrap(), b"existing");
    assert_eq!(fs::read(&source).unwrap(), b"invalid");
}

#[test]
fn explicit_acoustic_study_preserves_existing_destination_on_failure() {
    let tmp = Tmp::new("dettato-study");
    let output = tmp.0.join("baseline.mid");
    let source = tmp.0.join("invalid.wav");
    let flag = tmp.0.join("cancel");
    fs::write(&source, b"invalid").unwrap();
    let mut cmd = Command::new(HOST);
    cmd.arg("--dettato-native-acoustic-study")
        .arg(&tmp.0)
        .arg(&source)
        .arg(&output)
        .arg("--cancel-file")
        .arg(&flag);
    fs::write(&flag, []).unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(130));
    fs::remove_file(&flag).unwrap();
    let failed = cmd.output().unwrap();
    assert_eq!(failed.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&failed.stderr).contains("acoustic_study"));
    assert!(!output.exists());
    assert!(!tmp.0.join("baseline.mid.partial").exists());
    fs::write(&output, b"original").unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(1));
    assert_eq!(fs::read(&output).unwrap(), b"original");
    assert_eq!(fs::read(&source).unwrap(), b"invalid");
}

#[test]
fn explicit_interval_preserving_mode_refuses_overwrites_and_cancelled_input() {
    let tmp = Tmp::new("dettato-lossless");
    let output = tmp.0.join("new.mid");
    let source = tmp.0.join("invalid.wav");
    let flag = tmp.0.join("cancel");
    fs::write(&source, b"invalid").unwrap();
    let mut cmd = Command::new(HOST);
    cmd.arg("--dettato-native-lossless")
        .arg(&tmp.0)
        .arg(&source)
        .arg(&output)
        .arg("--cancel-file")
        .arg(&flag);
    fs::write(&flag, []).unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(130));
    fs::remove_file(&flag).unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(1));
    assert!(!output.exists());
    assert!(!tmp.0.join("new.mid.partial").exists());
    fs::write(&output, b"original").unwrap();
    assert_eq!(cmd.output().unwrap().status.code(), Some(1));
    assert_eq!(fs::read(&output).unwrap(), b"original");
    assert_eq!(fs::read(&source).unwrap(), b"invalid");
}
