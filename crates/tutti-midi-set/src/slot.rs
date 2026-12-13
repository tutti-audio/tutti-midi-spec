//! The slot of a member of a small numbered range.

use crate::bits::Bits;

/// A value that is one slot of a small numbered range, so that a [`Set`](crate::Set) of
/// it is one bit per slot.
///
/// This crate implements it for no type: the crate that owns a slot type implements it beside the
/// type (`tutti-midi1` for `MidiChannel` and `NoteNumber`, `tutti-ump` for `MidiGroup`,
/// `function_block::Id` and `sysex8::StreamId`), and a type of any other crate implements it for a
/// range of its own, over the narrowest [`Bits`] that holds it (`u16`, `u32`, `u64`, `u128` or
/// `[u128; 2]`).
pub trait Slot: Copy {
    /// The storage of a set of this slot: the bits with one set for every slot of the range.
    type Bits: Bits;

    /// The bits with one set for each slot of the range: the only bits a set of this
    /// slot may hold.
    const SLOTS: Self::Bits;

    /// The member's slot, from 0: a bit of [`SLOTS`](Self::SLOTS).
    fn slot(self) -> u8;

    /// The member of slot `slot`, or `None` for a slot outside [`SLOTS`](Self::SLOTS).
    fn from_slot(slot: u8) -> Option<Self>;
}
