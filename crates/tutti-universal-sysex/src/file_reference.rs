//! File Reference (CA-018, section "File Reference Message") and its Bank Index Offset extension (CA-028, section "Extension Data"): Universal Non-Real Time
//! System Exclusive sub-ID#1 `0B`, which tells a computer-based device to load a sound file from
//! a URL and how to map its sounds into MIDI Program and Bank space, and to close it.
//!
//! `F0 7E <device ID> 0B <sub-ID#2> <ctx> <len> <data> F7`: sub-ID#2 `01` is Open File, `02`
//! Select Contents, `03` Open File and Select Contents and `04` Close File; `ctx` is two data
//! bytes telling concurrent file operations apart and `len` the byte count of `data`, both least
//! significant byte first. Both are [`U14`]s here, and `len` is computed on write and checked on
//! read: a message whose count is not the bytes before the end of exclusive is
//! [`Read::Malformed`](crate::universal::Read::Malformed).
//!
//! # Select data
//!
//! The format of Select Contents depends on the type given to Open File, which the message does
//! not repeat, so a read of `02` keeps the bytes as [`SelectData`], and
//! [`SelectData::selection`] reads them for the [`Format`] the Open File named. Open
//! File and Select Contents carries the type, and its [`Selection`] is typed. A DLS or SoundFont
//! selection is a list of [`InstrumentSelectMap`]s (at most [`MAX_INSTRUMENT_MAPS`], the maps a message can carry),
//! with the CA-028 extension [`BankOffset`] when the list is empty; a WAV selection is a
//! [`WavSelection`]. Extension data of another kind, which "shall be ignored", is skipped, so
//! it is not written back.
//!
//! [`read()`](fn@crate::read) turns a message into
//! [`FileReference`](crate::universal::NonRealTime::FileReference).

use crate::universal;
use bytemuck::cast_slice;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{U7, U14};

use crate::bits::{Bits, count_byte};
use crate::cursor::{Cursor, run};
use crate::grammar::{Parsed, family};
use crate::inline_list::InlineList;
use crate::read::ReadResult;
use crate::universal::write::{ADDRESS, MAX_PAYLOAD, items_fitting};
use winnow::Parser;

/// The longest URL, `260` characters: CA-018 allows `261` bytes with the NUL that ends it.
pub const MAX_URL_BYTES: usize = 260;

/// The bytes of a File Reference before its data: `0B <sub-ID#2> <ctx> <len>`.
const REFERENCE_HEADER: usize = 6;

/// The most instrument maps this crate holds in a DLS or SoundFont selection. The specification
/// sets no limit, so this is the number of maps (eight bytes each, after the count) that fit in
/// [`MAX_PAYLOAD`] in an Open File and Select Contents
/// message with a URL of [`MAX_URL_BYTES`].
pub const MAX_INSTRUMENT_MAPS: usize =
    (MAX_PAYLOAD - ADDRESS - REFERENCE_HEADER - 4 - MAX_URL_BYTES - 1 - 1) / 8;

/// The most bytes of select data a message keeps: what fits
/// [`MAX_PAYLOAD`] after the header of a Select
/// Contents message.
pub const MAX_SELECT_BYTES: usize = items_fitting(REFERENCE_HEADER, 1);

/// The kind of file a reference opens (CA-018, `<type>`).
///
/// Specification: CA-018, section "OPEN FILE", the `<type>` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// `"DLS "`: DLS format files, at least DLS Level 1.
    Dls,
    /// `"SF2 "`: SoundFont 2 files.
    Sf2,
    /// `"WAV "`: Microsoft Wave files with the `fmt ` and `data` chunks.
    Wav,
}

/// The four ASCII bytes of a file type: a [`Format`] in upper or lower case, which
/// the specification lists as the same type ("case insensitive").
///
/// Specification: CA-018, section "OPEN FILE", the `<type>` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileType {
    /// The file format.
    pub format: Format,
    /// Whether it is written in lower case (`"dls "`).
    pub lowercase: bool,
}

