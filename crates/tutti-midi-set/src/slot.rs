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

impl MidiSlot for MidiChannel {
    type Word = u16;

    const SLOTS: u16 = u16::MAX;

    fn slot(self) -> u8 {
        self.get()
    }

    fn from_slot(slot: u8) -> Option<Self> {
        MidiChannel::new(slot)
    }
}

impl MidiSlot for MidiGroup {
    type Word = u16;

    const SLOTS: u16 = u16::MAX;

    fn slot(self) -> u8 {
        self.get()
    }

    fn from_slot(slot: u8) -> Option<Self> {
        MidiGroup::new(slot)
    }
}

impl MidiSlot for FunctionBlockId {
    type Word = u32;

    const SLOTS: u32 = u32::MAX;

    fn slot(self) -> u8 {
        self.get()
    }

    fn from_slot(slot: u8) -> Option<Self> {
        FunctionBlockId::new(slot)
    }
}

impl MidiSlot for NoteNumber {
    type Word = u128;

    const SLOTS: u128 = u128::MAX;

    fn slot(self) -> u8 {
        self.get()
    }

    fn from_slot(slot: u8) -> Option<Self> {
        NoteNumber::new(slot)
    }
}

impl MidiSlot for Sysex8StreamId {
    type Word = [u128; 2];

    const SLOTS: [u128; 2] = [u128::MAX; 2];

    fn slot(self) -> u8 {
        self.get()
    }

    fn from_slot(slot: u8) -> Option<Self> {
        Some(Sysex8StreamId::new(slot))
    }
}
