//! [`Header`]: the first word of a Command Packet, and the Command Codes it carries.

/// Command Codes (M2-124 Table 8).
pub(crate) mod code {
    pub(crate) const INVITATION: u8 = 0x01;
    pub(crate) const INVITATION_AUTH: u8 = 0x02;
    pub(crate) const INVITATION_USER_AUTH: u8 = 0x03;
    pub(crate) const ACCEPTED: u8 = 0x10;
    pub(crate) const PENDING: u8 = 0x11;
    pub(crate) const AUTH_REQUIRED: u8 = 0x12;
    pub(crate) const USER_AUTH_REQUIRED: u8 = 0x13;
    pub(crate) const PING: u8 = 0x20;
    pub(crate) const PING_REPLY: u8 = 0x21;
    pub(crate) const RETRANSMIT_REQUEST: u8 = 0x80;
    pub(crate) const RETRANSMIT_ERROR: u8 = 0x81;
    pub(crate) const SESSION_RESET: u8 = 0x82;
    pub(crate) const SESSION_RESET_REPLY: u8 = 0x83;
    pub(crate) const NAK: u8 = 0x8F;
    pub(crate) const BYE: u8 = 0xF0;
    pub(crate) const BYE_REPLY: u8 = 0xF1;
    pub(crate) const UMP_DATA: u8 = 0xFF;
}

/// The first word of a Command Packet: the Command Code, the payload length in
/// 32-bit words and 16 bits of command-specific data (M2-124 Table 7).
///
/// A NAK carries the header of the command it refuses, so the header is a
/// value of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Header(u32);

impl Header {
    /// The header read from its word.
    #[must_use]
    pub const fn from_word(word: u32) -> Self {
        Self(word)
    }

    /// The header's word.
    #[must_use]
    pub const fn word(self) -> u32 {
        self.0
    }

    /// The Command Code.
    #[must_use]
    pub const fn code(self) -> u8 {
        (self.0 >> 24) as u8
    }

    /// The payload length in 32-bit words.
    #[must_use]
    pub const fn payload_words(self) -> u8 {
        (self.0 >> 16) as u8
    }

    /// The 16-bit command-specific data.
    #[must_use]
    pub const fn data(self) -> u16 {
        self.0 as u16
    }

    pub(crate) const fn data1(self) -> u8 {
        (self.0 >> 8) as u8
    }

    pub(crate) const fn data2(self) -> u8 {
        self.0 as u8
    }
}
