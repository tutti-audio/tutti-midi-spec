use tutti_universal_sysex::DeviceId;

use super::*;

const OWN: Recipient = Recipient::Device(DeviceId::new(3).unwrap());

/// General MIDI 2 section 4.1: the volume is proportional to the square of the value, and 0 is
/// off.
///
/// Spec: gm2/rx/master-volume, m1/device-control/volume-zero-is-off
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
/// Spec: gm2/rx/master-volume, m1/device-control/scalars-combine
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

/// M1 p.57, the balance control of a stereo amplifier: the centre leaves both sides alone, one
/// side gets quieter as the other stays, `00 00` is hard left and `7F 7F` hard right. The
/// quieter side follows the square of the part of the way still to go.
/// Spec: m1/device-control/balance-ends
#[test]
fn the_master_balance_quiets_the_far_side_alone() {
    let gains = |value: u16| balance_gains(U14::new(value).unwrap()).map(Amplitude::get);
    assert_eq!(gains(8192), [1.0, 1.0]);
    assert_eq!(gains(0), [1.0, 0.0]);
    assert_eq!(gains(16_383), [0.0, 1.0]);
    // Half way to hard left, and about half way to hard right.
    assert_eq!(gains(4096), [1.0, 0.25]);
    let part = f64::from(16_383u16 - 12_288) / 8_191.0;
    assert_eq!(gains(12_288), [part * part, 1.0]);
}

/// M1 p.57: the balance of the device's own ID and the All Call one act together.
/// Spec: m1/device-control/scalars-combine
#[test]
fn the_two_master_balances_multiply_side_by_side() {
    let mut m = Master::new();
    m.set_balance(OWN, U14::new(4096).unwrap());
    m.set_balance(Recipient::AllCall, U14::new(4096).unwrap());
    assert_eq!(side_gains(&m).map(Amplitude::get), [1.0, 0.0625]);
    m.set_balance(Recipient::AllCall, U14::MAX);
    assert_eq!(side_gains(&m).map(Amplitude::get), [0.0, 0.25]);
}
