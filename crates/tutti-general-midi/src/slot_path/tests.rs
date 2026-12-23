use tutti_midi1::U14;

use super::*;

/// General MIDI 2 sections 4.4 and 4.5: the Reverb is slot `01 01` and the Chorus `01 02`, the
/// MSB and LSB of one 14-bit slot number.
#[test]
fn the_effects_are_slots_01_01_and_01_02() {
    let slot = |number| [SlotNumber(U14::new(number).unwrap())];
    assert_eq!(reverb().as_slice(), slot(0x0081));
    assert_eq!(chorus().as_slice(), slot(0x0082));
}
