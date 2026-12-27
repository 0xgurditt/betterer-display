use super::*;

fn monitor(id: u32) -> DisplayState {
    let facts = DisplayFacts { id, serial: id, ..Default::default() };
    let key = display_key(&facts);
    DisplayState::new(facts, Kind::External, "Same model".into(), key)
}

#[test]
fn blackout_survives_delayed_reads_until_brightness_is_raised() {
    let mut d = monitor(1);
    d.brightness = 0.0;
    assert_eq!(d.ddc_level(0.0, || true, || panic!()), 0);
    d.apply_read(vcp::BRIGHTNESS, ReadResult::Value(90, 100), 1.0, || panic!());
    assert_eq!(d.brightness, 0.0);
    assert!(d.ddc_blackout);
    // A second zero must not replace the original gamma table.
    d.ddc_level(0.0, || panic!(), || panic!());
    let mut restored = false;
    assert_eq!(
        d.ddc_level(
            0.6,
            || panic!(),
            || {
                restored = true;
                true
            }
        ),
        60
    );
    assert!(restored && !d.ddc_blackout);
}

#[test]
fn failed_gamma_restore_is_retried_on_the_next_adjustment() {
    let mut d = monitor(1);
    d.ddc_level(0.0, || true, || panic!());
    d.ddc_level(0.3, || panic!(), || false);
    assert!(d.ddc_blackout);
    d.ddc_level(0.4, || panic!(), || true);
    assert!(!d.ddc_blackout);
}

#[test]
fn brightness_uses_monitor_scale_independently_of_volume() {
    let mut d = monitor(1);
    d.apply_read(vcp::BRIGHTNESS, ReadResult::Value(51, 255), 1.0, || panic!());
    d.apply_read(vcp::VOLUME, ReadResult::Value(12, 24), 1.0, || panic!());
    assert_eq!(d.brightness, 0.2);
    assert_eq!(d.volume, Some(0.5));
    assert_eq!(d.ddc_level(0.5, || panic!(), || panic!()), 128);
}

#[test]
fn unsupported_brightness_restores_saved_software_level() {
    let mut d = monitor(1);
    d.apply_read(vcp::BRIGHTNESS, ReadResult::Unsupported, 0.35, || panic!());
    assert_eq!(d.source, BrightnessSource::Software);
    assert_eq!(d.brightness, 0.35);
}

#[test]
fn transient_read_failure_keeps_confirmed_hardware_control() {
    let mut d = monitor(1);
    d.apply_read(vcp::BRIGHTNESS, ReadResult::Value(75, 100), 0.35, || panic!());
    d.apply_read(vcp::BRIGHTNESS, ReadResult::Failed, 0.35, || panic!());
    assert_eq!(d.source, BrightnessSource::Ddc);
    assert_eq!(d.brightness, 0.75);
}

#[test]
fn cannot_disconnect_last_physical_monitor_even_with_virtual_and_mirror() {
    let mut displays = vec![monitor(1)];
    assert!(!can_disconnect(&displays, 1));
    let mut helper = monitor(2);
    helper.kind = Kind::Virtual;
    let mut mirror = monitor(3);
    mirror.facts.mirror_of = Some(1);
    displays.extend([helper, mirror]);
    assert!(!can_disconnect(&displays, 1));
    displays[2].facts.mirror_of = None;
    assert!(can_disconnect(&displays, 1));
}

#[test]
fn failed_reconnect_keeps_the_retry_option() {
    let mut disabled =
        vec![DisabledDisplay { id: 1, name: "Desk".into() }, DisabledDisplay { id: 2, name: "TV".into() }];
    assert!(!reconnect_display(&mut disabled, 1, |_, _| false));
    assert_eq!(disabled.len(), 2);
    assert!(reconnect_display(&mut disabled, 1, |id, enable| id == 1 && enable));
    assert_eq!(disabled.len(), 1);
    assert_eq!(disabled[0].id, 2);
}

#[test]
fn preset_excludes_helpers_and_preserves_zero_brightness() {
    let mut physical = monitor(1);
    physical.source = BrightnessSource::Ddc;
    physical.brightness = 0.0;
    physical.hidpi_helper = Some(2);
    let mut helper = monitor(2);
    helper.hidden = true;
    let mut virtual_screen = monitor(3);
    virtual_screen.kind = Kind::Virtual;
    let entries = preset_displays(&[physical, helper, virtual_screen]);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].brightness, Some(0.0));
}

#[test]
fn preset_targets_identity_after_reordering_and_skips_missing_monitors() {
    let entries = preset_displays(&[monitor(1), monitor(2)]);
    let mut reconnected = monitor(2);
    reconnected.id = 9;
    let displays = [reconnected, monitor(3)];
    assert!(preset_target(&displays, &entries[0]).is_none());
    assert_eq!(preset_target(&displays, &entries[1]).unwrap().id, 9);
}
