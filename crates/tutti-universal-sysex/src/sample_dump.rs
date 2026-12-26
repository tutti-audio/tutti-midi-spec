//! Sending a sampler's recorded sound over MIDI: the Sample Dump Standard (M1 pp.35 to 39) and its
//! extensions (M1 pp.37 and 38, CA-019).
//!
//! A *sample* is a recorded sound that an instrument plays back. To copy one from a device, you send
//! a [dump header](Header) that says how long and how precise it is, then the sound in
//! [data packets](DataPacket). The receiver answers each packet with a [handshake](Handshake), such
//! as "got it" or "send it again". Loop points and names have their own messages.
//!
//! These are Universal Non-Real Time messages with sub-ID#1 `01` (Dump Header), `02` (Data Packet),
//! `03` (Dump Request), `05` (extensions) and `7B` to `7F` (the handshake).
//! [`read()`](fn@crate::read) returns them as [`Message`] inside
//! [`SampleDump`](crate::universal::NonRealTime::SampleDump), and
//! [`payload`](crate::Addressed::payload) writes them.
//!
//! # Data packets and their checksum
//!
//! A packet is `F0 7E <device ID> 02 kk <120 bytes> ll F7`, 127 bytes in all (M1 p.37). `ll` is a
//! *checksum*, the XOR of `7E <device ID> 02 kk <120 bytes>`. The reader checks it and the writer
//! computes it. A packet whose checksum is wrong is
//! [`Read::BadChecksum`](crate::universal::Read::BadChecksum).
//!
//! The 120 bytes are 30, 40 or 60 *words* (one value of the sound each), most significant byte
//! first, by the [`Format`] (M1 p.39).
//!
//! # The handshake
//!
//! ACK, NAK, CANCEL, WAIT and EOF are [`Handshake`]s: `7E <device ID> <flag> pp`, the flag being
//! the sub-ID#1 `7F`, `7E`, `7D`, `7C` and `7B`, and `pp` the packet number (M1 p.36). File Dump
//! uses them too ([`file_dump`](crate::file_dump)).
//!
//! # Loop points
//!
//! A *loop* is the part of a sample that repeats while a note lasts. `05 01` and `05 02` (M1 p.38)
//! define and request one, loop number `00 00` being the sustain loop of the Dump Header and `7F 7F`
//! all loops ([`LoopTarget`]). CA-019 adds `05 03` and `05 04` (sample name), `05 05` (an extended
//! header, with 35-bit lengths and a fixed-point sample rate) and `05 06` and `05 07` (extended loop
//! points).

mod read;
mod write;

use tutti_midi_derive::WireEnum;
use tutti_midi1::data_types::U28;
use tutti_midi1::{U7, U14, data_types::DataBytes};
use tutti_ump::reserved::MaybeReserved;
use tutti_units::Unit;

use crate::inline_list::InlineList;

pub(crate) use read::{parse, parse_extension};

/// The number of data bytes in a Data Packet: 120 (M1 p.37).
pub const PACKET_BYTES: usize = 120;

/// The longest sample name or language tag, in bytes (CA-019, "up to 127 characters").
pub const TEXT_BYTES: usize = 127;

/// How many bits each value of the sound has, 8 to 28 (M1 p.37, "# of significant bits from
/// 8-28").
///
/// More bits mean a finer sound and more bytes to send.
///
/// # Examples
///
/// A 16-bit sample, as on a CD, takes three 7-bit bytes a word, so a packet carries 40:
///
/// ```
/// use tutti_universal_sysex::sample_dump::Format;
///
/// let cd = Format::new(16).unwrap();
/// assert_eq!(cd.bytes_per_word(), 3);
/// assert_eq!(cd.words_per_packet(), 40);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 8, max = 28))]
pub struct Format(u8);

impl Format {
    /// Returns the bytes a word takes: two for 8 to 14 bits, three for 15 to 21, four for 22 to 28
    /// (M1 p.39).
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn bytes_per_word(self) -> usize {
        match self.0 {
            ..=14 => 2,
            15..=21 => 3,
            _ => 4,
        }
    }

