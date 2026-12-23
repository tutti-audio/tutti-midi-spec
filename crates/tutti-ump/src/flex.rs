//! Flex Data messages (M2-104 section 7.5): song information such as tempo, time
//! signature, key signature, chord names, lyrics and titles.
//!
//! [`Data`] is one setup message ([`SetTimeSignature`], [`SetMetronome`], [`SetKeySignature`],
//! [`SetTempo`] or a chord). Text messages span several packets: write one with
//! [`MetadataText::packets`] or [`PerformanceText::packets`], and read
//! them back with [`TextAssembler`], which joins the packets of a text message.

use core::iter::FusedIterator;

mod bar_accents;
mod flex_tempo;
mod iso8601;
mod reader;
mod types;

#[cfg(feature = "serde")]
pub use bar_accents::DefinedAccentsError;
pub use bar_accents::{BarAccents, ReservedAccents};
pub use flex_tempo::SetTempo;
pub use reader::{Text, TextAssembler, find_text_interruption};
pub use types::{
    Address, Alteration, AlterationType, ChordBass, ChordPitch, ChordType, Data, KeySharpsFlats,
    MetadataStatus, NoMeterError, NoWholeClocksError, Note, Packet, PerformanceStatus,
    SetChordName, SetKeySignature, SetMetronome, SetTimeSignature, Setup, SharpsFlats, Status,
    WholeNoteDenominatorError,
};

use crate::unicode::BoundedText;
use crate::unicode::BoundedTextError;
use crate::{Group, Message, Ump};
use thiserror::Error;

use crate::stream;
use iso8601::is_date_with_optional_time;

/// The bytes one Flex text packet carries.
pub(crate) const BYTES_PER_PACKET: usize = 12;

/// The most packets one Flex Data message has (M2-104 section 7.5.1).
const MAX_PACKETS: usize = 32;

/// The longest text one Flex Data message carries: a `Start`, 30 `Continue`
/// and an `End` of 12 bytes each.
pub const TEXT_MAX_LEN: usize = MAX_PACKETS * BYTES_PER_PACKET;

