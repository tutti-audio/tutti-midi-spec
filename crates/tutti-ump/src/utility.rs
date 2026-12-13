//! Utility messages: no-op, Jitter Reduction timestamps and Delta Clockstamps (M2-104
//! section 7.2). They carry no Group.

use tutti_units::Unit;

mod timestamp;

use crate::reserved::Reserved;
pub use timestamp::Timestamp;

/// A Utility message. These are about the stream rather than any Group, so they carry no
/// Group (M2-104 section 7.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Utility {
    /// No operation.
    Noop,
    /// Jitter Reduction (section 7.2.2).
    Jr(Jr),
    /// Delta Clockstamp (section 7.2.3).
    DeltaClockstamp(DeltaClockstamp),
}

/// Jitter Reduction Utility messages (M2-104 section 7.2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Jr {
    /// A Jitter Reduction (JR) Clock message: the sender's clock, counted in 1/31250 s ticks,
    /// which wraps around about every 2.097 s.
    Clock(Timestamp),
    /// A JR Timestamp message: the send time of the messages that follow.
    Timestamp(Timestamp),
}

/// Delta Clockstamp Utility messages (M2-104 section 7.2.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DeltaClockstamp {
    /// Ticks per quarter note.
    TicksPerQuarterNote(TicksPerQuarterNote),
    /// A Ticks Per Quarter Note of the reserved `0`, as read from the wire.
    ReservedTicksPerQuarterNote(Reserved),
    /// Ticks since the last event.
    Ticks(Ticks),
}

/// The Delta Clockstamp ticks per quarter note (`1..=65535`, M2-104
/// section 7.2.3.1); `0` is reserved. A zero read from the wire is a
/// [`DeltaClockstamp::ReservedTicksPerQuarterNote`],
/// not a value of this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 1, max = 65535))]
pub struct TicksPerQuarterNote(u16);

/// A Delta Clockstamp: ticks since the previous event (20 bits).
///
/// M2-104 section 7.2.3.2 (Delta Clockstamp (DC): Ticks Since Last Event).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 20))]
pub struct Ticks(u32);