    /// Returns the words a packet carries: 60, 40 or 30 (M1 p.39).
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn words_per_packet(self) -> usize {
        PACKET_BYTES / self.bytes_per_word()
    }
}

/// The time between two values of the sound, in nanoseconds: one over the sample rate (21 bits,
/// M1 p.37, `ff ff ff`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 21))]
pub struct Period(u32);

/// A position or a length in words (21 bits), such as the sample's length or a loop point
/// (M1 p.37, `gg gg gg`, `hh hh hh`, `ii ii ii`; p.38, `dd dd dd`, `ee ee ee`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 21))]
pub struct WordNumber(u32);

/// A position or a length in words, in 35 bits, for samples up to 32 GB (CA-019,
/// `hh hh hh hh hh`).
///
/// Specification: CA-019, section "EXTENDED DUMP HEADER (Sub Command 05)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a 35-bit word count", valid = |raw| raw <= 0x7_FFFF_FFFF))]
pub struct ExtendedWordNumber(u64);

/// The number of audio channels of an extended dump, 1 to 127 (CA-019: `ll = 0` "should be
/// considered an error condition").
///
/// Specification: CA-019, section "EXTENDED DUMP HEADER (Sub Command 05)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 1, max = 127))]
pub struct Channels(u8);

/// Which loop of a sample, `0` to `0x3FFE`. `00 00` is the sustain loop of the Dump Header
/// (M1 p.38); `7F 7F` is [`LoopTarget::All`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a loop number (0 to 0x3FFE)", valid = |raw| raw <= 0x3FFE))]
pub struct LoopNumber(u16);

/// The loop a message is about: one, or all of them (`7F 7F`, M1 p.38: "delete all loops" when
/// sending, "request all loops" when asking).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoopTarget {
    /// One loop.
    Loop(LoopNumber),
    /// All loops (`7F 7F`).
    All,
}

/// What a [`Handshake`] says (its sub-ID#1, M1 pp.36 and 44).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum HandshakeFlag {
    /// `7F`, ACK: the last packet arrived correctly; send the next.
    #[wire(0x7F)]
    Ack,
    /// `7E`, NAK: the last packet arrived damaged; send it again.
    #[wire(0x7E)]
    Nak,
    /// `7D`: cancel the transfer.
    #[wire(0x7D)]
    Cancel,
    /// `7C`: wait, send no more until told.
    #[wire(0x7C)]
    Wait,
    /// `7B`: end of file, used by File Dump; the packet number is ignored.
    #[wire(0x7B)]
    EndOfFile,
}

/// A receiver's reply during a transfer: `F0 7E <device ID> <flag> pp F7` (M1 p.36).
///
/// # Examples
///
/// "Packet 3 arrived damaged, send it again":
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_universal_sysex::sample_dump::{Handshake, HandshakeFlag, Message};
/// use tutti_universal_sysex::universal::NonRealTime;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let nak = Handshake { flag: HandshakeFlag::Nak, packet: U7::new(3).unwrap() };
/// let message = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::NonRealTime(NonRealTime::SampleDump(Message::Handshake(nak))),
/// };
/// let bytes: Vec<u8> = message.payload().as_slice().iter().map(|byte| byte.get()).collect();
/// assert_eq!(bytes, [0x7E, 0x7F, 0x7E, 0x03]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Handshake {
    /// ACK, NAK, CANCEL, WAIT or EOF.
    pub flag: HandshakeFlag,
    /// The packet being answered; ignored for end of file.
    pub packet: U7,
}

/// Which way a loop plays, in the Dump Header and the loop messages of M1 pp.37 and 38.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum LoopType {
    /// `00`: forward only.
    #[wire(0x00)]
    Forward,
    /// `01`: backward and forward in turn.
    #[wire(0x01)]
    BackwardForward,
    /// `7F`: no loop.
    #[wire(0x7F)]
    Off,
}