/// Why an [`ListEntry`] cannot be made.
///
/// M2-104 section 7.5.9.1 (Multiple Entities/Names).
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum EntryError {
    /// The entry holds a comma, which separates the entries of a list.
    #[error("an entry of a list holds no comma")]
    Comma,
    /// The entry is empty: in a list it would leave two separators in a row.
    #[error("an entry of a list is not empty")]
    Empty,
    /// The entry is not a Flex text: a NUL, a leading byte order mark or more than
    /// [`TEXT_MAX_LEN`] bytes.
    #[error(transparent)]
    Text(#[from] BoundedTextError),
}

/// One entity of a list in a text, such as one composer of a Composer Name
/// message: a Flex text with no comma, as the comma separates the entities
/// (M2-104 section 7.5.9.1). A list is [`ListEntry::join`].
///
/// A Flex text is a `BoundedText<0, TEXT_MAX_LEN>`: UTF-8 with no NUL, no
/// leading byte order mark and at most [`TEXT_MAX_LEN`] bytes (M2-104
/// sections 7.5.1 and 7.5.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ListEntry(BoundedText<0, TEXT_MAX_LEN>);

impl core::str::FromStr for ListEntry {
    type Err = EntryError;

    fn from_str(entry: &str) -> Result<Self, EntryError> {
        Self::new(entry)
    }
}

impl ListEntry {
    /// The entry `entry`.
    ///
    /// # Errors
    ///
    /// [`EntryError::Empty`] for an empty entry and [`EntryError::Comma`]
    /// for a comma; otherwise [`EntryError::Text`], for a NUL, a leading byte
    /// order mark or more than [`TEXT_MAX_LEN`] bytes.
    pub fn new(entry: &str) -> Result<Self, EntryError> {
        if entry.is_empty() {
            return Err(EntryError::Empty);
        }
        if entry.contains(',') {
            return Err(EntryError::Comma);
        }
        Ok(entry.parse().map(Self)?)
    }

    /// The entries as one text, separated by a comma and a space: "John
    /// Lennon, Paul McCartney" (M2-104 section 7.5.9.1, Multiple
    /// Entities/Names).
    ///
    /// # Errors
    ///
    /// [`BoundedTextError::TooLong`] past [`TEXT_MAX_LEN`] bytes.
    ///
    /// # Panics
    ///
    /// Never: the joined bytes are whole `&str`s, so they are UTF-8.
    ///
    /// ```
    /// use tutti_ump::flex::ListEntry;
    ///
    /// let entries = ["John Lennon", "Paul McCartney"].map(|e| e.parse::<ListEntry>().unwrap());
    /// let composers = ListEntry::join(&entries).unwrap();
    /// assert_eq!(composers.as_str(), "John Lennon, Paul McCartney");
    /// ```
    pub fn join(entries: &[Self]) -> Result<BoundedText<0, TEXT_MAX_LEN>, BoundedTextError> {
        let too_long = BoundedTextError::TooLong { max: TEXT_MAX_LEN };
        let mut bytes = [0; TEXT_MAX_LEN];
        let mut len = 0;
        for (i, entry) in entries.iter().enumerate() {
            for part in [if i > 0 { ", " } else { "" }, entry.0.as_str()] {
                let end = len + part.len();
                bytes
                    .get_mut(len..end)
                    .ok_or(too_long)?
                    .copy_from_slice(part.as_bytes());
                len = end;
            }
        }
        core::str::from_utf8(&bytes[..len])
            .expect("whole strs are UTF-8")
            .parse()
    }
}

/// An ISO 8601 date with an optional time, as a Recording/Concert Date holds
/// it (M2-104 section 7.5.9.2). It keeps the text it was parsed from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Iso8601Date(BoundedText<0, TEXT_MAX_LEN>);

/// A text that is not an ISO 8601 date with an optional time.
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[error("not an ISO 8601 date with an optional time")]
pub struct Iso8601DateError;

impl core::str::FromStr for Iso8601Date {
    type Err = Iso8601DateError;

    fn from_str(text: &str) -> Result<Self, Iso8601DateError> {
        Self::new(text)
    }
}

impl Iso8601Date {
    /// Parses `text`: a year (`2026`), a month (`2026-11`), a calendar date
    /// (`2026-11-15`, `20261115`), an ordinal date (`2026-319`, `2026319`) or
    /// a week date (`2026-W46`, `2026-W46-7`, `2026W467`). A date to the day
    /// (a calendar, ordinal or week day) may be followed by `T` and a time:
    /// `hh`, `hh:mm` or `hh:mm:ss` (the basic form has no colons) with a
    /// fraction (`.` or `,`) of the last part, and `24:00` for the end of the
    /// day, then `Z` or an offset `+hh`, `+hh:mm` (`+hhmm`) or the same with
    /// `-`. A year, a month or a week has no time: ISO 8601 defines none for
    /// reduced precision. The date and the time are both in the extended
    /// form or both in the basic one.
    ///
    /// # Errors
    ///
    /// [`Iso8601DateError`] for any other text, or a part out of its range
    /// (a month 13, February 29 in a year that is not a leap year, a week
    /// 53 in a year of 52).
    ///
    /// ```
    /// use tutti_ump::flex::Iso8601Date;
    ///
    /// assert!("2026-11-15T10:30:00+09:00".parse::<Iso8601Date>().is_ok());
    /// assert!("11/15/2026".parse::<Iso8601Date>().is_err());
    /// ```
    pub fn new(text: &str) -> Result<Self, Iso8601DateError> {
        if !is_date_with_optional_time(text) {
            return Err(Iso8601DateError);
        }
        text.parse().map(Self).map_err(|_| Iso8601DateError)
    }

    /// The text it was parsed from.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl core::fmt::Display for ListEntry {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.0.as_str())
    }
}

impl AsRef<str> for ListEntry {
    fn as_ref(&self) -> &str {
        self.0.as_str()
    }
}

impl core::fmt::Display for Iso8601Date {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.0.as_str())
    }
}

impl AsRef<str> for Iso8601Date {
    fn as_ref(&self) -> &str {
        self.0.as_str()
    }
}

impl core::fmt::Display for SyllableBody {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.0.as_str())
    }
}

impl AsRef<str> for SyllableBody {
    fn as_ref(&self) -> &str {
        self.0.as_str()
    }
}

