//! [`Header`]: the first word of a Command Packet, and the [`CommandCode`] it
//! carries.

use tutti_midi_derive::WireEnum;
use tutti_ump::reserved::MaybeReserved;

/// A Command Code (M2-124 Table 8): which Command Packet follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum CommandCode {
    /// Invitation (Client to Host, section 6.4).
    #[wire(0x01)]
    Invitation,
    /// Invitation with Authentication (Client to Host, section 6.9).
    #[wire(0x02)]
    InvitationWithAuth,
    /// Invitation with User Authentication (Client to Host, section 6.10).
    #[wire(0x03)]
    InvitationWithUserAuth,
    /// Invitation Reply: Accepted (Host to Client, section 6.5).
    #[wire(0x10)]
    Accepted,
    /// Invitation Reply: Pending (Host to Client, section 6.6).
    #[wire(0x11)]
    Pending,
    /// Invitation Reply: Authentication Required (Host to Client, section 6.7).
    #[wire(0x12)]
    AuthRequired,
    /// Invitation Reply: User Authentication Required (Host to Client, section
    /// 6.8).
    #[wire(0x13)]
    UserAuthRequired,
    /// Ping, sent to check that the peer is still there (section 6.13).
    #[wire(0x20)]
    Ping,
    /// Ping Reply, the answer to a Ping (section 6.14).
    #[wire(0x21)]
    PingReply,
    /// Retransmit Request, which asks the sender to send missing UMP Data Commands again (section 7.2.3).
    #[wire(0x80)]
    RetransmitRequest,
    /// Retransmit Error, which says a requested UMP Data Command cannot be sent again (section 7.2.4).
    #[wire(0x81)]
    RetransmitError,
    /// Session Reset, which restarts the numbering of UMP Data Commands (section 6.11).
    #[wire(0x82)]
    SessionReset,
    /// Session Reset Reply, the answer to a Session Reset (section 6.12).
    #[wire(0x83)]
    SessionResetReply,
    /// NAK, the refusal of a command (section 6.15).
    #[wire(0x8F)]
    Nak,
    /// Bye, which ends the Session (section 6.16).
    #[wire(0xF0)]
    Bye,
    /// Bye Reply, the answer to a Bye (section 6.17).
    #[wire(0xF1)]
    ByeReply,
    /// UMP Data, the command that carries UMPs (section 7.1).
    #[wire(0xFF)]
    UmpData,
}

/// The first word of a Command Packet: the Command Code, the payload length in
/// 32-bit words and 16 bits of command-specific data (M2-124 Table 7).
///
/// A NAK carries the header of the command it refuses, so the header is a
/// value of its own, and it keeps the Command Code it was read with: a code
/// this crate does not know reads as a reserved [`MaybeReserved`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Header(u32);

impl Header {
    /// The header of a command with `code`, `payload_words` words of payload
    /// and the 16-bit command-specific `data`.
    #[must_use]
    pub(crate) const fn new(code: CommandCode, payload_words: u8, data: u16) -> Self {
        let [data1, data2] = data.to_be_bytes();
        Self(u32::from_be_bytes([
            code.get(),
            payload_words,
            data1,
            data2,
        ]))
    }

    /// The header read from its word.
    #[must_use]
    pub(crate) const fn from_word(word: u32) -> Self {
        Self(word)
    }

    /// The header read from the 1 to 3 bytes of a command cut short by the end
    /// of its datagram: the bytes that are present, most significant first.
    pub(crate) fn from_prefix(bytes: &[u8]) -> Self {
        let mut word = [0u8; 4];
        let present = bytes.len().min(word.len());
        word[..present].copy_from_slice(&bytes[..present]);
        Self(u32::from_be_bytes(word))
    }

    /// The header's word.
    #[must_use]
    pub(crate) const fn word(self) -> u32 {
        self.0
    }

    /// The Command Code, or the reserved raw of one this crate does not know.
    #[must_use]
    pub(crate) fn code(self) -> MaybeReserved<CommandCode> {
        MaybeReserved::from_raw(self.0.to_be_bytes()[0])
    }

    /// The payload length in 32-bit words.
    #[must_use]
    pub(crate) const fn payload_words(self) -> u8 {
        self.0.to_be_bytes()[1]
    }

    /// The 16-bit command-specific data.
    #[must_use]
    pub(crate) const fn data(self) -> u16 {
        let [.., data1, data2] = self.0.to_be_bytes();
        data_of(data1, data2)
    }

    /// Command Specific Data 1: the high byte of [`data`](Self::data).
    pub(crate) const fn data1(self) -> u8 {
        self.0.to_be_bytes()[2]
    }

    /// Command Specific Data 2: the low byte of [`data`](Self::data).
    pub(crate) const fn data2(self) -> u8 {
        self.0.to_be_bytes()[3]
    }
}

/// The 16-bit Command Specific Data of a command that splits it into two bytes.
pub(crate) const fn data_of(data1: u8, data2: u8) -> u16 {
    u16::from_be_bytes([data1, data2])
}

/// A command payload word that carries a 16-bit field in its high half and nothing in the low
/// half (M2-124 Tables 30 and 31).
pub(crate) const fn word_of_high_half(half: u16) -> u32 {
    let [high, low] = half.to_be_bytes();
    u32::from_be_bytes([high, low, 0, 0])
}

/// The 16-bit field in the high half of a command payload word.
pub(crate) const fn high_half_of(word: u32) -> u16 {
    let [high, low, ..] = word.to_be_bytes();
    u16::from_be_bytes([high, low])
}