/// How an extended message (CA-019) plays a sample: which way, how it loops, and whether the
/// part after the loop plays on release.
///
/// Specification: CA-019, section "EXTENDED LOOP POINT Transmission (Sub Command 06)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ExtendedLoopType {
    /// `00`: forward playback with a unidirectional loop.
    #[wire(0x00)]
    Forward,
    /// `01`: forward playback with a bi-directional loop.
    #[wire(0x01)]
    ForwardBidirectional,
    /// `02`: forward playback with a unidirectional loop and release.
    #[wire(0x02)]
    ForwardWithRelease,
    /// `03`: forward playback with a bi-directional loop and release.
    #[wire(0x03)]
    ForwardBidirectionalWithRelease,
    /// `40`: backward playback with a unidirectional loop.
    #[wire(0x40)]
    Backward,
    /// `41`: backward playback with a bi-directional loop.
    #[wire(0x41)]
    BackwardBidirectional,
    /// `42`: backward playback with a unidirectional loop and release.
    #[wire(0x42)]
    BackwardWithRelease,
    /// `43`: backward playback with a bi-directional loop and release.
    #[wire(0x43)]
    BackwardBidirectionalWithRelease,
    /// `7E`: backward one-shot playback, no looping.
    #[wire(0x7E)]
    BackwardOneShot,
    /// `7F`: forward one-shot playback, no looping.
    #[wire(0x7F)]
    ForwardOneShot,
}

impl From<LoopType> for ExtendedLoopType {
    /// The extended type of the same code: `7F`, loop off, is forward one-shot playback.
    fn from(kind: LoopType) -> Self {
        match kind {
            LoopType::Forward => Self::Forward,
            LoopType::BackwardForward => Self::ForwardBidirectional,
            LoopType::Off => Self::ForwardOneShot,
        }
    }
}

/// The Dump Header (`01`, M1 p.37): what is about to be sent.
///
/// The bytes are `ss ss ee ff ff ff gg gg gg hh hh hh ii ii ii jj`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Header {
    /// Which sample (`ss ss`, low byte first).
    pub sample: U14,
    /// Bits per word.
    pub format: Format,
    /// The sample period in nanoseconds.
    pub period: Period,
    /// The length of the sound in words.
    pub length: WordNumber,
    /// Where the sustain loop starts.
    pub loop_start: WordNumber,
    /// Where the sustain loop ends.
    pub loop_end: WordNumber,
    /// Which way the loop plays.
    pub loop_type: MaybeReserved<LoopType>,
}

/// One Data Packet of a transfer (`02`, M1 p.37): its number and 120 bytes of sound.
///
/// The checksum is not a field: the reader checks it and the writer computes it.
///
/// # Examples
///
/// Put a 12-bit value into a packet and read it back:
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_midi1::data_types::U28;
/// use tutti_universal_sysex::sample_dump::{DataPacket, Format, WordError};
///
/// let bits12 = Format::new(12).unwrap();
/// let mut packet = DataPacket::new(U7::MIN);
/// let top = U28::new(0xFFF).unwrap();
/// packet.set_word(bits12, 0, top).unwrap();
/// assert_eq!(packet.word(bits12, 0), Some(top));
/// assert_eq!([packet.data[0].get(), packet.data[1].get()], [0x7F, 0x7C]); // as M1 p.39
///
/// // A packet of 12-bit words holds 60.
/// assert_eq!(packet.word(bits12, 60), None);
/// assert_eq!(packet.set_word(bits12, 60, top), Err(WordError::PastPacket { index: 60 }));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DataPacket {
    /// The packet count, 0 to 127, going back to 0 after 127.
    pub number: U7,
    /// The sound: words of the format, most significant byte first. Each word's bits fill its
    /// bytes from the top, and the rest are zero.
    pub data: [U7; PACKET_BYTES],
}

