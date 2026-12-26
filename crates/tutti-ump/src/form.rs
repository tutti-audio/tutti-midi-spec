//! [`Form`]: a packet's place in a message of several packets.

/// Where a packet sits in a message that may take several packets.
///
/// System Exclusive packets and text packets carry it (M2-104 Tables 18 and 19, sections 7.1
/// and 7.5).
///
/// # Examples
///
/// ```
/// use tutti_ump::Form;
///
/// // A short message is one packet, which both starts and ends it.
/// assert!(Form::Complete.opens() && Form::Complete.closes());
/// assert!(Form::Start.opens() && !Form::Start.closes());
/// assert!(!Form::Continue.opens() && !Form::Continue.closes());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Form {
    /// The whole message.
    Complete,
    /// The first packet of several.
    Start,
    /// A middle packet.
    Continue,
    /// The last packet.
    End,
}

impl Form {
    /// Returns `true` for `Complete` and `Start`, which begin a message.
    ///
    /// See the example on [`Form`].
    #[must_use]
    pub const fn opens(self) -> bool {
        matches!(self, Self::Complete | Self::Start)
    }

    /// Returns `true` for `Complete` and `End`, which finish a message.
    ///
    /// See the example on [`Form`].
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