/// Why a [`SyllableBody`] cannot be made.
///
/// M2-104 section 7.5.10 (Lyric Data Message).
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SyllableError {
    /// A space, carriage return or line feed inside the syllable: a message
    /// is one syllable, and these end a word, a line or a paragraph.
    #[error("a syllable holds no space, carriage return or line feed")]
    Separator,
    /// The syllable holds a NUL or a leading byte order mark, or is too long to
    /// keep room for the longest end, a carriage return and a line feed.
    #[error(transparent)]
    Text(#[from] BoundedTextError),
}

/// The text of one syllable of a Lyric Data or Ruby Data message: no space,
/// carriage return, line feed or NUL (M2-104 sections 7.5.10 and 7.5.12). It
/// may be empty, for a message that only ends a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SyllableBody(BoundedText<0, TEXT_MAX_LEN>);

impl core::str::FromStr for SyllableBody {
    type Err = SyllableError;

    fn from_str(body: &str) -> Result<Self, SyllableError> {
        Self::new(body)
    }
}

impl SyllableBody {
    /// The syllable `body`.
    ///
    /// # Errors
    ///
    /// [`SyllableError::Separator`] for a space, carriage return or line
    /// feed; otherwise [`SyllableError::Text`], for a NUL or a body past
    /// [`TEXT_MAX_LEN`] bytes less the two of the longest end.
    pub fn new(body: &str) -> Result<Self, SyllableError> {
        if body.contains([' ', '\r', '\n']) {
            return Err(SyllableError::Separator);
        }
        if body.len() > TEXT_MAX_LEN - 2 {
            return Err(BoundedTextError::TooLong {
                max: TEXT_MAX_LEN - 2,
            }
            .into());
        }
        Ok(body.parse().map(Self)?)
    }

    /// The syllable.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// How a syllable ends: what, at the end of the text, M2-104 sections 7.5.10
/// and 7.5.12 give as the end of a word, a line or a paragraph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SyllableEnd {
    /// Nothing: the word goes on in the next message.
    None,
    /// A space: the word ends.
    Word,
    /// A carriage return: the line ends.
    Line,
    /// A carriage return and a line feed: the paragraph ends.
    Paragraph,
}

impl SyllableEnd {
    const fn text(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Word => " ",
            Self::Line => "\r",
            Self::Paragraph => "\r\n",
        }
    }
}

/// One Lyric Data or Ruby Data message: a syllable and how it ends. An empty
/// body with no end is the melisma (sections 7.5.10.1 and 7.5.12.1), an
/// all-zero `Complete` packet: the previous syllable continues.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Syllable {
    /// The syllable.
    pub body: SyllableBody,
    /// How it ends.
    pub end: SyllableEnd,
}

/// What follows a melisma that ends a word (see [`Lyric::WordEnd`]).
///
/// M2-104 section 7.5.10.1 (Melisma Event).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WordEnd {
    /// A space: the word ends.
    Word,
    /// A space and a carriage return: the word and the line end.
    Line,
    /// A space, a carriage return and a line feed: the word, the line and the
    /// paragraph end.
    Paragraph,
}

impl WordEnd {
    const fn text(self) -> &'static str {
        match self {
            Self::Word => " ",
            Self::Line => " \r",
            Self::Paragraph => " \r\n",
        }
    }
}

/// The text of a language message: a BCP 47 language identifier, ASCII (M2-104 section
/// 7.5.11), such as `en` or `ja-JP`. It checks the identifier's shape, subtags of one to
/// eight letters or digits joined by hyphens, not the registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Language(BoundedText<0, TEXT_MAX_LEN>);

/// A text that is not a BCP 47 language identifier's shape.
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[error(
    "not a BCP 47 language identifier: subtags of one to eight ASCII letters or digits joined by hyphens"
)]
pub struct LanguageError;

impl core::str::FromStr for Language {
    type Err = LanguageError;

    fn from_str(text: &str) -> Result<Self, LanguageError> {
        Self::new(text)
    }
}

impl Language {
    /// The identifier `text`.
    ///
    /// # Errors
    ///
    /// [`LanguageError`] for an empty text, an empty subtag, a subtag of more than eight
    /// characters, or a character that is not an ASCII letter, digit or hyphen.
    pub fn new(text: &str) -> Result<Self, LanguageError> {
        let subtag = |tag: &str| {
            (1..=8).contains(&tag.len()) && tag.bytes().all(|b| b.is_ascii_alphanumeric())
        };
        if !text.split('-').all(subtag) {
            return Err(LanguageError);
        }
        text.parse().map(Self).map_err(|_| LanguageError)
    }

    /// The identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl core::fmt::Display for Language {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.0.as_str())
    }
}

impl AsRef<str> for Language {
    fn as_ref(&self) -> &str {
        self.0.as_str()
    }
}

/// One Lyric Data or Ruby Data message (sections 7.5.10 and 7.5.12).
#[expect(
    clippy::large_enum_variant,
    reason = "a Copy value built once and written, never stored in bulk; boxing would allocate"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lyric {
    /// A syllable and how it ends.
    Syllable(Syllable),
    /// A melisma (sections 7.5.10.1 and 7.5.12.1): the all-zero `Complete` packet, the
    /// previous syllable continues.
    Melisma,
    /// The message that follows a melisma that ends a word: a space, and the carriage
    /// return and line feed that end the line and the paragraph.
    WordEnd(WordEnd),
}