impl FileType {
    /// The type of the four bytes `bytes`; `None` for one the specification does not list.
    #[must_use]
    pub fn from_bytes(bytes: [u8; 4]) -> Option<Self> {
        let (format, lowercase) = match &bytes {
            b"DLS " => (Format::Dls, false),
            b"dls " => (Format::Dls, true),
            b"SF2 " => (Format::Sf2, false),
            b"sf2 " => (Format::Sf2, true),
            b"WAV " => (Format::Wav, false),
            b"wav " => (Format::Wav, true),
            _ => return None,
        };
        Some(Self { format, lowercase })
    }

    /// The four bytes.
    #[must_use]
    pub fn to_bytes(self) -> [u8; 4] {
        match (self.format, self.lowercase) {
            (Format::Dls, false) => *b"DLS ",
            (Format::Dls, true) => *b"dls ",
            (Format::Sf2, false) => *b"SF2 ",
            (Format::Sf2, true) => *b"sf2 ",
            (Format::Wav, false) => *b"WAV ",
            (Format::Wav, true) => *b"wav ",
        }
    }
}

/// Why a URL is refused.
///
/// Specification: CA-018, section "OPEN FILE", the `<url>` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum UrlError {
    /// A character outside 7-bit ASCII or the NUL that ends the URL.
    #[error("a URL holds 7-bit ASCII characters other than NUL")]
    NotAscii,
    /// More than [`MAX_URL_BYTES`] characters.
    #[error("a URL is at most {MAX_URL_BYTES} characters")]
    TooLong,
}

/// A URL-style file name: 7-bit ASCII, NUL terminated on the wire; the NUL is not part of it.
///
/// Specification: CA-018, section "OPEN FILE", the `<url>` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Url(InlineList<u8, MAX_URL_BYTES>);

impl Url {
    /// The URL `text`.
    ///
    /// # Errors
    ///
    /// [`UrlError`].
    pub fn new(text: &str) -> Result<Self, UrlError> {
        Self::from_bytes(text.as_bytes())
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self, UrlError> {
        if !bytes.iter().all(|byte| (0x01..=0x7F).contains(byte)) {
            return Err(UrlError::NotAscii);
        }
        InlineList::from_slice_with(0, bytes)
            .map(Self)
            .ok_or(UrlError::TooLong)
    }

    /// The characters.
    #[must_use]
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.0.as_slice()).unwrap_or_default()
    }
}

/// The file Open File names: its type and where it is.
///
/// Specification: CA-018, section "OPEN FILE".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OpenFile {
    /// `<type>`.
    pub file_type: FileType,
    /// `<url>`.
    pub url: Url,
}

/// The flags of an [`InstrumentSelectMap`].
///
/// Specification: CA-018, section "SELECT CONTENTS", the `<flags>` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct MapFlags {
    /// Bit 0: the instrument in the file is a drum instrument (the DLS `ulBank` bit 31).
    pub source_drum: bool,
    /// Bit 1: load it as a drum instrument.
    pub destination_drum: bool,
}

/// One instrument map of a DLS or SoundFont selection: where the instrument in the file is, and
/// the bank and program that select it.
///
/// Specification: CA-018, section "SELECT CONTENTS", "Each instrument select map contains".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InstrumentSelectMap {
    /// `<dst-bank>`: the Bank Select a MIDI Channel uses (`00 00` is the default).
    pub destination_bank: U14,
    /// `<dst-prog>`: the Program Change.
    pub destination_program: U7,
    /// `<src-bank>`: the bank stored in the file's instrument header.
    pub source_bank: U14,
    /// `<src-prog>`: the program stored in the file.
    pub source_program: U7,
    /// `<flags>`.
    pub flags: MapFlags,
    /// `<vol>`: the initial volume (`7F` is the default).
    pub volume: U7,
}

/// The CA-028 extension that maps a whole DLS file into MIDI space at an offset.
///
/// Specification: CA-028, section "EXTENSION DATA" (extension 00-01, the MIDI bank index offset).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BankOffset {
    /// `<dst-bank>`: the bank every bank index of the file is incremented by.
    pub bank: U14,
    /// Bit 0 of `<flags>`: the target bank is a drum bank.
    pub drum: bool,
}

