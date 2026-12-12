//! The Stream ID and Stream count of System Exclusive 8 (M2-104 sections 7.8 and 7.1.8).

/// A SysEx 8 Stream ID (M2-104 §7.8): the whole byte, `0` to `255`, so every
/// `u8` is one. A receiver of `N` streams takes `0` to `N - 1`
/// ([`Sysex8StreamIds`](crate::Sysex8StreamIds)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Sysex8StreamId(u8);

impl Sysex8StreamId {
    /// The Stream ID `raw`.
    #[inline]
    #[must_use]
    pub const fn new(raw: u8) -> Self {
        Self(raw)
    }

    /// The Stream ID byte.
    #[inline]
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl From<Sysex8StreamId> for u8 {
    fn from(id: Sysex8StreamId) -> Self {
        id.0
    }
}

/// How many simultaneous SysEx 8 streams a Function Block takes (`Max Number
/// of SysEx 8 Streams`, M2-104 §7.1.8): the whole byte, where `0` is no
/// System Exclusive 8 at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Sysex8StreamCount(u8);

impl Sysex8StreamCount {
    /// The count `raw`.
    #[inline]
    #[must_use]
    pub const fn new(raw: u8) -> Self {
        Self(raw)
    }

    /// The count byte.
    #[inline]
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl From<Sysex8StreamCount> for u8 {
    fn from(count: Sysex8StreamCount) -> Self {
        count.0
    }
}
