//! A range that fills only part of its word: the set holds the slots of the range and no
//! other bit.

use tutti_midi_set::{MidiSet, MidiSlot};

/// Sixty-two slots in a `u64`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot62(pub(crate) u8);

impl MidiSlot for Slot62 {
    type Bits = u64;

    const SLOTS: u64 = (1 << 62) - 1;

    fn slot(self) -> u8 {
        self.0
    }

    fn from_slot(slot: u8) -> Option<Self> {
        (slot < 62).then_some(Self(slot))
    }
}

/// `ALL` is exactly the slots of the range: it counts and iterates all 62 and no more.
#[test]
fn all_holds_the_slots_of_the_range_and_no_other_bit() {
    let all = MidiSet::<Slot62>::ALL;
    assert_eq!(all.len(), 62);
    assert_eq!(all.iter().count(), 62);
    assert_eq!(all.last(), Some(Slot62(61)));
    assert_eq!(all.bits(), (1 << 62) - 1);
}

/// `new` refuses a bit that is no slot, so no set holds a member the range lacks; `masked` drops it.
#[test]
fn new_refuses_the_bits_past_the_range_and_masked_drops_them() {
    assert_eq!(MidiSet::<Slot62>::new(u64::MAX), None);
    assert_eq!(MidiSet::<Slot62>::new(1 << 62), None);
    assert_eq!(MidiSet::<Slot62>::new((1 << 62) - 1), Some(MidiSet::ALL));
    assert_eq!(MidiSet::<Slot62>::masked(u64::MAX), MidiSet::ALL);
    let set = MidiSet::<Slot62>::masked(0b11 << 62 | 1);
    assert_eq!(set.iter().collect::<Vec<_>>(), [Slot62(0)]);
}

#[cfg(feature = "serde")]
mod serde_tests {
    use super::*;

    /// Bits past the range are an error when read back, not dropped.
    #[test]
    fn a_persisted_bit_past_the_range_is_refused() {
        let json = serde_json::to_string(&MidiSet::<Slot62>::ALL).unwrap();
        let back: MidiSet<Slot62> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, MidiSet::ALL);
        assert!(serde_json::from_str::<MidiSet<Slot62>>(&u64::MAX.to_string()).is_err());
    }
}
