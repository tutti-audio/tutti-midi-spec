use tutti_universal_sysex::DeviceId;

use super::*;

const OWN: Recipient = Recipient::Device(DeviceId::new(3).unwrap());

/// General MIDI 2 section 4.1: the volume is proportional to the square of the value, and 0 is
/// off.
///
/// Spec: gm2/rx/master-volume
#[test]
fn the_master_volume_follows_the_square_law() {
    assert_eq!(volume_gain(U14::MAX), Amplitude::UNITY);
    assert_eq!(volume_gain(U14::MIN), Amplitude::SILENT);
    let half = f64::from(8192u16) / 16_383.0;
    assert_eq!(
        volume_gain(U14::new(8192).unwrap()),
        Amplitude::clamped(half * half)
    );
}

/// M1 p.57: the volume of the device's own ID and the All Call one act together.
///
/// Spec: gm2/rx/master-volume
#[test]
fn the_two_master_volumes_multiply() {
    let half = U14::new(8192).unwrap();
    let quarter = (8192.0_f64 / 16_383.0).powi(2);
    let mut m = Master::new();
    m.set_volume(OWN, half);
    m.set_volume(Recipient::AllCall, half);
    assert!((gain(&m).get() - quarter * quarter).abs() < 1e-15);
    m.set_volume(Recipient::AllCall, U14::MAX);
    assert!((gain(&m).get() - quarter).abs() < 1e-15);
}

/// A General MIDI reset returns what the All Call messages set and the tunings, and leaves the
/// device's own knob.
///
/// Spec: gm2/rx/master-volume
#[test]
fn a_general_midi_reset_leaves_the_own_scalars() {
    let own_volume = U14::new(8192).unwrap();
    let mut m = Master::new();
    m.set_volume(OWN, own_volume);
    m.set_volume(Recipient::AllCall, U14::MIN);
    m.set_balance(Recipient::AllCall, U14::MIN);
    m.set_fine_tuning(U14::MIN);
    m.set_coarse_tuning(U7::MIN);
    reset_to_initial_status(&mut m);
    let mut own = Master::new();
    own.set_volume(OWN, own_volume);
    assert_eq!(m, own);
}