/// A Metadata Text message (Status Bank 1, Table 16), each Status with the payload it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MetadataText {
    /// Unknown Metadata Text Event.
    UnknownMetadataTextEvent(BoundedText<0, TEXT_MAX_LEN>),
    /// Project Name. Table 16 sets its Address field to 1 (Group), so [`packets`](Self::packets)
    /// addresses it to the Group whatever address it is given.
    ProjectName(BoundedText<0, TEXT_MAX_LEN>),
    /// Composition (Song) Name.
    CompositionName(BoundedText<0, TEXT_MAX_LEN>),
    /// MIDI Clip Name. Table 16 sets its Address field to 1 (Group), so
    /// [`packets`](Self::packets) addresses it to the Group whatever address it is given.
    MidiClipName(BoundedText<0, TEXT_MAX_LEN>),
    /// Copyright Notice.
    CopyrightNotice(BoundedText<0, TEXT_MAX_LEN>),
    /// Composer Name.
    ComposerName(BoundedText<0, TEXT_MAX_LEN>),
    /// Lyricist Name.
    LyricistName(BoundedText<0, TEXT_MAX_LEN>),
    /// Arranger Name.
    ArrangerName(BoundedText<0, TEXT_MAX_LEN>),
    /// Publisher Name.
    PublisherName(BoundedText<0, TEXT_MAX_LEN>),
    /// Primary Performer Name.
    PrimaryPerformerName(BoundedText<0, TEXT_MAX_LEN>),
    /// Accompanying Performer Name.
    AccompanyingPerformerName(BoundedText<0, TEXT_MAX_LEN>),
    /// Recording/Concert Date (section 7.5.9.2).
    RecordingConcertDate(Iso8601Date),
    /// Recording/Concert Location.
    RecordingConcertLocation(BoundedText<0, TEXT_MAX_LEN>),
}

/// A Performance Text message (Status Bank 2, Table 16), each Status with the payload it
/// takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PerformanceText {
    /// Unknown Performance Text Events.
    UnknownPerformanceTextEvents(BoundedText<0, TEXT_MAX_LEN>),
    /// Lyrics (Lyric Data, section 7.5.10).
    Lyrics(Lyric),
    /// Lyrics Language (section 7.5.11).
    LyricsLanguage(Language),
    /// Ruby (Ruby Data, section 7.5.12).
    Ruby(Lyric),
    /// Ruby Language.
    RubyLanguage(Language),
}

/// The bytes of a [`Lyric`] message.
fn lyric_bytes(lyric: &Lyric) -> ([u8; TEXT_MAX_LEN], usize) {
    let mut text = [0; TEXT_MAX_LEN];
    let len = match lyric {
        Lyric::Melisma => 0,
        Lyric::WordEnd(end) => {
            let end = end.text().as_bytes();
            text[..end.len()].copy_from_slice(end);
            end.len()
        }
        Lyric::Syllable(syllable) => {
            let body = syllable.body.0.as_str().as_bytes();
            let end = syllable.end.text().as_bytes();
            text[..body.len()].copy_from_slice(body);
            text[body.len()..body.len() + end.len()].copy_from_slice(end);
            body.len() + end.len()
        }
    };
    (text, len)
}

fn plain(text: &BoundedText<0, TEXT_MAX_LEN>) -> ([u8; TEXT_MAX_LEN], usize) {
    let bytes = text.as_str().as_bytes();
    let mut out = [0; TEXT_MAX_LEN];
    out[..bytes.len()].copy_from_slice(bytes);
    (out, bytes.len())
}

