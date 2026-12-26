//! File Dump: messages that send a whole file, such as a MIDI file, from one device to another
//! over MIDI.
//!
//! One device sends a [`Header`] describing the file, then numbered [`DataPacket`]s. A
//! [`Request`] asks for a file instead. They are MIDI System Exclusive (SysEx, MIDI's container
//! for longer data), Universal Non-Real Time with sub-ID#1 `07` (M1 pp.40 to 43; MIDI 1.0
//! Detailed Specification 4.2.1, "FILE DUMP").
//!
//! [`read()`](fn@crate::read) gives each as
//! [`FileDump`](crate::universal::NonRealTime::FileDump) of a [`Message`], and
//! [`payload`](crate::Addressed::payload) writes it back.
//!
//! The header's `<device ID>` is the destination ([`Addressed`](crate::Addressed)). The Header
//! and the Request also carry the sender's ID, `ss`, as a [`DeviceId`]: it may not be "all
//! devices" ("7F 'all-call' is NOT acceptable here").
//!
//! # Data packets
//!
//! A packet is `F0 7E <device ID> 07 02 <packet #> <byte count> <data> <chksm> F7`. It has no
//! sender ID, as the specification's layout and its "137 bytes maximum" say, though its common
//! header lists one.
//!
//! A [`DataPacket`] keeps the file's bytes as they are stored, 1 to [`PACKET_MAX_BYTES`] of
//! them. MIDI data bytes have only 7 bits, so each group of seven stored bytes is sent as eight:
//! first a byte of their top bits (`0ABCDEFG`), then the low seven bits of each. A short last
//! group has its top bits at the top of that first byte (`0ABC0000`).
//!
//! `<byte count>` is the number of sent data bytes less one, so at most 128 are sent. `<chksm>`
//! is the XOR of every byte after `F0` before it. The writer computes it, and a wrong one reads
//! as [`Read::BadChecksum`](crate::universal::Read::BadChecksum). A count that does not match
//! the bytes, or leaves a top-bits byte with nothing after it, is
//! [`Read::Malformed`](crate::universal::Read::Malformed).
//!
//! # The handshake
//!
//! The receiver answers with short flags, the same ones as the Sample Dump Standard plus End of
//! File (`7B` to `7F`; "For handshaking messages, the same generic set originally created for
//! Sample Dump Standard - plus a new EOF message - are to be used"). They are
//! [`sample_dump::Handshake`](crate::sample_dump::Handshake)s, since their bytes do not say
//! which kind of dump they belong to.
//!
//! - A Header is answered with ACK (go on), Wait or Cancel.
//! - A Data Packet is answered with ACK, NAK (send again), Wait or Cancel.
//! - The sender ends with End of File
//!   ([`HandshakeFlag::EndOfFile`](crate::sample_dump::HandshakeFlag::EndOfFile)), which needs
//!   no answer.
//!
//! The packet number of an ACK to a Header is undefined, and that of a Wait, Cancel or EOF is
//! ignored.

mod read;
mod write;

use tutti_midi1::U7;
use tutti_midi1::data_types::U28;

use crate::DeviceId;
use crate::inline_list::InlineList;

pub(crate) use read::parse;

/// The most characters of a file name kept here.
///
/// The specification allows any length ("The filename may be any length, and may be omitted
/// entirely"). This limit is the crate's own.
pub const NAME_MAX_BYTES: usize = 128;

/// The most file bytes in one data packet.
///
/// 128 sent bytes are sixteen groups of seven ("this corresponds to sixteen groups of seven bytes,
/// or 112 stored bytes").
pub const PACKET_MAX_BYTES: usize = 112;

/// What kind of file is sent, as four ASCII characters (`<type>`).
///
/// The constants are the types the specification recommends. Specification: M1 section "FILE
/// DUMP" (pp.40 to 43), the `<type>` table.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::file_dump::Type;
///
/// assert_eq!(Type::MIDI.bytes().map(|b| b.get()), *b"MIDI");
/// assert_eq!(Type::new(Type::MIDI.bytes()), Type::MIDI);
/// ```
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

    /// Creates a type from four bytes. A receiver may or may not recognise it.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn new(bytes: [U7; 4]) -> Self {
        Self(bytes)
    }

    /// Returns the four bytes.
    ///
    /// See [the type's example](Self#examples).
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

/// A file name of printable ASCII (`20` to `7E`), "terminated by the message's F7".
///
/// An empty name asks for, or sends, "whatever is currently loaded". A receiver may read colons and
/// backslashes as path separators. The default is empty.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::file_dump::{Name, NameError};
///
/// assert_eq!(Name::new("SONG.MID").unwrap().as_str(), "SONG.MID");
/// assert_eq!(Name::default().as_str(), "");
/// assert_eq!(Name::new("a\tb"), Err(NameError::NotPrintable));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Name(InlineList<u8, NAME_MAX_BYTES>);

impl Name {
    /// Creates a name from `text`.
    ///
    /// See [the type's example](Self#examples).
    ///
    /// # Errors
    ///
    /// Returns [`NameError::NotPrintable`] if a character is outside `20` to `7E`, and
    /// [`NameError::TooLong`] if there are more than [`NAME_MAX_BYTES`].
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

