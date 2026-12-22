//! [`Form`]: a packet's place in a multi-packet message.

/// Where a packet sits in a message that spans several packets: `Complete` (the whole
/// message), `Start`, `Continue` or `End`.
///
/// It is used by System Exclusive packets, UMP Stream text packets and Flex Data text
/// packets, which carry the same two bits (M2-104 Tables 18 and 19, sections 7.1 and
/// 7.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Form {
    /// The whole message.
    Complete,
    /// The first packet.
    Start,
    /// A middle packet.
    Continue,
    /// The last packet.
    End,
}

impl Form {
    /// Whether a part of this form starts the message: `Complete` or `Start`.
    #[must_use]
    pub const fn opens(self) -> bool {
        matches!(self, Self::Complete | Self::Start)
    }

    /// Whether a part of this form ends the message: `Complete` or `End`.
    #[must_use]
    pub const fn closes(self) -> bool {
        matches!(self, Self::Complete | Self::End)
    }

    /// The form of the next packet of a sequence: a first packet is a `Complete`
    /// when nothing follows it and a `Start` otherwise, a later one an `End`
    /// or a `Continue`.
    pub(crate) const fn new(started: bool, more: bool) -> Self {
        match (started, more) {
            (false, false) => Self::Complete,
            (false, true) => Self::Start,
            (true, true) => Self::Continue,
            (true, false) => Self::End,
        }
    }

    /// The form the two low bits of `bits` name; the higher bits are not read.
    pub(crate) const fn from_bits(bits: u32) -> Self {
        match bits & 0x3 {
            0 => Self::Complete,
            1 => Self::Start,
            2 => Self::Continue,
            _ => Self::End,
        }
    }

    /// The two bits on the wire.
    pub(crate) const fn bits(self) -> u32 {
        match self {
            Self::Complete => 0,
            Self::Start => 1,
            Self::Continue => 2,
            Self::End => 3,
        }
    }
}
