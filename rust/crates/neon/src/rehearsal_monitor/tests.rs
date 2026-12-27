use super::*;

#[test]
fn pedal_threshold_and_note_on_zero_release_keep_the_selected_channel_state() {
    let mut monitor = Monitor::default();
    assert_eq!(monitor.pedal(), None);
    assert!(monitor.accept(3, [0x92, 60, 83]).unwrap());
    assert!(monitor.held(60) && monitor.sounding(60));
    assert!(monitor.accept(3, [0xb2, 64, 63]).unwrap());
    assert_eq!(monitor.pedal(), Some(false));
    assert!(monitor.accept(3, [0x92, 60, 0]).unwrap());
    assert!(!monitor.held(60) && !monitor.sounding(60));
    assert!(monitor.accept(3, [0x92, 60, 97]).unwrap());
    assert!(monitor.accept(3, [0xb2, 64, 64]).unwrap());
    assert!(monitor.accept(3, [0x82, 60, 31]).unwrap());
    assert!(!monitor.held(60) && monitor.sounding(60));
    assert_eq!(monitor.pedal(), Some(true));
    assert!(monitor.accept(3, [0xb2, 64, 63]).unwrap());
    assert!(!monitor.sounding(60));
    assert_eq!(monitor.pedal(), Some(false));
}

#[test]
fn wrong_channel_stray_releases_and_unrelated_messages_do_not_change_verification() {
    let mut monitor = Monitor::default();
    for data in [
        [0x91, 60, 90],
        [0xb1, 64, 127],
        [0x82, 60, 31],
        [0x92, 60, 0],
        [0xb2, 7, 127],
        [0xe2, 60, 90],
        [0xf8, 0, 0],
        [0x92, 128, 90],
        [0x92, 60, 128],
    ] {
        assert!(!monitor.accept(3, data).unwrap());
    }
    assert_eq!(monitor.pedal(), None);
    assert!(!(0..128).any(|pitch| monitor.sounding(pitch)));
    assert!(!monitor.accept(17, [0x90, 60, 90]).unwrap());
}

#[test]
fn equal_pitches_on_two_channels_and_repeated_attacks_have_independent_releases() {
    let mut monitor = Monitor::default();
    for channel in [0, 2, 2] {
        assert!(monitor.accept(0, [0x90 | channel, 60, 90]).unwrap());
    }
    assert!(monitor.accept(0, [0xb0, 64, 127]).unwrap());
    assert!(monitor.accept(0, [0x80, 60, 31]).unwrap());
    assert!(monitor.accept(0, [0x82, 60, 31]).unwrap());
    assert!(monitor.held(60));
    assert!(monitor.accept(0, [0x92, 60, 0]).unwrap());
    assert!(!monitor.held(60) && monitor.sounding(60));
    assert!(monitor.accept(0, [0xb2, 64, 0]).unwrap());
    assert!(monitor.sounding(60));
    assert!(monitor.accept(0, [0xb0, 64, 0]).unwrap());
    assert!(!monitor.sounding(60));
}

#[test]
fn changing_the_input_or_beginning_a_take_clears_only_bounded_monitor_state() {
    let mut monitor = Monitor::default();
    monitor.accept(0, [0x90, 60, 90]).unwrap();
    monitor.accept(0, [0xb0, 64, 127]).unwrap();
    monitor.accept(0, [0x80, 60, 31]).unwrap();
    monitor.accept(0, [0x92, 67, 83]).unwrap();
    monitor.clear();
    assert_eq!(monitor.pedal(), None);
    assert!(!(0..128).any(|pitch| monitor.held(pitch) || monitor.sounding(pitch)));
    assert!(!monitor.accept(3, [0x82, 67, 31]).unwrap());
    assert!(monitor.accept(3, [0x92, 67, 83]).unwrap());
    assert!(monitor.held(67));
    assert_eq!(monitor.pedal(), None);
}

#[test]
fn monitor_storage_is_bounded_and_repeated_key_overflow_is_explicit() {
    let mut monitor = Monitor::default();
    for _ in 0..u16::MAX {
        assert!(monitor.accept(1, [0x90, 60, 83]).unwrap());
    }
    assert!(monitor.accept(1, [0x90, 60, 83]).is_err());
    assert_eq!(monitor.channels[0].held[60], u16::MAX);
    assert!(std::mem::size_of_val(monitor.channels.as_ref()) < 8192);
    monitor.clear();
    assert!(!monitor.sounding(60));
}