    /// Returns the name as text.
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

/// A File Dump Header (`07 01`): announces the file about to be sent.
///
/// It goes from `source` to the message's destination, the receiver. Specification: M1 section
/// "FILE DUMP" (pp.40 to 43), "HEADER".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Header {
    /// The device id of the sender, `ss`.
    pub source: DeviceId,
    /// What kind of file it is.
    pub file_type: Type,
    /// The file's length in bytes before encoding, sent as four 7-bit bytes, least significant
    /// first. `0` means unknown, as when the file is converted while it is sent; the End of
    /// File then ends the transfer.
    pub length: U28,
    /// The file's name, if it has one.
    pub name: Name,
}

/// A File Dump Request (`07 03`): `source` asks the message's destination to send it a file.
///
/// Specification: M1 section "FILE DUMP" (pp.40 to 43), "REQUEST".
///
/// # Examples
///
/// Device 1 asking device 0 for a MIDI file:
///
/// ```
/// use tutti_universal_sysex::DeviceId;
/// use tutti_universal_sysex::file_dump::{Message, Name, Request, Type};
/// use tutti_universal_sysex::universal::NonRealTime;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let request = Request {
///     source: DeviceId::new(1).unwrap(),
///     file_type: Type::MIDI,
///     name: Name::new("A").unwrap(),
/// };
/// let message = Message::Request(request);
/// let addressed = Addressed {
///     device_id: Recipient::Device(DeviceId::DEFAULT),
///     message: Universal::NonRealTime(NonRealTime::FileDump(message)),
/// };
/// let bytes: Vec<u8> = addressed.payload().as_slice().iter().map(|b| b.get()).collect();
/// // Header, `07 03`, the sender, the type and the name.
/// assert_eq!(bytes, *b"\x7E\x00\x07\x03\x01MIDIA");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Request {
    /// The device id of the requester, `ss`, who becomes the receiver.
    pub source: DeviceId,
    /// What kind of file is wanted.
    pub file_type: Type,
    /// The file's name; none asks for whatever is currently loaded.
    pub name: Name,
}

/// Why bytes cannot make a data packet (M1 section "FILE DUMP", "DATA PACKET").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum DataPacketError {
    /// There are no bytes: "one would never need to send zero bytes".
    #[error("a data packet holds at least one byte")]
    Empty,
    /// More than [`PACKET_MAX_BYTES`] bytes.
    #[error("a data packet holds at most {PACKET_MAX_BYTES} bytes")]
    TooLong,
}

/// A File Dump Data Packet (`07 02`): a piece of the file and its number.
///
/// Specification: M1 section "FILE DUMP" (pp.40 to 43), "DATA PACKET".
///
/// # Examples
///
/// One byte, `FF`, goes out as two 7-bit bytes and a checksum:
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_universal_sysex::DeviceId;
/// use tutti_universal_sysex::file_dump::{DataPacket, Message};
/// use tutti_universal_sysex::universal::NonRealTime;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let packet = DataPacket::new(U7::MIN, &[0xFF]).unwrap();
/// let message = Message::DataPacket(packet);
/// let addressed = Addressed {
///     device_id: Recipient::Device(DeviceId::DEFAULT),
///     message: Universal::NonRealTime(NonRealTime::FileDump(message)),
/// };
/// let bytes: Vec<u8> = addressed.payload().as_slice().iter().map(|b| b.get()).collect();
/// // `07 02`, packet 0, count 1 (two bytes), top bit, low bits, checksum.
/// assert_eq!(bytes, [0x7E, 0x00, 0x07, 0x02, 0x00, 0x01, 0x40, 0x7F, 0x45]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DataPacket {
    number: U7,
    data: InlineList<u8, PACKET_MAX_BYTES>,
}

impl DataPacket {
    /// Creates packet `number` carrying the file bytes `data`.
    ///
    /// The number "starts at 00 and increments with each new packet, resetting to 00 after it
    /// reaches 7FH".
    ///
    /// # Errors
    ///
    /// Returns [`DataPacketError::Empty`] if `data` is empty, and [`DataPacketError::TooLong`]
    /// if it has more than [`PACKET_MAX_BYTES`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::file_dump::{DataPacket, DataPacketError, PACKET_MAX_BYTES};
    ///
    /// let empty = DataPacket::new(U7::MIN, &[]);
    /// assert_eq!(empty, Err(DataPacketError::Empty));
    /// let long = DataPacket::new(U7::MIN, &[0; PACKET_MAX_BYTES + 1]);
    /// assert_eq!(long, Err(DataPacketError::TooLong));
    /// ```
    pub fn new(number: U7, data: &[u8]) -> Result<Self, DataPacketError> {
        if data.is_empty() {
            return Err(DataPacketError::Empty);
        }
        InlineList::from_slice(data)
            .map(|data| Self { number, data })
            .ok_or(DataPacketError::TooLong)
    }

    /// Returns the packet number.
    #[must_use]
    pub const fn number(&self) -> U7 {
        self.number
    }

    /// Returns the file bytes.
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
    /// `02`: a piece of the file.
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