/// A DLS or SoundFont selection: the maps, or the whole file at a bank offset.
///
/// Specification: CA-018, section "SELECT CONTENTS", select data for a DLS or SoundFont file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InstrumentSelection {
    maps: InlineList<InstrumentSelectMap, MAX_INSTRUMENT_MAPS>,
    offset: Option<BankOffset>,
}

impl InstrumentSelection {
    /// The selection of no map, which uses the mapping the file itself gives.
    #[must_use]
    pub fn using_file_mapping() -> Self {
        Self {
            maps: InlineList::with_filler(InstrumentSelectMap {
                destination_bank: U14::MIN,
                destination_program: U7::MIN,
                source_bank: U14::MIN,
                source_program: U7::MIN,
                flags: MapFlags::default(),
                volume: U7::MAX,
            }),
            offset: None,
        }
    }

    /// The selection of the whole file mapped at `offset` (CA-028).
    #[must_use]
    pub fn from_bank_offset(offset: BankOffset) -> Self {
        Self {
            offset: Some(offset),
            ..Self::using_file_mapping()
        }
    }

    /// This selection with `map` added; `None` past [`MAX_INSTRUMENT_MAPS`] or when it has a
    /// bank offset, which is for a selection of no map.
    #[must_use]
    pub fn with_map(mut self, map: InstrumentSelectMap) -> Option<Self> {
        if self.offset.is_some() {
            return None;
        }
        self.maps.push_within_capacity(map).ok().map(|()| self)
    }

    /// The maps, in order.
    #[must_use]
    pub fn maps(&self) -> &[InstrumentSelectMap] {
        self.maps.as_slice()
    }

    /// The bank offset of a selection of no map.
    #[must_use]
    pub fn bank_offset(&self) -> Option<BankOffset> {
        self.offset
    }
}

/// A WAV selection: the sound of a Wave file as one instrument.
///
/// Specification: CA-018, section "SELECT CONTENTS", select data for a WAV file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WavSelection {
    /// `<dst-bank>`.
    pub destination_bank: U14,
    /// `<dst-prog>`.
    pub destination_program: U7,
    /// `<base>`: the note that plays the sound at its original pitch.
    pub base_note: NoteNumber,
    /// `<lokey>`: the lowest note that plays it (`00` is the default).
    pub low_key: NoteNumber,
    /// `<hikey>`: the highest note that plays it (`7F` is the default).
    pub high_key: NoteNumber,
    /// `<fine>`: the fine tuning, sent least significant byte first: `00 00` is -100 cents,
    /// `00 40` zero and `7F 7F` +100 cents.
    pub fine_tuning: U14,
    /// `<vol>`: the initial volume (`7F` is the default).
    pub volume: U7,
}

/// The select data of a file, typed by its format.
///
/// Specification: CA-018, section "SELECT CONTENTS".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(clippy::large_enum_variant)] // Kept inline so a read allocates nothing, like `Universal`.
pub enum Selection {
    /// A DLS or SoundFont file's.
    Instruments(InstrumentSelection),
    /// A WAV file's.
    Wav(WavSelection),
}

/// The select data of a Select Contents message, as sent: typed once the file's format is known
/// ([`selection`](Self::selection)).
///
/// Specification: CA-018, section "SELECT CONTENTS", `<select data>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SelectData(InlineList<U7, MAX_SELECT_BYTES>);

impl From<&Selection> for SelectData {
    /// The bytes of `selection`.
    fn from(selection: &Selection) -> Self {
        let mut payload = universal::Payload::new();
        payload.put_selection(selection);
        Self(
            InlineList::from_slice_with(U7::MIN, payload.as_slice())
                .unwrap_or_else(|| InlineList::with_filler(U7::MIN)),
        )
    }
}

impl SelectData {
    /// The bytes sent.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        self.0.as_slice()
    }

    /// The selection of a file of `format`; `None` when the bytes are not one.
    #[must_use]
    pub fn selection(&self, format: Format) -> Option<Selection> {
        let bytes: &[u8] = cast_slice(self.0.as_slice());
        let mut cursor = Cursor::new(bytes);
        selection(&mut cursor, format)
    }
}

