use super::*;

fn config() -> Config {
    Config {
        input: "keyboard".into(),
        device: "Клавиатура 1".into(),
        layout: "Virtual Piano".into(),
        output: "ЦАП / 1".into(),
        rate: 44_100,
        buffer: 256,
        display: "Экран 1".into(),
    }
}

fn draft() -> Profile {
    Profile::draft(config(), &[-14_500; 12], &[48_000; 12], Method::Sound).unwrap()
}

#[test]
fn valid_trial_needs_twelve_taps_and_bounded_signed_median_and_mad() {
    assert!(stats(&[0; 11]).is_err());
    assert!(stats(&[0; MAX_TRIALS + 1]).is_err());
    assert!(stats(&[i64::MIN; 12]).is_err());
    assert!(stats(&[i64::MAX; 12]).is_err());
    for sign in [-1, 1] {
        let mut taps = [sign * 250_000; 12];
        assert_eq!(stats(&taps).unwrap().median_us, sign * 250_000);
        taps[..6].fill(sign * 250_001);
        assert!(stats(&taps).is_err());
        taps.fill(sign * 100_000);
        taps[..6].fill(-sign * 100_000);
        assert_eq!(stats(&taps).unwrap().mad_us, 100_000);
        taps[..6].fill(-sign * 100_001);
        assert!(stats(&taps).is_err());
        taps[..6].fill(sign * 100_001);
        assert_eq!(stats(&taps).unwrap().median_us, sign * 100_001);
    }
    let mut shuffled = [12_000; 13];
    shuffled[2] = -20_000;
    shuffled[8] = 911_000;
    assert_eq!(
        stats(&shuffled).unwrap(),
        Stats {
            median_us: 12_000,
            mad_us: 0,
            count: 13
        }
    );
}

#[test]
fn one_explicit_method_selects_one_offset_and_a_distinct_comparison_id() {
    let mut profile = draft();
    let initial = profile.identity();
    assert_ne!(initial, 0);
    assert_eq!(profile.offset_us(), 48_000);
    profile.method = Method::Screen;
    assert_ne!(initial, profile.identity());
    assert_eq!(profile.offset_us(), -14_500);
    assert!(Profile::draft(config(), &[0; 12], &[0; 11], Method::Screen).is_err());
    assert!(Profile::draft(config(), &[0; 11], &[0; 12], Method::Sound).is_err());
}

