//! The Sample Dump Standard (M1 pp.35 to 39) and its extensions (M1 pp.37 and 38, CA-019):
//! Universal Non-Real Time System Exclusive sub-ID#1 `01` (Dump Header), `02` (Data Packet),
//! `03` (Dump Request), `05` (Sample Dump Extensions) and `7B` to `7F` (the handshaking
//! flags).
//!
//! [`read()`](fn@crate::read) turns each into
//! [`SampleDump`](crate::universal::NonRealTime::SampleDump) of a [`Message`], and
//! [`payload`](crate::Addressed::payload) writes the bytes back.
//!
//! # Data packets and their checksum
//!
//! A [`DataPacket`] is `F0 7E <device ID> 02 kk <120 bytes> ll F7`, 127 bytes in all
//! (M1 p.37). `ll` is the XOR of `7E <device ID> 02 kk <120 bytes>`: the reader checks it, and
//! a packet whose checksum does not hold is
//! [`Read::BadChecksum`](crate::universal::Read::BadChecksum), as a tuning dump is; the
//! writer computes it. The 120 data bytes are 30, 40 or 60 words, most significant byte first,
//! by the [`Format`] (M1 p.39): [`DataPacket::word`] reads one.
//!
//! # The handshake
//!
//! ACK, NAK, CANCEL, WAIT and EOF are [`Handshake`]s: `7E <device ID> <flag> pp`, the flag the
//! sub-ID#1 `7F`, `7E`, `7D`, `7C` and `7B` and `pp` the packet number (M1 p.36). EOF is also
//! used by File Dump (M1 p.36; see [`file_dump`](crate::file_dump)).
//!
//! # The loop point messages
//!
//! `05 01` and `05 02` (M1 p.38) define and request one loop of a sample, loop number `00 00`
//! being the sustain loop of the Dump Header and `7F 7F` all loops ([`LoopTarget`]). CA-019 adds
//! `05 03` and `05 04` (sample name), `05 05` (the extended dump header, 35-bit lengths and
//! a fixed-point sample rate) and `05 06` and `05 07` (the extended loop point messages).

mod read;
mod write;

use tutti_midi_derive::WireEnum;
use tutti_midi1::data_types::U28;
use tutti_midi1::{U7, U14, data_types::DataBytes};
use tutti_ump::reserved::MaybeReserved;
use tutti_units::Unit;

use crate::inline_list::InlineList;

pub(crate) use read::{parse, parse_extension};

/// The data bytes of a Data Packet: 120 (M1 p.37).
pub const PACKET_BYTES: usize = 120;

/// The most bytes of a sample name or its language tag: the length field is one data byte
/// (CA-019, "up to 127 characters").
pub const TEXT_BYTES: usize = 127;

/// The significant bits of a sample word, `8` to `28` (M1 p.37, "# of significant bits from
/// 8-28").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 8, max = 28))]
pub struct Format(u8);

impl Format {
    /// The data bytes of a word: two for 8 to 14 bits, three for 15 to 21 and four for 22 to 28
    /// (M1 p.39).
    #[must_use]
    pub const fn bytes_per_word(self) -> usize {
        match self.0 {
            ..=14 => 2,
            15..=21 => 3,
            _ => 4,
        }
    }

    /// The words of a packet: 60, 40 or 30 (M1 p.39).
    #[must_use]
    pub const fn words_per_packet(self) -> usize {
        PACKET_BYTES / self.bytes_per_word()
    }
}

/// A sample period in nanoseconds, 21 bits: `1 / sample rate` (M1 p.37, `ff ff ff`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 21))]
pub struct Period(u32);

/// A word number or a count of words, 21 bits: the length of a sample, a loop point
/// (M1 p.37, `gg gg gg`, `hh hh hh`, `ii ii ii`; p.38, `dd dd dd`, `ee ee ee`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 21))]
pub struct WordNumber(u32);

/// A word number or a count of words, 35 bits: up to 32 GB (CA-019, `hh hh hh hh hh`).
///
/// Specification: CA-019, section "EXTENDED DUMP HEADER (Sub Command 05)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a 35-bit word count", valid = |raw| raw <= 0x7_FFFF_FFFF))]
pub struct ExtendedWordNumber(u64);

/// The audio channels of an extended dump, `1` to `127` (CA-019: `ll = 0` "should be
/// considered an error condition").
///
/// Specification: CA-019, section "EXTENDED DUMP HEADER (Sub Command 05)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 1, max = 127))]
pub struct Channels(u8);

