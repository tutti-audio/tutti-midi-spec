//! [`Form`]: a packet's place in a multi-packet message.

/// A packet's place in a multi-packet message: the status of a System
/// Exclusive packet (Tables 18 and 19) and the Format field of a Stream or Flex
/// Data packet (M2-104 sections 7.1 and 7.5), the same two bits in each.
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
    /// The form of the next packet of a run: a first packet is a `Complete`
    /// when nothing follows it and a `Start` otherwise, a later one an `End`
    /// or a `Continue`.
    pub(crate) const fn of_run(started: bool, more: bool) -> Self {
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
