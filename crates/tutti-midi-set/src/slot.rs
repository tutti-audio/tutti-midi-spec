//! The slot of a member of a small numbered range.

use crate::word::Word;
use tutti_ump::{
    MidiChannel, MidiGroup, NoteNumber, stream::FunctionBlockId, sysex::Sysex8StreamId,
};

/// A value that names one slot of a small range: a [`MidiChannel`], a [`MidiGroup`], a
/// [`FunctionBlockId`], a [`NoteNumber`] or a [`Sysex8StreamId`], or a range of an
/// implementor's own. Its `Word` is the storage a [`MidiSet`] of it uses, as wide as the
/// range: `u16`, `u32`, `u64`, `u128` or `[u128; 2]`. [`MidiSet::ALL`] holds every bit of
/// the word, so a range that fills only part of it makes its own `ALL` from its members.
pub trait MidiSlot: Copy {
    /// The bits of a set of this member: 16, 32, 64, 128 or 256.
    type Word: Word;

    /// The member's slot, from 0, and below the bits of [`Word`](Self::Word): a larger
    /// slot is a bug of the implementor.
    fn slot(self) -> u8;

    /// The member of slot `slot`, or `None` past the range.
    fn from_slot(slot: u8) -> Option<Self>;
}

macro_rules! slot_of {
    ($($ty:ty => $word:ty, $new:expr;)*) => {$(
        impl MidiSlot for $ty {
            type Word = $word;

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
    MidiChannel => u16, MidiChannel::new;
    MidiGroup => u16, MidiGroup::new;
    FunctionBlockId => u32, FunctionBlockId::new;
    NoteNumber => u128, NoteNumber::new;
    Sysex8StreamId => [u128; 2], |slot| Some(Sysex8StreamId::new(slot));
}
