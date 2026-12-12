//! The slot of a member of a small numbered range.

use crate::word::Word;
use tutti_ump::{
    MidiChannel, MidiGroup, NoteNumber, stream::FunctionBlockId, sysex::Sysex8StreamId,
};

/// A value that is one slot of a small numbered range, so that a [`MidiSet`](crate::MidiSet) of
/// it is one bit per slot.
///
/// `tutti-ump` implements it for [`MidiChannel`], [`MidiGroup`], [`FunctionBlockId`],
/// [`NoteNumber`] and [`Sysex8StreamId`]; a type of another crate implements it for a range of
/// its own, over the narrowest `Word` that holds it (`u16`, `u32`, `u64`, `u128` or
/// `[u128; 2]`).
pub trait MidiSlot: Copy {
    /// The storage of a set of this slot: a word with a bit for every slot of the range.
    type Word: Word;

    /// The word with a bit set for each slot of the range: the only bits a set of this
    /// slot may hold.
    const SLOTS: Self::Word;

    /// The member's slot, from 0: a bit of [`SLOTS`](Self::SLOTS).
    fn slot(self) -> u8;

    /// The member of slot `slot`, or `None` for a slot outside [`SLOTS`](Self::SLOTS).
    fn from_slot(slot: u8) -> Option<Self>;
}

macro_rules! slot_of {
    ($($ty:ty => $word:ty, $slots:expr, $new:expr;)*) => {$(
        impl MidiSlot for $ty {
            type Word = $word;

            const SLOTS: $word = $slots;

            fn slot(self) -> u8 {
                self.get()
            }

            fn from_slot(slot: u8) -> Option<Self> {
                $new(slot)
            }
        }
    )*};
}

slot_of! {
    MidiChannel => u16, u16::MAX, MidiChannel::new;
    MidiGroup => u16, u16::MAX, MidiGroup::new;
    FunctionBlockId => u32, u32::MAX, FunctionBlockId::new;
    NoteNumber => u128, u128::MAX, NoteNumber::new;
    Sysex8StreamId => [u128; 2], [u128::MAX; 2], |slot| Some(Sysex8StreamId::new(slot));
}