#[test]
fn invalid_identity_never_reaches_disk() {
    let mut invalid = draft();
    invalid.config.output.clear();
    assert!(Profile::load(&invalid.config).is_err());
    assert!(invalid.save().is_err());
    invalid.config = config();
    invalid.config.device.push('\0');
    assert!(invalid.validate().is_err());
    invalid.config = config();
    invalid.config.rate = 0;
    assert!(invalid.validate().is_err());
    invalid.config = config();
    invalid.config.buffer = 0;
    assert!(invalid.validate().is_err());
    invalid.config = config();
    invalid.config.display = "x".repeat(4097);
    assert!(invalid.validate().is_err());
    let _ = has_profiles();
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!(
            "pianino-p04-{}-{name}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn t11_t28_draft_cancel_change_every_device_field_and_restore() {
    let tmp = Scratch::new("restore");
    let folder = &tmp.0;
    let first = draft();
    let load = |key: &Config| Profile::load_in(key, folder).unwrap();
    assert_eq!(load(&first.config), None);
    first.save_in(folder).unwrap();
    let mut proposed = first.clone();
    proposed.method = Method::Screen;
    assert_eq!(load(&first.config).as_ref(), Some(&first));
    let mut keys = vec![config(); 7];
    keys[0].device.push('2');
    keys[1].input = "midi".into();
    keys[2].layout = "Studio".into();
    keys[3].output.push('2');
    keys[4].rate = 48_000;
    keys[5].buffer *= 2;
    keys[6].display.push('2');
    for key in keys {
        assert_eq!(load(&key), None);
        proposed.config = key;
        proposed.save_in(folder).unwrap();
        assert_eq!(load(&proposed.config).as_ref(), Some(&proposed));
        assert_eq!(load(&first.config).as_ref(), Some(&first));
    }
    proposed.config = first.config.clone();
    proposed.timestamp += 1;
    proposed.save_in(folder).unwrap();
    assert!(first.save_in(folder).is_err());
    assert_eq!(load(&first.config), Some(proposed));
}

#[test]
fn mono_or_other_endpoint_profile_never_masquerades_as_current_stereo() {
    let tmp = Scratch::new("stereo-route");
    let mut mono = draft();
    mono.config.output = "endpoint-A | WASAPI · 48000 Гц · 2 кан. · 32 бит".into();
    mono.save_in(&tmp.0).unwrap();
    let mono_path = mono.config.path_in(&tmp.0);
    let mono_bytes = fs::read(&mono_path).unwrap();

    let mut stereo = mono.clone();
    stereo.config.output.push_str(" · источник 2 кан.");
    assert_ne!(mono.config.key(), stereo.config.key());
    assert_ne!(mono.identity(), stereo.identity());
    assert_eq!(Profile::load_in(&stereo.config, &tmp.0).unwrap(), None);
    assert!(Profile::decode(&stereo.config, &mono_bytes).is_err());

    stereo.save_in(&tmp.0).unwrap();
    assert_eq!(
        Profile::load_in(&stereo.config, &tmp.0).unwrap(),
        Some(stereo.clone())
    );
    for key in [
        Config {
            output: stereo.config.output.replace("endpoint-A", "endpoint-B"),
            ..stereo.config.clone()
        },
        Config {
            buffer: stereo.config.buffer * 2,
            ..stereo.config.clone()
        },
    ] {
        assert_eq!(Profile::load_in(&key, &tmp.0).unwrap(), None);
    }
    assert_eq!(fs::read(mono_path).unwrap(), mono_bytes);
    assert_eq!(Profile::load_in(&mono.config, &tmp.0).unwrap(), Some(mono));
}

#[test]
fn another_buffer_policy_cannot_reuse_calibration_with_the_same_endpoint_and_capacity() {
    use pianino_output::latency::BufferProfile;
    let tmp = Scratch::new("buffer-policy");
    let mut stable = draft();
    stable.config.output = BufferProfile::Stable.identity("endpoint-A", "same negotiated stream");
    stable.save_in(&tmp.0).unwrap();
    let old = fs::read(stable.config.path_in(&tmp.0)).unwrap();
    let mut low = stable.clone();
    low.config.output = BufferProfile::LowLatency.identity("endpoint-A", "same negotiated stream");
    assert_eq!(stable.config.buffer, low.config.buffer);
    assert_ne!(stable.config.key(), low.config.key());
    assert_ne!(stable.identity(), low.identity());
    assert_eq!(Profile::load_in(&low.config, &tmp.0).unwrap(), None);
    assert!(Profile::decode(&low.config, &old).is_err());
    low.save_in(&tmp.0).unwrap();
    assert_eq!(
        Profile::load_in(&stable.config, &tmp.0).unwrap(),
        Some(stable)
    );
    assert_eq!(Profile::load_in(&low.config, &tmp.0).unwrap(), Some(low));
}

#[test]
fn interrupted_stage_damage_and_size_limit_cannot_replace_a_profile() {
    let tmp = Scratch::new("error");
    let folder = &tmp.0;
    let profile = draft();
    let key = &profile.config;
    let path = key.path_in(folder);
    let stage = path.with_extension("writing");
    profile.save_in(folder).unwrap();
    let bytes = fs::read(&path).unwrap();
    fs::write(&stage, b"pending").unwrap();
    assert!(profile.save_in(folder).is_err());
    assert_eq!(fs::read(&stage).unwrap(), b"pending");
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::remove_file(stage).unwrap();
    for i in 0..bytes.len() {
        assert!(Profile::decode(key, &bytes[..i]).is_err());
        let mut corrupt = bytes.clone();
        corrupt[i] ^= 1;
        assert!(Profile::decode(key, &corrupt).is_err());
    }
    let mut other = key.clone();
    other.rate = 48_000;
    assert!(Profile::decode(&other, &bytes).is_err());
    let mut invalid = profile.clone();
    invalid.screen.count = 0;
    let mut data = invalid.payload();
    data.extend(sha256(&data));
    assert!(Profile::decode(key, &data).is_err());
    fs::write(&path, vec![0; MAX_BYTES as usize + 1]).unwrap();
    assert!(Profile::load_in(key, folder).is_err());
    assert!(profile.save_in(folder).is_err());
    assert_eq!(fs::metadata(path).unwrap().len(), MAX_BYTES + 1);
}
