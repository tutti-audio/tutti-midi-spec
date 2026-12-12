//! The Utility messages (M2-104 section 7.2).

use tutti_units::Unit;

use crate::{JrTicks, Reserved};

/// Utility messages (M2-104 §7.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Utility {
    /// No operation.
    Noop,
    /// The sender's clock (wraps).
    JrClock(JrTicks),
    /// The time of the following messages.
    JrTimestamp(JrTicks),
    /// Delta Clockstamp ticks per quarter note.
    TicksPerQuarterNote(TicksPerQuarterNote),
    /// A Ticks Per Quarter Note of the reserved `0`, as read from the wire.
    ReservedTicksPerQuarterNote(Reserved),
    /// Ticks since the last event.
    DeltaClockstamp(DeltaClockstamp),
}

/// The Delta Clockstamp ticks per quarter note (`1..=65535`, M2-104
/// §7.2.3.1); `0` is reserved. A zero read from the wire is a
/// [`Utility::ReservedTicksPerQuarterNote`](crate::Utility::ReservedTicksPerQuarterNote),
/// not a value of this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 1, max = 65535))]
pub struct TicksPerQuarterNote(u16);

/// A Delta Clockstamp: ticks since the previous event (20 bits).
#[derive(Clone, Copy, Debug, PartialEq, Default, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 20))]
pub struct DeltaClockstamp(u32);
