//! The UDP payload (M2-124 section 5, "UDP Payload Format"): a signature and Command Packets.
//!
//! This module holds what a program names of the wire format: the [`CommandCode`] of a Command
//! Packet (section 5.5), the [`SequenceNumber`] of a UMP Data Command (section 5.6) and the
//! [`MAX_PACKET_SIZE`] of a UDP packet (section 5.1.1).

use alloc::vec;
use alloc::vec::Vec;
use tutti_midi_derive::WireEnum;

use crate::{Command, Header, ParseError};

/// The word every UDP payload starts with: `MIDI` in ASCII.
pub(crate) const SIGNATURE: u32 = 0x4D49_4449;

/// The most payload words a Command Packet holds: its length is one byte.
const MAX_PAYLOAD_WORDS: usize = 255;

/// The Maximum UDP Packet Size, in bytes (M2-124 section 5.1.1): "In order to avoid packet
/// fragmentation on the underlying transports, UDP packets should not exceed 1400 bytes."
/// Every UDP packet this crate builds is at most this long.
pub const MAX_PACKET_SIZE: usize = 1400;

/// A Command Code (M2-124 Table 8): which Command Packet follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum CommandCode {
    /// Invitation (Client to Host, section 6.4).
    #[wire(0x01)]
    Invitation,
    /// Invitation with Authentication (Client to Host, section 6.9).
    #[wire(0x02)]
    InvitationWithAuthentication,
    /// Invitation with User Authentication (Client to Host, section 6.10).
    #[wire(0x03)]
    InvitationWithUserAuthentication,
    /// Invitation Reply: Accepted (Host to Client, section 6.5).
    #[wire(0x10)]
    InvitationReplyAccepted,
    /// Invitation Reply: Pending (Host to Client, section 6.6).
    #[wire(0x11)]
    InvitationReplyPending,
    /// Invitation Reply: Authentication Required (Host to Client, section 6.7).
    #[wire(0x12)]
    InvitationReplyAuthenticationRequired,
    /// Invitation Reply: User Authentication Required (Host to Client, section
    /// 6.8).
    #[wire(0x13)]
    InvitationReplyUserAuthenticationRequired,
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

/// A UMP Data Command's sequence number (M2-124 section 5.6): 16 bits that
/// count up from `0x0000` and wrap to `0x0000` after `0xFFFF`.
///
/// Every value is a valid number. [`distance_from`](Self::distance_from) compares two numbers by
/// the shorter way round the 16-bit cycle (RFC 1982 serial number arithmetic), so `0x0000` is
/// one ahead of `0xFFFF`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SequenceNumber(u16);

impl SequenceNumber {
    /// The number a session's first UMP Data Command carries.
    pub const ZERO: Self = Self(0);

    /// Creates the sequence number with the value `raw`.
    #[must_use]
    pub const fn new(raw: u16) -> Self {
        Self(raw)
    }

    /// Returns the value of the number.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }

    /// The following number, `0x0000` after `0xFFFF`.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }

    /// How far `self` is ahead of `earlier`: positive when it is newer, zero
    /// when equal, negative when older. Defined over half the number space
    /// each way; a gap of exactly `0x8000` reads as behind.
    #[must_use]
    pub const fn distance_from(self, earlier: Self) -> i16 {
        self.0.wrapping_sub(earlier.0) as i16
    }
}

/// Why a UDP payload is not read at all.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub(crate) enum SignatureError {
    /// The payload is shorter than the signature.
    #[error("the payload is shorter than the 4-byte signature")]
    TooShort,
    /// The payload starts with another word, so the rest is ignored.
    #[error("the payload starts with {found:#010x}, not the signature")]
    Mismatch {
        /// The first word.
        found: u32,
    },
}

/// A command that is refused: its header, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Refused {
    /// The header of the refused command (the words that were present, for a
    /// command cut short by the end of the UDP packet).
    pub header: Header,
    /// What is wrong with it.
    pub error: ParseError,
}