/// A File Reference message (CA-018).
///
/// Specification: CA-018, section "File Reference Message" (CA-018 sub-ID#2 `01` to `04`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// `01`: Open File: names a file so it can be loaded; it does not make it play.
    Open {
        /// `<ctx>`: opening again with a context in use closes the file that has it.
        context: U14,
        /// The file.
        file: OpenFile,
    },
    /// `02`: Select (or reselect) Contents of the file opened under `context`.
    Select {
        /// `<ctx>`.
        context: U14,
        /// The select data, typed once the file's format is known.
        data: SelectData,
    },
    /// `03`: Open File and Select Contents.
    OpenAndSelect {
        /// `<ctx>`.
        context: U14,
        /// The file.
        file: OpenFile,
        /// What to select, of the format the file has.
        selection: Selection,
    },
    /// `04`: Close File, freeing what it loaded.
    Close {
        /// `<ctx>`.
        context: U14,
    },
}

fn bank(c: &mut Cursor<'_>) -> Option<U14> {
    c.u14_be()
}

fn instruments(c: &mut Cursor<'_>) -> Option<InstrumentSelection> {
    let count = c.u7()?.get();
    let mut selection = InstrumentSelection::using_file_mapping();
    for _ in 0..count {
        let destination_bank = bank(c)?;
        let destination_program = c.u7()?;
        let source_bank = bank(c)?;
        let source_program = c.u7()?;
        let flags = c.u7()?;
        let volume = c.u7()?;
        let bits = Bits::new(flags);
        if bits.any(2, 5) {
            return None;
        }
        selection = selection.with_map(InstrumentSelectMap {
            destination_bank,
            destination_program,
            source_bank,
            source_program,
            flags: MapFlags {
                source_drum: bits.is_set(0),
                destination_drum: bits.is_set(1),
            },
            volume,
        })?;
    }
    // Extension data: `ext-ID#1 ext-ID#2 <len> data`, each skipped unless it is CA-028's `00 01`.
    while !c.is_empty() {
        let (id1, id2) = (c.u7()?, c.u7()?);
        let len = usize::from(c.u14_le()?.get());
        let data = c.take(len)?;
        if count == 0 && (id1.get(), id2.get()) == (0, 1) {
            let mut data = Cursor::new(data);
            let bank = bank(&mut data)?;
            let flags = data.u7()?;
            selection = InstrumentSelection::from_bank_offset(BankOffset {
                bank,
                drum: Bits::new(flags).is_set(0),
            });
        }
    }
    Some(selection)
}

fn wav(c: &mut Cursor<'_>) -> Option<WavSelection> {
    let selection = WavSelection {
        destination_bank: bank(c)?,
        destination_program: c.u7()?,
        base_note: NoteNumber::from(c.u7()?),
        low_key: NoteNumber::from(c.u7()?),
        high_key: NoteNumber::from(c.u7()?),
        fine_tuning: c.u14_le()?,
        volume: c.u7()?,
    };
    // Extension data after the selection "shall be ignored".
    c.rest();
    Some(selection)
}

fn selection(c: &mut Cursor<'_>, format: Format) -> Option<Selection> {
    match format {
        Format::Dls | Format::Sf2 => instruments(c).map(Selection::Instruments),
        Format::Wav => wav(c).map(Selection::Wav),
    }
}

fn open_file(c: &mut Cursor<'_>) -> Option<OpenFile> {
    let tag = c.take(4)?;
    let file_type = FileType::from_bytes([tag[0], tag[1], tag[2], tag[3]])?;
    let mut url = InlineList::with_filler(0u8);
    loop {
        match c.u7()?.get() {
            0 => break,
            byte => url.push_within_capacity(byte).ok()?,
        }
    }
    Some(OpenFile {
        file_type,
        url: Url(url),
    })
}

