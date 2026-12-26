//! The slot of a member of a small numbered range.

use crate::bits::Bits;

/// A type whose values are numbered from 0, so that a [`Set`](crate::Set) can keep one bit for
/// each.
///
/// Implement it for your own numbered type. The MIDI crates implement it for theirs: `tutti-midi1`
/// for `MidiChannel` and `NoteNumber`, and `tutti-ump` for `Group`, `function_block::Number` and
/// `sysex8::StreamId`.
///
/// # Examples
///
/// Eight drum pads, numbered 0 to 7:
///
/// ```
/// use tutti_midi_set::{Set, Slot};
///
/// #[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// struct Pad(u8);
///
/// impl Slot for Pad {
///     // Sixteen bits are enough for eight pads.
///     type Bits = u16;
///     // The low eight bits have a member.
///     const SLOTS: u16 = 0x00FF;
///
///     fn position(self) -> u8 {
///         self.0
///     }
///
///     fn from_position(slot: u8) -> Option<Self> {
///         (slot < 8).then_some(Pad(slot))
///     }
/// }
///
/// assert_eq!(Set::<Pad>::ALL.len(), 8);
/// assert_eq!(Pad::from_position(8), None);
/// ```
pub trait Slot: Copy {
    /// The integer a set of this type is stored in.
    ///
    /// Choose the narrowest of the [`Bits`] types that has a bit for every position.
    type Bits: Bits;

    /// The bits that have a member.
    ///
    /// A set of this type never has any other bit set.
    const SLOTS: Self::Bits;

    /// Returns the number of this member, counting from 0.
    fn position(self) -> u8;

    /// Returns the member at `position`, or `None` if [`SLOTS`](Self::SLOTS) has no such bit.
    fn from_position(position: u8) -> Option<Self>;
}
