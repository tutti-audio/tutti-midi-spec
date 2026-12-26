//! The MIDI Protocol of a stream (M2-104 section 7.1.6.2).

use crate::MessageType;
use crate::reserved::Reserved;

/// Which MIDI Protocol a connection speaks: 1.0 or 2.0.
///
/// It decides which kind of note messages the connection carries. A number the specification
/// reserves is read as a [`MaybeReserved::Reserved`](crate::reserved::MaybeReserved::Reserved).
///
/// M2-104 section 7.1.6.2.
///
/// # Examples
///
/// ```
/// use tutti_ump::stream::Protocol;
///
/// assert_eq!(Protocol::try_from(2), Ok(Protocol::Midi2));
/// assert_eq!(Protocol::Midi2.to_string(), "MIDI 2.0");
/// assert!(Protocol::try_from(3).is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Protocol {
    /// MIDI 1.0 (`0x01`).
    Midi1 = 0x01,
    /// MIDI 2.0 (`0x02`).
    Midi2 = 0x02,
}

impl Protocol {
    /// Returns `true` if a device using this Protocol may send messages of `message_type`.
    ///
    /// `Midi1` may use every defined type except `0x4`, MIDI 2.0 Channel Voice (the MIDI 2.0 form
    /// of notes and controls). `Midi2` may use every defined type except `0x2`, MIDI 1.0 Channel
    /// Voice. A reserved type is allowed to neither.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::MessageType;
    /// use tutti_ump::stream::Protocol;
    ///
    /// assert!(Protocol::Midi1.may_use(MessageType::Midi1ChannelVoice));
    /// assert!(!Protocol::Midi1.may_use(MessageType::Midi2ChannelVoice));
    /// assert!(Protocol::Midi2.may_use(MessageType::Midi2ChannelVoice));
    /// assert!(!Protocol::Midi2.may_use(MessageType::Midi1ChannelVoice));
    /// ```
    ///
    /// # Background
    ///
    /// The rules are M2-104 sections 3.2 to 3.3.2. For MIDI 1.0, "UMP MIDI 1.0 Devices may use any
    /// of the Message Types listed in Section 3.2.1.1", which are `0x1` (System Real Time and
    /// System Common), `0x2` (Channel Voice) and `0x3` (Data Messages for System Exclusive). They
    /// "may also use" the types of section 3.2.1.2: `0x0` (Utility), `0x5` (SysEx 8 and Mixed Data
    /// Set), `0xD` (Flex Data) and `0xF` (UMP Stream). They "shall NOT use any messages from
    /// Message Type 0x4, MIDI 2.0 Channel Voice Messages."
    ///
    /// For MIDI 2.0 (section 3.3.1), the types are `0x0`, `0x1`, `0x3`, `0x4`, `0x5`, `0xD` and
    /// `0xF`, and "MIDI 2.0 Protocol Devices shall not use any messages from Message Type 0x2, MIDI
    /// 1.0 Channel Voice Messages."
    ///
    /// A type Table 4 reserves is left by sections 3.2.2 and 3.3.2 to the message that later
    /// defines it.
    #[must_use]
    pub const fn may_use(self, message_type: MessageType) -> bool {
        match message_type {
            MessageType::Utility
            | MessageType::System
            | MessageType::SysEx7
            | MessageType::Data
            | MessageType::FlexData
            | MessageType::Stream => true,
            MessageType::Midi1ChannelVoice => matches!(self, Self::Midi1),
            MessageType::Midi2ChannelVoice => matches!(self, Self::Midi2),
            MessageType::Reserved(_) => false,
        }
    }
}

/// The Protocol as M2-104 names it (section 3): `MIDI 1.0` or `MIDI 2.0`.
impl core::fmt::Display for Protocol {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Midi1 => "MIDI 1.0",
            Self::Midi2 => "MIDI 2.0",
        })
    }
}

impl TryFrom<u8> for Protocol {
    type Error = Reserved;

    /// The Protocol a byte names: `0x01` MIDI 1.0, `0x02` MIDI 2.0, any other
    /// value the reserved raw.
    fn try_from(raw: u8) -> Result<Self, Reserved> {
        match raw {
            0x01 => Ok(Self::Midi1),
            0x02 => Ok(Self::Midi2),
            n => Err(Reserved::from_wire(n)),
        }
    }
}

impl From<Protocol> for u8 {
    fn from(protocol: Protocol) -> u8 {
        protocol as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ump;

    /// Every type nibble against both Protocols (M2-104 sections 3.2.1 and 3.3.1): MIDI 1.0 may use
    /// `0x0` to `0x3`, `0x5`, `0xD` and `0xF`, not `0x4`; MIDI 2.0 may use `0x0`, `0x1`, `0x3`,
    /// `0x4`, `0x5`, `0xD` and `0xF`, not `0x2`; a reserved type is allowed to neither.
    /// Spec: m2-104/3.2#2, m2-104/3.2#3, m2-104/3.2.1.2#1, m2-104/3.3#1, m2-104/3.3.1#1,
    /// m2-104/3.3.1#2, m2-104/7.4#1, m2-104/7.1.6.2#2
    #[test]
    fn each_protocol_allows_its_own_message_types() {
        for nibble in 0..=0xFu32 {
            let message_type = Ump::masked([nibble << 28, 0, 0, 0]).message_type();
            assert_eq!(message_type.get(), nibble as u8);
            let defined = matches!(nibble, 0x0..=0x5 | 0xD | 0xF);
            assert_eq!(
                Protocol::Midi1.may_use(message_type),
                defined && nibble != 0x4,
                "MIDI 1.0, type {nibble:#x}"
            );
            assert_eq!(
                Protocol::Midi2.may_use(message_type),
                defined && nibble != 0x2,
                "MIDI 2.0, type {nibble:#x}"
            );
        }
    }
}