/// The Command Packets of one UDP payload, in order, after its signature is
/// checked ([`Commands::new`]).
///
/// A command that is refused ends only itself, since its length is known; a
/// command cut short by the end of the payload ends the iteration.
#[derive(Clone, Debug)]
pub(crate) struct Commands<'a> {
    rest: &'a [u8],
}

impl<'a> Commands<'a> {
    /// The commands of a UDP payload, after its signature is checked.
    ///
    /// # Errors
    ///
    /// [`SignatureError`] when the payload does not start with the signature: the
    /// whole payload is to be ignored.
    pub(crate) fn new(udp_packet: &'a [u8]) -> Result<Self, SignatureError> {
        let (word, rest) = udp_packet
            .split_first_chunk::<4>()
            .ok_or(SignatureError::TooShort)?;
        let found = u32::from_be_bytes(*word);
        if found != SIGNATURE {
            return Err(SignatureError::Mismatch { found });
        }
        Ok(Self { rest })
    }
}

impl Commands<'_> {
    /// The next command with the header it arrived under, which a NAK of the
    /// command quotes as received.
    pub(crate) fn next_received(&mut self) -> Option<Result<(Header, Command), Refused>> {
        if self.rest.is_empty() {
            return None;
        }
        let Some((word, after)) = self.rest.split_first_chunk::<4>() else {
            let header = Header::from_prefix(self.rest);
            self.rest = &[];
            return Some(Err(Refused {
                header,
                error: ParseError::Truncated,
            }));
        };
        let header = Header::from_word(u32::from_be_bytes(*word));
        let words = usize::from(header.payload_words());
        let Some((bytes, after)) = after.split_at_checked(words * 4) else {
            self.rest = &[];
            return Some(Err(Refused {
                header,
                error: ParseError::Truncated,
            }));
        };
        self.rest = after;
        let mut payload = [0u32; MAX_PAYLOAD_WORDS];
        for (slot, chunk) in payload.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *slot = u32::from_be_bytes(*chunk);
        }
        Some(
            Command::decode(header, &payload[..words])
                .map(|command| (header, command))
                .map_err(|error| Refused { header, error }),
        )
    }
}

impl Iterator for Commands<'_> {
    type Item = Result<Command, Refused>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_received()
            .map(|received| received.map(|(_, command)| command))
    }
}

/// A UDP payload under construction: the signature, then commands.
#[derive(Clone, Debug)]
pub(crate) struct UdpPayloadBuilder {
    words: Vec<u32>,
}

impl Default for UdpPayloadBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl UdpPayloadBuilder {
    /// A payload holding the signature alone.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self {
            words: vec![SIGNATURE],
        }
    }

    /// Appends a command.
    #[cfg(test)]
    pub(crate) fn push(&mut self, command: &Command) {
        command.encode(&mut self.words);
    }

    /// The payload's size so far, in bytes.
    #[must_use]
    pub(crate) fn len(&self) -> usize {
        self.words.len() * 4
    }

    /// Whether no command has been appended.
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.words.len() == 1
    }

    /// The payload.
    #[must_use]
    pub(crate) fn finish(self) -> Vec<u8> {
        self.words.iter().flat_map(|w| w.to_be_bytes()).collect()
    }
}

/// Packs `commands` into UDP payloads of at most [`MAX_PACKET_SIZE`], in
/// order: a command goes in the payload being filled, or in a new one when it
/// does not fit. A command larger than the limit has a payload to itself.
pub(crate) fn pack(commands: &[Command]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut current = UdpPayloadBuilder::new();
    let mut scratch: Vec<u32> = Vec::new();
    for command in commands {
        scratch.clear();
        command.encode(&mut scratch);
        if !current.is_empty() && current.len() + scratch.len() * 4 > MAX_PACKET_SIZE {
            out.push(core::mem::take(&mut current).finish());
        }
        current.words.extend_from_slice(&scratch);
    }
    if !current.is_empty() {
        out.push(current.finish());
    }
    out
}
