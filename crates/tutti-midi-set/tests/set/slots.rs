//! Slot types of the range sizes a MIDI crate implements `Slot` for, so the set's own tests
//! need no MIDI crate: sixteen slots in a `u16`, thirty-two in a `u32`, 128 in a `u128`, 256 in
//! a `[u128; 2]`, and sixty-two in a `u64` (a range that does not fill its word).

use tutti_midi_set::Slot;

macro_rules! slot_type {
    ($name:ident, $bits:ty, $slots:expr, $count:expr) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) struct $name(pub(crate) u8);

        impl Slot for $name {
            type Bits = $bits;

            const SLOTS: $bits = $slots;

            fn position(self) -> u8 {
                self.0
            }

            fn from_position(slot: u8) -> Option<Self> {
                (u16::from(slot) < $count).then_some(Self(slot))
            }
        }
    };
}

slot_type!(Slot16, u16, u16::MAX, 16);
slot_type!(Slot32, u32, u32::MAX, 32);
slot_type!(Slot62, u64, (1 << 62) - 1, 62);
slot_type!(Slot128, u128, u128::MAX, 128);
slot_type!(Slot256, [u128; 2], [u128::MAX; 2], 256);
