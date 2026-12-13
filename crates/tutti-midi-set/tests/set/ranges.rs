//! Ranges wider than a word, and a set as its bits.

use tutti_midi_set::Set;

use crate::slots::{Slot16, Slot128, Slot256};

/// A set over 128 or 256 slots holds each across its word boundary, counts, and finds the first
/// member at or above a slot.
#[test]
fn wide_sets_hold_every_slot_of_their_range() {
    let mut keys = Set::<Slot128>::EMPTY;
    for slot in [0, 63, 64, 127] {
        assert!(keys.insert(Slot128(slot)));
    }
    assert_eq!(keys.len(), 4);
    assert_eq!(
        keys.iter().map(|k| k.0).collect::<Vec<_>>(),
        [0, 63, 64, 127]
    );
    assert_eq!(keys.iter_from(Slot128(1)).next(), Some(Slot128(63)));
    assert_eq!(keys.iter_from(Slot128(64)).next(), Some(Slot128(64)));
    assert_eq!(keys.iter_from(Slot128(127)).next(), Some(Slot128(127)));
    keys.remove(Slot128(127));
    assert_eq!(keys.iter_from(Slot128(65)).next(), None);
    assert_eq!(Set::<Slot128>::ALL.len(), 128);

    let mut ids = Set::<Slot256>::EMPTY;
    for slot in [0u8, 127, 128, 255] {
        assert!(ids.insert(Slot256(slot)));
    }
    assert_eq!(
        ids.iter().map(|k| k.0).collect::<Vec<_>>(),
        [0, 127, 128, 255]
    );
    assert_eq!(
        ids.iter().rev().map(|k| k.0).collect::<Vec<_>>(),
        [255, 128, 127, 0]
    );
    assert_eq!(ids.iter_from(Slot256(128)).next(), Some(Slot256(128)));
    assert_eq!(Set::<Slot256>::ALL.len(), 256);
}

/// A set is its bits: bit n is slot n.
#[test]
fn a_set_names_the_slots_of_its_bits() {
    let set = Set::<Slot16>::new(0b1000_0000_0000_0101).unwrap();
    let named: Vec<u8> = set.iter().map(|s| s.0).collect();
    assert_eq!(named, [0, 2, 15]);
    assert!(set.contains(Slot16(15)));
    assert!(!set.contains(Slot16(1)));
    assert_eq!(set.bits(), 0x8005);
}