impl MetadataText {
    /// The packets of this message, addressed to `address` of `group`. A text of up to
    /// 12 bytes is one `Complete` packet (an empty one is a `Complete` of zeros). A longer
    /// one is a `Start`, any number of `Continue`, then an `End`, each carrying 12 bytes
    /// but the last, which carries one to 12 and is padded with zeros. Nothing is
    /// allocated, and the packets carry no timing.
    ///
    /// ```
    /// use tutti_ump::{Message, Group};
    /// use tutti_ump::unicode::BoundedText;
    /// use tutti_ump::Form;
    /// use tutti_ump::flex::{self, Data, MetadataText};
    ///
    /// let text = "thirteen byte".parse::<BoundedText<0, 384>>().unwrap();
    /// let mut packets = MetadataText::CopyrightNotice(text)
    ///     .packets(Group::new(0).unwrap(), flex::Address::Group);
    /// assert_eq!(packets.len(), 2);
    /// let Ok(Message::FlexData(_, Data::MetadataText(packet))) = packets.next().unwrap().decode()
    /// else {
    ///     unreachable!()
    /// };
    /// assert_eq!(packet.form, Form::Start);
    /// ```
    #[must_use]
    pub fn packets(&self, group: Group, address: Address) -> Packets {
        use MetadataStatus as S;
        let (status, (text, len)) = match self {
            Self::UnknownMetadataTextEvent(t) => (S::UnknownMetadataTextEvent, plain(t)),
            Self::ProjectName(t) => (S::ProjectName, plain(t)),
            Self::CompositionName(t) => (S::CompositionName, plain(t)),
            Self::MidiClipName(t) => (S::MidiClipName, plain(t)),
            Self::CopyrightNotice(t) => (S::CopyrightNotice, plain(t)),
            Self::ComposerName(t) => (S::ComposerName, plain(t)),
            Self::LyricistName(t) => (S::LyricistName, plain(t)),
            Self::ArrangerName(t) => (S::ArrangerName, plain(t)),
            Self::PublisherName(t) => (S::PublisherName, plain(t)),
            Self::PrimaryPerformerName(t) => (S::PrimaryPerformerName, plain(t)),
            Self::AccompanyingPerformerName(t) => (S::AccompanyingPerformerName, plain(t)),
            Self::RecordingConcertDate(d) => (S::RecordingConcertDate, plain(&d.0)),
            Self::RecordingConcertLocation(t) => (S::RecordingConcertLocation, plain(t)),
        };
        // Table 16 sets the Address of a Project Name and a MIDI Clip Name to 1 (Group).
        let address = match self {
            Self::ProjectName(_) | Self::MidiClipName(_) => Address::Group,
            _ => address,
        };
        Packets::new(group, address, Status::Metadata(status), text, len)
    }
}

impl PerformanceText {
    /// The packets of this message, addressed to `address` of `group`, framed as
    /// [`MetadataText::packets`] frames them. A [`Lyric`] is its syllable joined to its
    /// end (sections 7.5.10 and 7.5.12), the bytes after the end zero.
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_ump::flex::{self, Lyric, PerformanceText, WordEnd};
    ///
    /// let (group, address) = (Group::new(0).unwrap(), flex::Address::Group);
    /// let melisma = PerformanceText::Lyrics(Lyric::Melisma).packets(group, address);
    /// let end = PerformanceText::Lyrics(Lyric::WordEnd(WordEnd::Word)).packets(group, address);
    /// assert_eq!(melisma.chain(end).count(), 2);
    /// ```
    #[must_use]
    pub fn packets(&self, group: Group, address: Address) -> Packets {
        use PerformanceStatus as S;
        let (status, (text, len)) = match self {
            Self::UnknownPerformanceTextEvents(t) => (S::UnknownPerformanceTextEvents, plain(t)),
            Self::Lyrics(l) => (S::Lyrics, lyric_bytes(l)),
            Self::LyricsLanguage(l) => (S::LyricsLanguage, plain(&l.0)),
            Self::Ruby(l) => (S::Ruby, lyric_bytes(l)),
            Self::RubyLanguage(l) => (S::RubyLanguage, plain(&l.0)),
        };
        Packets::new(group, address, Status::Performance(status), text, len)
    }
}

/// The packets of one text message; see [`MetadataText::packets`],
/// and [`PerformanceText::packets`]. It holds a copy of the text.
///
/// M2-104 sections 7.5.1 and 7.5.9 (Flex Data Messages General Format; Text Messages Common Format).
#[derive(Clone, Debug)]
pub struct Packets {
    group: Group,
    address: Address,
    status: Status,
    text: [u8; TEXT_MAX_LEN],
    len: usize,
    at: usize,
    started: bool,
}

impl Packets {
    fn new(
        group: Group,
        address: Address,
        status: Status,
        text: [u8; TEXT_MAX_LEN],
        len: usize,
    ) -> Self {
        Self {
            group,
            address,
            status,
            text,
            len,
            at: 0,
            started: false,
        }
    }

    /// The packets still to come.
    fn rest(&self) -> stream::TextPackets<'_, BYTES_PER_PACKET> {
        stream::TextPackets::resume(&self.text[self.at..self.len], self.started)
    }
}

impl Iterator for Packets {
    type Item = Ump;

    fn next(&mut self) -> Option<Ump> {
        let (form, bytes) = self.rest().next()?;
        self.at += (self.len - self.at).min(BYTES_PER_PACKET);
        self.started = true;
        let data = Data::from(Packet {
            address: self.address,
            status: self.status,
            form,
            bytes,
        });
        Some(Ump::from(Message::FlexData(self.group, data)))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.rest().size_hint()
    }
}

impl ExactSizeIterator for Packets {}
impl FusedIterator for Packets {}