/// A loop number, `0` to `0x3FFE`: `00 00` is the sustain loop of the Dump Header (M1 p.38).
/// `7F 7F` is [`LoopTarget::All`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a loop number (0 to 0x3FFE)", valid = |raw| raw <= 0x3FFE))]
pub struct LoopNumber(u16);

/// The loop a loop message names: one, or every loop (`7F 7F`, M1 p.38: "delete all loops" in
/// a transmission, "request all loops" in a request).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoopTarget {
    /// One loop.
    Loop(LoopNumber),
    /// `7F 7F`: all loops.
    All,
}

/// The handshaking flag of a [`Handshake`]: the message's sub-ID#1 (M1 pp.36 and 44).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum HandshakeFlag {
    /// `7F`: the last data packet was received correctly; send the next.
    #[wire(0x7F)]
    Ack,
    /// `7E`: the last data packet was received incorrectly; resend it.
    #[wire(0x7E)]
    Nak,
    /// `7D`: abort the dump.
    #[wire(0x7D)]
    Cancel,
    /// `7C`: send no more packets until told to otherwise.
    #[wire(0x7C)]
    Wait,
    /// `7B`: end of file, the File Dump's flag; the packet number is ignored.
    #[wire(0x7B)]
    EndOfFile,
}

/// A generic handshaking message, `F0 7E <device ID> <flag> pp F7` (M1 p.36).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Handshake {
    /// ACK, NAK, CANCEL, WAIT or EOF.
    pub flag: HandshakeFlag,
    /// The packet being acknowledged, rejected or aborted on; ignored by EOF.
    pub packet: U7,
}

/// The loop type of the Dump Header and the loop point messages of M1 pp.37 and 38.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum LoopType {
    /// `00`: forward only.
    #[wire(0x00)]
    Forward,
    /// `01`: backward/forward.
    #[wire(0x01)]
    BackwardForward,
    /// `7F`: loop off.
    #[wire(0x7F)]
    Off,
}

/// The loop type of the extended messages (CA-019): playback direction, loop direction and
/// whether a release plays on after the loop.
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

/// The Dump Header (`01`, M1 p.37): `ss ss ee ff ff ff gg gg gg hh hh hh ii ii ii jj`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Header {
    /// The sample number (`ss ss`, LSB first).
    pub sample: U14,
    /// The significant bits of a word.
    pub format: Format,
    /// The sample period in nanoseconds.
    pub period: Period,
    /// The length in words.
    pub length: WordNumber,
    /// The word number of the sustain loop's start.
    pub loop_start: WordNumber,
    /// The word number of the sustain loop's end.
    pub loop_end: WordNumber,
    /// The loop type.
    pub loop_type: MaybeReserved<LoopType>,
}

/// A Data Packet (`02`, M1 p.37): the running packet count and 120 data bytes. The checksum
/// is the message's, not a field: the reader checks it and the writer computes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DataPacket {
    /// The running packet count, `0` to `127`, back to `0` after `7F`.
    pub number: U7,
    /// The 120 data bytes: words of the format, most significant byte first, the significant
    /// bits left-justified in the 7-bit bytes and the rest zero.
    pub data: [U7; PACKET_BYTES],
}

impl DataPacket {
    /// A packet of zero bytes.
    #[must_use]
    pub const fn new(number: U7) -> Self {
        Self {
            number,
            data: [U7::MIN; PACKET_BYTES],
        }
    }

    /// Word `index` of a packet of `format`, right-justified (M1 p.39: the word `FFF` of a
    /// 12-bit format is sent as `7F 7C`); `None` past the packet's words.
    #[must_use]
    pub fn word(&self, format: Format, index: usize) -> Option<U28> {
        let width = format.bytes_per_word();
        if index >= format.words_per_packet() {
            return None;
        }
        let septets = DataBytes::from_be_bytes(&self.data[index * width..][..width])?;
        U28::new(septets.to_word(format.get()))
    }

    /// Sets word `index` to `word`, left-justified in its bytes.
    ///
    /// # Errors
    ///
    /// [`WordError::PastPacket`] when `index` is not a word of the packet, and
    /// [`WordError::PastFormat`] when `word` has a bit above the format's.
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

/// Why a word cannot be set in a [`DataPacket`].
///
/// Specification: M1 p.39, "Data Packet" words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum WordError {
    /// The index is not a word of the packet: a packet of the format holds
    /// [`words_per_packet`](Format::words_per_packet) words.
    #[error("word {index} is past the words of the packet")]
    PastPacket {
        /// The index asked for.
        index: usize,
    },
    /// The word has a bit above the format's significant bits.
    #[error("{word:?} does not fit {format:?}")]
    PastFormat {
        /// The word.
        word: U28,
        /// The format whose bits it passes.
        format: Format,
    },
}

