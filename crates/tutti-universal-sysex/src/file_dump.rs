//! File Dump (M1 p.40 to 43; MIDI 1.0 Detailed Specification 4.2.1, "FILE DUMP"): Universal
//! Non-Real Time System Exclusive sub-ID#1 `07`, the header, the data packet and the request
//! of a file transmitted between two devices.
//!
//! [`read()`](fn@crate::read) turns each into
//! [`FileDump`](crate::universal::NonRealTime::FileDump) of a [`Message`], and
//! [`payload`](crate::Addressed::payload) writes the bytes back. The header's
//! `<device ID>` is the message's destination ([`Addressed`](crate::Addressed)); the Header and
//! the Request also carry the device id of the source, `ss`, which is never the all-call
//! ("7F 'all-call' is NOT acceptable here"), so a [`DeviceId`].
//!
//! # Data packets
//!
//! A [`DataPacket`] is `F0 7E <device ID> 07 02 <packet #> <byte count> <data> <chksm> F7`:
//! no source id, as the specification's layout and its "137 bytes maximum" (`F0`, six bytes,
//! 128 encoded data bytes, the checksum and `F7`) have it, though its common header lists
//! one. The packet holds the file's bytes as they are stored (1 to [`PACKET_MAX_BYTES`] of
//! them); the wire carries them "7-bit-ized": each group of seven stored bytes is sent as eight,
//! the sign bits first (`0ABCDEFG`) then the low seven bits of each byte, and a short last
//! group has its sign bits in the top bits of its first byte (`0ABC0000`). `<byte count>` is
//! the number of encoded bytes less one, so a packet is at most 128 encoded bytes. `<chksm>`
//! is the XOR of every byte after `F0` up to it: the reader checks it, and a packet whose
//! checksum does not hold is [`Read::BadChecksum`](crate::universal::Read::BadChecksum);
//! the writer computes it. A byte count that does not match the bytes, or one that leaves a
//! sign byte with no byte after it, is [`Read::Malformed`](crate::universal::Read::Malformed).
//!
//! # The handshake
//!
//! A transfer is answered with the generic handshaking flags of the Sample Dump Standard plus
//! End of File (`7B` to `7F`; "For handshaking messages, the same generic set originally
//! created for Sample Dump Standard - plus a new EOF message - are to be used"). They are the
//! sample dump module's [`Handshake`](crate::sample_dump::Handshake)s, since the bytes of one
//! cannot tell which dump they belong to: a receiver answers a Header with an ACK, Wait or
//! Cancel, a Data Packet with an ACK, NAK, Wait or Cancel, and the sender ends a transfer with
//! an EOF ([`HandshakeFlag::EndOfFile`](crate::sample_dump::HandshakeFlag::EndOfFile)), which
//! needs no response. The packet number of an ACK to a Header is undefined, and that of a
//! Wait, a Cancel and an EOF is ignored.

mod read;
mod write;

use tutti_midi1::U7;
use tutti_midi1::data_types::U28;

use crate::DeviceId;
use crate::inline_list::InlineList;

pub(crate) use read::parse;

/// The most characters of a file name this crate holds. The specification gives a name "any
/// length" ("The filename may be any length, and may be omitted entirely"); this is the
/// crate's own bound.
pub const NAME_MAX_BYTES: usize = 128;

/// The most stored bytes of a data packet: 128 encoded bytes are sixteen groups of seven
/// ("this corresponds to sixteen groups of seven bytes, or 112 stored bytes").
pub const PACKET_MAX_BYTES: usize = 112;

/// The kind of file, four 7-bit ASCII bytes (`<type>`): a general description of it, of which
/// the specification recommends the associated constants.
///
/// Specification: M1 section "FILE DUMP" (pp.40 to 43), the `<type>` table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Type([U7; 4]);

impl Type {
    /// `MIDI`: a MIDI File.
    pub const MIDI: Self = Self::ascii(*b"MIDI");
    /// `MIEX`: a MIDIEX File.
    pub const MIDI_EX: Self = Self::ascii(*b"MIEX");
    /// `ESEQ`: an ESEQ File.
    pub const ESEQ: Self = Self::ascii(*b"ESEQ");
    /// `TEXT`: a 7-bit ASCII text file.
    pub const TEXT: Self = Self::ascii(*b"TEXT");
    /// `BIN `: a binary file (such as any MS-DOS file).
    pub const BINARY: Self = Self::ascii(*b"BIN ");
    /// `MAC `: a Macintosh file, sent as its MacBinary image.
    pub const MACINTOSH: Self = Self::ascii(*b"MAC ");

    const fn ascii(bytes: [u8; 4]) -> Self {
        Self([
            U7::masked(bytes[0]),
            U7::masked(bytes[1]),
            U7::masked(bytes[2]),
            U7::masked(bytes[3]),
        ])
    }

    /// The type of the four bytes, which a receiver recognises or not.
    #[must_use]
    pub const fn new(bytes: [U7; 4]) -> Self {
        Self(bytes)
    }

