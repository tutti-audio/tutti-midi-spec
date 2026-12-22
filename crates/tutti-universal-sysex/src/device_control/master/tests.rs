use super::*;
use crate::DeviceId;

const OWN: Recipient = Recipient::Device(DeviceId::new(3).unwrap());

fn u14(value: u16) -> U14 {
    U14::new(value).unwrap()
}

/// GM2 section 4.1: the volume is proportional to the square of the value, and 0 is off.
///
/// Spec: gm2/rx/master-volume
#[test]
fn the_master_volume_follows_the_square_law() {
    assert_eq!(volume_gain(U14::MAX), Amplitude::UNITY);
    assert_eq!(volume_gain(U14::MIN), Amplitude::SILENT);
    let half = f64::from(8192u16) / 16_383.0;
    assert_eq!(volume_gain(u14(8192)), Amplitude::clamped(half * half));
}

/// M1 p.57: the volume and the balance received on the own ID and on the All Call ID are
/// tracked apart, so each acts on the whole device and neither forgets the other.
///
/// Spec: rp-013/rx/master-volume-and-balance
#[test]
fn the_own_and_the_all_call_scalars_are_kept_apart() {
    let mut m = Master::new();
    m.set_volume(OWN, u14(8192));
    m.set_volume(Recipient::AllCall, U14::MIN);
    assert_eq!(m.volume_gain(), Amplitude::SILENT);
    m.set_volume(Recipient::AllCall, U14::MAX);
    assert_eq!(m.volume_gain(), volume_gain(u14(8192)));
    m.set_balance(OWN, U14::MIN);
    m.set_balance(Recipient::AllCall, U14::MAX);
    assert_eq!(m.balances(), [U14::MAX, U14::MIN]);
}

/// CA-025: fine tuning is 100/8192 cents a step about 2000H, coarse a semitone about 40H, and
/// they add.
///
/// Spec: ca-025/rx/master-tuning
#[test]
fn the_fine_and_coarse_tunings_add() {
    let mut m = Master::new();
    assert_eq!(m.tuning(), Semitones::new(0.0));
    m.set_coarse(U7::new(0x42).unwrap());
    m.set_fine(u14(0x3000));
    assert_eq!(m.tuning(), Semitones::new(2.5));
    m.set_fine(U14::MIN);
    assert_eq!(m.tuning(), Semitones::new(1.0));
}

/// A General MIDI reset returns what the All Call messages set and the tunings, and leaves the
/// device's own knob.
///
/// Spec: gm2/rx/master-volume
#[test]
fn a_general_midi_reset_leaves_the_own_scalars() {
    let mut m = Master::new();
    m.set_volume(OWN, u14(8192));
    m.set_volume(Recipient::AllCall, U14::MIN);
    m.set_balance(Recipient::AllCall, U14::MIN);
    m.set_fine(U14::MIN);
    m.set_coarse(U7::MIN);
    m.reset_to_general_midi();
    let mut own = Master::new();
    own.set_volume(OWN, u14(8192));
    assert_eq!(m, own);
}