impl DataPacket {
    /// Creates packet `number` with all its bytes zero.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn new(number: U7) -> Self {
        Self {
            number,
            data: [U7::MIN; PACKET_BYTES],
        }
    }

    /// Returns word `index` of a packet of `format`, or `None` past the packet's words.
    ///
    /// The value is moved down to the low bits (M1 p.39: the word `FFF` of a 12-bit format is sent as
    /// `7F 7C`). See [the type's example](Self#examples).
    #[must_use]
    pub fn word(&self, format: Format, index: usize) -> Option<U28> {
        let width = format.bytes_per_word();
        if index >= format.words_per_packet() {
            return None;
        }
        let septets = DataBytes::from_be_bytes(&self.data[index * width..][..width])?;
        U28::new(septets.to_word(format.get()))
    }

    /// Sets word `index` to `word`.
    ///
    /// See [the type's example](Self#examples).
    ///
    /// # Errors
    ///
    /// - [`WordError::PastPacket`] if the packet has no word `index`.
    /// - [`WordError::PastFormat`] if `word` has more bits than `format`.
    pub fn set_word(&mut self, format: Format, index: usize, word: U28) -> Result<(), WordError> {
        let width = format.bytes_per_word();
        if index >= format.words_per_packet() {
            return Err(WordError::PastPacket { index });
        }
        let septets = u8::try_from(width)
            .ok()
            .and_then(|width| DataBytes::from_word(word.get(), format.get(), width))
            .ok_or(WordError::PastFormat { word, format })?;
        for (slot, byte) in self.data[index * width..][..width]
            .iter_mut()
            .zip(septets.to_le_bytes().rev())
        {
            *slot = byte;
        }
        Ok(())
    }
}

/// Why a word cannot be put in a [`DataPacket`].
///
/// Specification: M1 p.39, "Data Packet" words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum WordError {
    /// The packet has no such word; see
    /// [`words_per_packet`](Format::words_per_packet).
    #[error("word {index} is past the words of the packet")]
    PastPacket {
        /// The index asked for.
        index: usize,
    },
    /// The value needs more bits than the format has.
    #[error("{word:?} does not fit {format:?}")]
    PastFormat {
        /// The word.
        word: U28,
        /// The format whose bits it passes.
        format: Format,
    },
}

/// A loop definition (`05 01`, M1 p.38): sets the loop `target` of a sample.
///
/// With [`LoopTarget::All`] it deletes every loop, and the other fields are carried anyway.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LoopPointTransmission {
    /// The sample number.
    pub sample: U14,
    /// Which loop; `All` deletes all loops.
    pub target: LoopTarget,
    /// The loop type.
    pub loop_type: MaybeReserved<LoopType>,
    /// Where the loop starts, in samples.
    pub start: WordNumber,
    /// Where the loop ends, in samples.
    pub end: WordNumber,
}

/// A request for a sample's loop points (`05 02`, M1 p.38, and the extended `05 07`, CA-019).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LoopPointsRequest {
    /// The sample number.
    pub sample: U14,
    /// Which loop; `All` asks for all.
    pub target: LoopTarget,
}

/// A sample rate in hertz, with a fraction (CA-019).
///
/// It is sent as `ff ff ff ff` (whole hertz) and `gg gg gg gg` (the fraction), each low byte first.
///
/// Specification: CA-019, section "EXTENDED DUMP HEADER (Sub Command 05)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rate {
    /// Whole hertz.
    pub integer: U28,
    /// The rest, in units of 2^-28 hertz.
    pub fraction: U28,
}

/// The Extended Dump Header (`05 05`, CA-019): like [`Header`], for long and multi-channel samples.
///
/// Specification: CA-019, section "EXTENDED DUMP HEADER (Sub Command 05)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExtendedHeader {
    /// The sample number.
    pub sample: U14,
    /// The significant bits of a word.
    pub format: Format,
    /// Values per second.
    pub rate: Rate,
    /// The length in words.
    pub length: ExtendedWordNumber,
    /// The word number of the sustain loop's start.
    pub loop_start: ExtendedWordNumber,
    /// Where the sustain loop ends: the last value played.
    pub loop_end: ExtendedWordNumber,
    /// The loop type.
    pub loop_type: ExtendedLoopType,
    /// The channels, one value each in turn.
    pub channels: Channels,
}