    /// The four bytes.
    #[must_use]
    pub const fn bytes(self) -> [U7; 4] {
        self.0
    }
}

/// Why a file name is refused.
///
/// Specification: M1 section "FILE DUMP" (pp.40 to 43), the `<NAME>` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum NameError {
    /// A character outside printable ASCII, `20` to `7E`.
    #[error("a file name holds printable ASCII (20 to 7E) only")]
    NotPrintable,
    /// More than [`NAME_MAX_BYTES`] characters.
    #[error("a file name is at most {NAME_MAX_BYTES} characters")]
    TooLong,
}

/// A file name: printable ASCII (`20` to `7E`), "terminated by the message's F7". It may be
/// empty, which asks for or sends "whatever is currently loaded". Colons and backslashes may be
/// read as path separators by a receiver. The default is no name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Name(InlineList<u8, NAME_MAX_BYTES>);

impl Name {
    /// The name `text`.
    ///
    /// # Errors
    ///
    /// [`NameError::NotPrintable`] or [`NameError::TooLong`].
    pub fn new(text: &str) -> Result<Self, NameError> {
        Self::from_bytes(text.as_bytes())
    }

    pub(crate) fn from_bytes(bytes: &[u8]) -> Result<Self, NameError> {
        if !bytes.iter().all(|byte| (0x20..=0x7E).contains(byte)) {
            return Err(NameError::NotPrintable);
        }
        InlineList::from_slice(bytes)
            .map(Self)
            .ok_or(NameError::TooLong)
    }

    /// The characters.
    ///
    /// # Panics
    ///
    /// Never: the bytes are printable ASCII.
    #[must_use]
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.as_bytes()).expect("a file name is ASCII")
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        self.0.as_slice()
    }
}

/// A File Dump Header (`07 01`): the file about to be sent, from `source` to the message's
/// destination, the receiver.
///
/// Specification: M1 section "FILE DUMP" (pp.40 to 43), "HEADER".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Header {
    /// The device id of the sender, `ss`.
    pub source: DeviceId,
    /// What kind of file it is.
    pub file_type: Type,
    /// The file's actual (un-encoded) length in bytes, four 7-bit bytes, least significant
    /// first. `0` means the length is not known, because the file is converted on the fly: the
    /// EOF then ends the transfer.
    pub length: U28,
    /// The file's name, if it has one.
    pub name: Name,
}

/// A File Dump Request (`07 03`): `source` asks the message's destination, which becomes the
/// sender, for a file.
///
/// Specification: M1 section "FILE DUMP" (pp.40 to 43), "REQUEST".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Request {
    /// The device id of the requester, `ss`, who becomes the receiver.
    pub source: DeviceId,
    /// What kind of file is wanted.
    pub file_type: Type,
    /// The file's name; none asks for whatever is currently loaded.
    pub name: Name,
}

/// Why the bytes of a file are not a data packet.
///
/// Specification: M1 section "FILE DUMP" (pp.40 to 43), "DATA PACKET".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum DataPacketError {
    /// No bytes: "one would never need to send zero bytes".
    #[error("a data packet holds at least one byte")]
    Empty,
    /// More than [`PACKET_MAX_BYTES`] bytes.
    #[error("a data packet holds at most {PACKET_MAX_BYTES} bytes")]
    TooLong,
}

/// A File Dump Data Packet (`07 02`): a sequence of the file's bytes and the packet's number.
///
/// Specification: M1 section "FILE DUMP" (pp.40 to 43), "DATA PACKET".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DataPacket {
    number: U7,
    data: InlineList<u8, PACKET_MAX_BYTES>,
}

impl DataPacket {
    /// The packet `number` (it "starts at 00 and increments with each new packet, resetting to
    /// 00 after it reaches 7FH") of the file's bytes `data`.
    ///
    /// # Errors
    ///
    /// [`DataPacketError::Empty`] or [`DataPacketError::TooLong`].
    pub fn new(number: U7, data: &[u8]) -> Result<Self, DataPacketError> {
        if data.is_empty() {
            return Err(DataPacketError::Empty);
        }
        InlineList::from_slice(data)
            .map(|data| Self { number, data })
            .ok_or(DataPacketError::TooLong)
    }

    /// The packet number.
    #[must_use]
    pub const fn number(&self) -> U7 {
        self.number
    }

    /// The file's bytes.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        self.data.as_slice()
    }
}

/// A File Dump message (Non-Real Time `07`).
///
/// Specification: M1 section "FILE DUMP", pp.40 to 43 and Table VIIa (T-8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// `01`: the file about to be sent.
    Header(Header),
    /// `02`: a sequence of the file.
    DataPacket(DataPacket),
    /// `03`: a request for a file.
    Request(Request),
}

impl AsRef<str> for Name {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl core::fmt::Display for Name {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl core::str::FromStr for Name {
    type Err = NameError;

    /// As [`new`](Name::new).
    fn from_str(text: &str) -> Result<Self, NameError> {
        Self::new(text)
    }
}
