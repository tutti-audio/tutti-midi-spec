use tutti_universal_sysex::DeviceId;

use super::*;

const OWN: Recipient = Recipient::Device(DeviceId::new(3).unwrap());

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
    m.set_fine(U14::MIN);
    m.set_coarse(U7::MIN);
    reset_to_initial_status(&mut m);
    let mut own = Master::new();
    own.set_volume(OWN, own_volume);
    assert_eq!(m, own);
}
