//! The Utility messages (M2-104 section 7.2).

use tutti_units::Unit;

mod timestamp;

use crate::reserved::Reserved;
pub use timestamp::Timestamp;

/// Utility messages (M2-104 §7.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Utility {
    /// No operation.
    Noop,
    /// Jitter Reduction (§7.2.2).
    Jr(Jr),
    /// Delta Clockstamp (§7.2.3).
    DeltaClockstamp(DeltaClockstamp),
}

/// Jitter Reduction Utility messages (M2-104 §7.2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Jr {
    /// JR Clock: the sender's clock (wraps).
    Clock(Timestamp),
    /// JR Timestamp: the time of the following messages.
    Timestamp(Timestamp),
}

/// Delta Clockstamp Utility messages (M2-104 §7.2.3).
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
/// §7.2.3.1); `0` is reserved. A zero read from the wire is a
/// [`DeltaClockstamp::ReservedTicksPerQuarterNote`],
/// not a value of this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 1, max = 65535))]
pub struct TicksPerQuarterNote(u16);

/// A Delta Clockstamp: ticks since the previous event (20 bits).
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 20))]
pub struct Ticks(u32);