/// A loop point transmission (`05 01`, M1 p.38): defines the loop `target` of a sample.
/// With [`LoopTarget::All`] it deletes every loop, and the fields after it are carried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LoopPointTransmission {
    /// The sample number.
    pub sample: U14,
    /// The loop; `All` deletes all loops.
    pub target: LoopTarget,
    /// The loop type.
    pub loop_type: MaybeReserved<LoopType>,
    /// The loop start address, in samples.
    pub start: WordNumber,
    /// The loop end address, in samples.
    pub end: WordNumber,
}

/// A loop points request (`05 02`, M1 p.38) and an extended one (`05 07`, CA-019): the loop
/// `target` of a sample, or all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LoopPointsRequest {
    /// The sample number.
    pub sample: U14,
    /// The loop; `All` requests all loops.
    pub target: LoopTarget,
}

/// A fixed-point sample rate (CA-019): 28 bits of hertz and 28 bits of the fraction of a hertz,
/// as `ff ff ff ff` and `gg gg gg gg` (each LSB first).
///
/// Specification: CA-019, section "EXTENDED DUMP HEADER (Sub Command 05)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rate {
    /// The whole hertz.
    pub integer: U28,
    /// The fraction of a hertz, in units of 2^-28.
    pub fraction: U28,
}

/// The Extended Dump Header (`05 05`, CA-019).
///
/// Specification: CA-019, section "EXTENDED DUMP HEADER (Sub Command 05)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExtendedHeader {
    /// The sample number.
    pub sample: U14,
    /// The significant bits of a word.
    pub format: Format,
    /// The sample rate.
    pub rate: Rate,
    /// The length in words.
    pub length: ExtendedWordNumber,
    /// The word number of the sustain loop's start.
    pub loop_start: ExtendedWordNumber,
    /// The word number of the sustain loop's end: the last sample played.
    pub loop_end: ExtendedWordNumber,
    /// The loop type.
    pub loop_type: ExtendedLoopType,
    /// The audio channels, interleaved.
    pub channels: Channels,
}

/// The Extended Loop Point Transmission (`05 06`, CA-019): [`LoopPointTransmission`] with the
/// extended loop type and 35-bit addresses.
///
/// Specification: CA-019, section "EXTENDED LOOP POINT Transmission (Sub Command 06)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ExtendedLoopPointTransmission {
    /// The sample number.
    pub sample: U14,
    /// The loop; `All` deletes all loops.
    pub target: LoopTarget,
    /// The loop type.
    pub loop_type: ExtendedLoopType,
    /// The loop start address.
    pub start: ExtendedWordNumber,
    /// The loop end address.
    pub end: ExtendedWordNumber,
}

/// Up to [`TEXT_BYTES`] data bytes: a sample name or its language tag (CA-019).
///
/// Specification: CA-019, section "SAMPLE NAME TRANSMISSION (Sub Command 03)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Text(InlineList<U7, TEXT_BYTES>);

impl Text {
    /// No bytes.
    #[must_use]
    pub fn empty() -> Self {
        Self(InlineList::with_filler(U7::MIN))
    }

    /// The text of `bytes`, or `None` for more than [`TEXT_BYTES`] or a byte over 127.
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

/// The Sample Name Transmission (`05 03`, CA-019): `ss ss tt <TAG> nn <NAME>`. With the
/// default language tag, empty (`tt = 00`), the name is standard ASCII.
///
/// Specification: CA-019, section "SAMPLE NAME TRANSMISSION (Sub Command 03)".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Name {
    /// The sample number.
    pub sample: U14,
    /// The language tag, empty by default.
    pub language_tag: Text,
    /// The name.
    pub name: Text,
}

/// A Sample Dump Standard message or a Sample Dump Extension (Non-Real Time).
///
/// Specification: M1 section "SAMPLE DUMP STANDARD", pp.35 to 39, and CA-019 for the Sample Dump Extensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// Dump Header (`01`, M1 p.37).
    DumpHeader(Header),
    /// Data Packet (`02`, M1 p.37).
    DataPacket(DataPacket),
    /// Dump Request (`03`, M1 p.37): the sample number, LSB first.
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