/// `0B <sub-ID#2> <ctx> <len> <data>`.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Parsed<Message>> {
    family(0x0B, |input, sub| {
        if !matches!(sub, 0x01..=0x04) {
            return Ok(None);
        }
        let message = run(input, |c| {
            let context = c.u14_le()?;
            let len = usize::from(c.u14_le()?.get());
            if c.remaining().len() != len {
                return None;
            }
            Some(match sub {
                0x01 => {
                    let file = open_file(c)?;
                    Message::Open { context, file }
                }
                0x02 => {
                    let bytes = c.rest();
                    let mut data = InlineList::with_filler(U7::MIN);
                    for &byte in bytes {
                        data.push_within_capacity(U7::new(byte)?).ok()?;
                    }
                    Message::Select {
                        context,
                        data: SelectData(data),
                    }
                }
                0x03 => {
                    let file = open_file(c)?;
                    let selection = selection(c, file.file_type.format)?;
                    Message::OpenAndSelect {
                        context,
                        file,
                        selection,
                    }
                }
                _ => {
                    if len != 0 {
                        return None;
                    }
                    Message::Close { context }
                }
            })
        })?;
        Ok(Some(Parsed::unchecked(message)))
    })
    .parse_next(input)
}

impl universal::Payload {
    fn put_open_file(&mut self, file: &OpenFile) {
        self.put_u7s(file.file_type.to_bytes().map(U7::masked));
        self.put_u7s(file.url.0.as_slice().iter().copied().map(U7::masked));
        self.put_all([0]);
    }

    fn put_selection(&mut self, selection: &Selection) {
        match selection {
            Selection::Instruments(instruments) => {
                self.put_u7(count_byte(instruments.maps().len()));
                for map in instruments.maps() {
                    self.put_u7s([map.destination_bank.msb(), map.destination_bank.lsb()]);
                    self.put_u7(map.destination_program);
                    self.put_u7s([map.source_bank.msb(), map.source_bank.lsb()]);
                    self.put_u7(map.source_program);
                    self.put_u7(
                        Bits::zero()
                            .with_flag(0, map.flags.source_drum)
                            .with_flag(1, map.flags.destination_drum)
                            .byte(),
                    );
                    self.put_u7(map.volume);
                }
                if let Some(offset) = instruments.bank_offset() {
                    self.put_all([0x00, 0x01, 0x03, 0x00]);
                    self.put_u7s([offset.bank.msb(), offset.bank.lsb()]);
                    self.put_u7(Bits::zero().with_flag(0, offset.drum).byte());
                }
            }
            Selection::Wav(wav) => {
                self.put_u7s([wav.destination_bank.msb(), wav.destination_bank.lsb()]);
                self.put_u7(wav.destination_program);
                self.put_u7s([
                    U7::from(wav.base_note),
                    U7::from(wav.low_key),
                    U7::from(wav.high_key),
                ]);
                self.put_u7s([wav.fine_tuning.lsb(), wav.fine_tuning.msb()]);
                self.put_u7(wav.volume);
            }
        }
    }

    /// `0B <sub-ID#2> <ctx> <len> <data>`; `len` is the bytes written after it.
    pub(crate) fn put_file_reference(&mut self, message: &Message) {
        self.put_all([0x0B]);
        let (sub, context) = match message {
            Message::Open { context, .. } => (0x01, context),
            Message::Select { context, .. } => (0x02, context),
            Message::OpenAndSelect { context, .. } => (0x03, context),
            Message::Close { context } => (0x04, context),
        };
        self.put_all([sub]);
        self.put_u14_lsb_first(*context);
        let at = self.len();
        self.put_all([0, 0]);
        match message {
            Message::Open { file, .. } => self.put_open_file(file),
            Message::Select { data, .. } => self.put_u7s(data.as_slice().iter().copied()),
            Message::OpenAndSelect {
                file, selection, ..
            } => {
                self.put_open_file(file);
                self.put_selection(selection);
            }
            Message::Close { .. } => {}
        }
        let len = self.len() - at - 2;
        let len = U14::new(u16::try_from(len).unwrap_or(0)).unwrap_or(U14::MIN);
        self.overwrite(at, &[len.lsb(), len.msb()]);
    }
}

impl AsRef<str> for Url {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl core::fmt::Display for Url {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl core::str::FromStr for Url {
    type Err = UrlError;

    /// As [`new`](Url::new).
    fn from_str(text: &str) -> Result<Self, UrlError> {
        Self::new(text)
    }
}