/// A loop definition with longer addresses (`05 06`, CA-019): [`LoopPointTransmission`] with the
/// extended loop type and 35-bit positions.
///
/// Specification: CA-019, section "EXTENDED LOOP POINT Transmission (Sub Command 06)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExtendedLoopPointTransmission {
    /// The sample number.
    pub sample: U14,
    /// Which loop; `All` deletes all loops.
    pub target: LoopTarget,
    /// The loop type.
    pub loop_type: ExtendedLoopType,
    /// Where the loop starts.
    pub start: ExtendedWordNumber,
    /// Where the loop ends.
    pub end: ExtendedWordNumber,
}

/// A sample name or its language tag: up to [`TEXT_BYTES`] bytes (CA-019).
///
/// Specification: CA-019, section "SAMPLE NAME TRANSMISSION (Sub Command 03)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Text(InlineList<U7, TEXT_BYTES>);

impl Text {
    /// Returns an empty text.
    #[must_use]
    pub fn empty() -> Self {
        Self(InlineList::with_filler(U7::MIN))
    }

    /// Creates a text, or returns `None` for more than [`TEXT_BYTES`] bytes or a byte over 127.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::sample_dump::Text;
    ///
    /// assert_eq!(Text::new(b"snare").unwrap().as_slice().len(), 5);
    /// assert!(Text::new(&[0x80]).is_none()); // MIDI data bytes are 7 bits
    /// assert!(Text::new(&[b'a'; 128]).is_none());
    /// ```
    #[must_use]
    pub fn new(bytes: &[u8]) -> Option<Self> {
        let mut list = InlineList::with_filler(U7::MIN);
        for byte in bytes {
            list.push_within_capacity(U7::new(*byte)?).ok()?;
        }
        Some(Self(list))
    }

    /// The bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        self.0.as_slice()
    }
}

/// A sample's name (`05 03`, CA-019): `ss ss tt <TAG> nn <NAME>`. With the default language
/// tag, empty (`tt = 00`), the name is plain ASCII.
///
/// Specification: CA-019, section "SAMPLE NAME TRANSMISSION (Sub Command 03)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Name {
    /// The sample number.
    pub sample: U14,
    /// Which language the name is in; empty by default.
    pub language_tag: Text,
    /// The name.
    pub name: Text,
}

/// Any message of a sample transfer.
///
/// Specification: M1 section "SAMPLE DUMP STANDARD", pp.35 to 39, and CA-019 for the extensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// Dump Header (`01`, M1 p.37).
    DumpHeader(Header),
    /// Data Packet (`02`, M1 p.37).
    DataPacket(DataPacket),
    /// Asking for a sample by number (`03`, M1 p.37).
    DumpRequest(U14),
    /// ACK, NAK, CANCEL, WAIT or EOF (`7F`, `7E`, `7D`, `7C`, `7B`, M1 p.36).
    Handshake(Handshake),
    /// Loop Point Transmission (`05 01`, M1 p.38).
    LoopPointTransmission(LoopPointTransmission),
    /// Loop Points Request (`05 02`, M1 p.38).
    LoopPointsRequest(LoopPointsRequest),
    /// Sample Name Transmission (`05 03`, CA-019).
    Name(Name),
    /// Sample Name Request (`05 04`, CA-019): the sample number.
    NameRequest(U14),
    /// Extended Dump Header (`05 05`, CA-019).
    ExtendedHeader(ExtendedHeader),
    /// Extended Loop Point Transmission (`05 06`, CA-019).
    ExtendedLoopPoint(ExtendedLoopPointTransmission),
    /// Extended Loop Point Request (`05 07`, CA-019).
    ExtendedLoopRequest(LoopPointsRequest),
}

impl Default for Text {
    fn default() -> Self {
        Self::empty()
    }
}
