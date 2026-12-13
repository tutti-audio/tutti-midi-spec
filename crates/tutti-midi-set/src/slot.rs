//! The slot of a member of a small numbered range.

use crate::bits::Bits;

/// A type whose values are numbered 0, 1, 2, ... up to a fixed count, so that a
/// [`Set`](crate::Set) can store each as one bit.
///
/// This crate implements it for no type: the crate that owns a type implements it beside the
/// type (`tutti-midi1` for `MidiChannel` and `NoteNumber`, `tutti-ump` for `Group`,
/// `function_block::Number` and `sysex8::StreamId`), and a type of any other crate implements it for a
/// range of its own, over the narrowest [`Bits`] that holds it (`u16`, `u32`, `u64`, `u128` or
/// `[u128; 2]`).
pub trait Slot: Copy {
    /// The storage of a set of this slot: the bits with one set for every slot of the range.
    type Bits: Bits;

    /// A value with a bit set for every position that has a member: the only bits a set of this
    /// type may hold.
    const SLOTS: Self::Bits;

    /// Returns the position of this member, counting from 0.
    fn position(self) -> u8;

    /// The member at `position`, or `None` for a position outside [`SLOTS`](Self::SLOTS).
    fn from_position(position: u8) -> Option<Self>;
}
