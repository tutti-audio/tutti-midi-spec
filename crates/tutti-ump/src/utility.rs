//! Utility messages: timing information about the stream itself (M2-104 section 7.2).
//!
//! They say when messages were sent, or do nothing at all. They have no Group.

use tutti_units::Unit;

mod timestamp;

use crate::reserved::Reserved;
pub use timestamp::Timestamp;

/// A message about the stream itself, not about any Group (M2-104 section 7.2).
///
/// # Examples
///
/// ```
/// use tutti_ump::utility::Utility;
/// use tutti_ump::{Message, Ump};
///
/// let nothing = Ump::from(Message::Utility(Utility::Noop));
/// assert_eq!(nothing.words(), [0]);
/// assert_eq!(nothing.group(), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Utility {
    /// Does nothing.
    Noop,
    /// Jitter Reduction: send times, to even out uneven delivery (section 7.2.2).
    Jr(Jr),
    /// The time between events in a MIDI file (section 7.2.3).
    DeltaClockstamp(DeltaClockstamp),
}

/// Jitter Reduction messages, which carry the sender's time (M2-104 section 7.2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Jr {
    /// The sender's clock now, in ticks of 1/31250 s. It wraps about every 2.097 s.
    Clock(Timestamp),
    /// The send time of the messages that follow.
    Timestamp(Timestamp),
}

/// Timing of events in ticks, a unit that is a fraction of a beat (M2-104 section 7.2.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DeltaClockstamp {
    /// How many ticks make one quarter note (a beat, in most music).
    TicksPerQuarterNote(TicksPerQuarterNote),
    /// A tick rate of `0`, which is reserved, as read.
    ReservedTicksPerQuarterNote(Reserved),
    /// The time since the previous event, in ticks.
    Ticks(Ticks),
}

/// The number of ticks in a quarter note, 1 to 65535 (M2-104 section 7.2.3.1).
///
/// A `0` in a packet is [`DeltaClockstamp::ReservedTicksPerQuarterNote`], not a value of this
/// type.
///
/// # Examples
///
/// ```
/// use tutti_ump::utility::TicksPerQuarterNote;
///
/// assert_eq!(TicksPerQuarterNote::new(96).map(TicksPerQuarterNote::get), Some(96));
/// assert_eq!(TicksPerQuarterNote::new(0), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 1, max = 65535))]
pub struct TicksPerQuarterNote(u16);

/// Ticks since the previous event, a 20-bit number.
///
/// M2-104 section 7.2.3.2, the Delta Clockstamp that counts ticks since the last event.
///
/// # Examples
///
/// ```
/// use tutti_ump::utility::Ticks;
///
/// assert!(Ticks::new((1 << 20) - 1).is_some());
/// assert!(Ticks::new(1 << 20).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 20))]
pub struct Ticks(u32);
