//! Flex Data messages: information about the song, such as tempo, key, chords and lyrics.
//!
//! A pressed key says which note to play. It does not say how fast the song is, what key it is
//! in or what the words are. *Flex Data* messages carry that (M2-104 section 7.5).
//!
//! # Examples
//!
//! Sending a composer's name, which takes two packets, and reading it back:
//!
//! ```
//! use tutti_ump::Group;
//! use tutti_ump::assembler::Step;
//! use tutti_ump::flex::{Address, MetadataText, TextAssembler};
//!
//! let name = MetadataText::ComposerName("Ludwig van Beethoven".parse().unwrap());
//! let packets = name.packets(Group::MIN, Address::Group);
//! assert_eq!(packets.len(), 2);
//!
//! let mut assembler = TextAssembler::<_, 64>::new([0; 64], 1).unwrap();
//! let mut done = 0;
//! for ump in packets {
//!     if let Step::Complete(text) = assembler.push(ump) {
//!         assert_eq!(text.text, "Ludwig van Beethoven");
//!         done += 1;
//!     }
//! }
//! assert_eq!(done, 1);
//! ```
//!
//! # Which type do you need?
//!
//! **To read a Flex Data message**, decode the packet and match on [`Data`].
//!
//! **To set up the song**, use [`SetTempo`], [`SetTimeSignature`], [`SetMetronome`],
//! [`SetKeySignature`] or [`SetChordName`]. Each fits in one packet.
//!
//! **To send text** about the song, use [`MetadataText`]. For lyrics, use [`PerformanceText`].
//!
//! **To read text back**, use a [`TextAssembler`], which joins its packets.
//!
//! Each message goes to an [`Address`]: one channel (usually one instrument) or a whole group
//! of 16 channels.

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

/// The longest text one Flex Data message carries, in bytes.
///
/// That is 32 packets of 12 bytes: a `Start`, 30 `Continue` and an `End` (M2-104 section 7.5.1).
pub const TEXT_MAX_LEN: usize = MAX_PACKETS * BYTES_PER_PACKET;

/// Why a text is not a [`ListEntry`].
///
/// A comma or an empty name would break the list, and some characters cannot travel at all.
///
/// M2-104 section 7.5.9.1.
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum EntryError {
    /// The entry holds a comma, which separates entries.
    #[error("an entry of a list holds no comma")]
    Comma,
    /// The entry is empty, which would put two separators in a row.
    #[error("an entry of a list is not empty")]
    Empty,
    /// It holds a NUL or a leading byte order mark, or is over [`TEXT_MAX_LEN`] bytes.
    #[error(transparent)]
    Text(#[from] BoundedTextError),
}

/// One name in a list inside a text, such as one of several composers.
///
/// A comma separates the names, so an entry holds none. Join entries with
/// [`join`](Self::join). An entry is also a Flex text: UTF-8 with no NUL, no leading byte order
/// mark and at most [`TEXT_MAX_LEN`] bytes.
///
/// M2-104 sections 7.5.1, 7.5.9 and 7.5.9.1 (Multiple Entities/Names).
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::{EntryError, ListEntry};
///
/// assert!(ListEntry::new("Paul McCartney").is_ok());
/// assert_eq!(ListEntry::new("McCartney, Paul"), Err(EntryError::Comma));
/// assert_eq!(ListEntry::new(""), Err(EntryError::Empty));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ListEntry(BoundedText<0, TEXT_MAX_LEN>);

impl core::str::FromStr for ListEntry {
    type Err = EntryError;

    fn from_str(entry: &str) -> Result<Self, EntryError> {
        Self::new(entry)
    }
}

impl ListEntry {
    /// Creates an entry.
    ///
    /// # Errors
    ///
    /// Returns [`EntryError::Empty`] for an empty text, [`EntryError::Comma`] for a comma, and
    /// [`EntryError::Text`] for a NUL, a leading byte order mark or more than [`TEXT_MAX_LEN`]
    /// bytes.
    ///
    /// # Examples
    ///
    /// See the example on [`ListEntry`].
    pub fn new(entry: &str) -> Result<Self, EntryError> {
        if entry.is_empty() {
            return Err(EntryError::Empty);
        }
        if entry.contains(',') {
            return Err(EntryError::Comma);
        }
        Ok(entry.parse().map(Self)?)
    }

    /// Returns the entries as one text, separated by a comma and a space.
    ///
    /// # Errors
    ///
    /// Returns [`BoundedTextError::TooLong`] if the result is over [`TEXT_MAX_LEN`] bytes.
    ///
    /// # Panics
    ///
    /// It does not panic in practice: the result is built from whole strings, so it is UTF-8.
    ///
    /// # Examples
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

/// A date, with or without a time, written the ISO 8601 way, such as `2026-11-15`.
///
/// It is what a Recording/Concert Date holds (M2-104 section 7.5.9.2), and keeps the text it was
/// parsed from.
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::Iso8601Date;
///
/// assert!("2026-11-15T10:30:00+09:00".parse::<Iso8601Date>().is_ok());
/// assert!("11/15/2026".parse::<Iso8601Date>().is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Iso8601Date(BoundedText<0, TEXT_MAX_LEN>);

/// The text is not an ISO 8601 date with an optional time.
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
    /// Parses `text` as a date.
    ///
    /// # Errors
    ///
    /// Returns [`Iso8601DateError`] for a form not listed below, or for a part out of range, such as
    /// month 13, 29 February outside a leap year, or week 53 in a year of 52.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::flex::Iso8601Date;
    ///
    /// assert!(Iso8601Date::new("2026-W46-7").is_ok()); // week date
    /// assert!(Iso8601Date::new("2026-319").is_ok()); // day of the year
    /// assert!(Iso8601Date::new("2026-02-29").is_err()); // 2026 is no leap year
    /// ```
    ///
    /// # Accepted forms
    ///
    /// - A year (`2026`), a month (`2026-11`) or a week (`2026-W46`), without a time.
    /// - A calendar date (`2026-11-15`, `20261115`), an ordinal date (`2026-319`, `2026319`) or a
    ///   week date (`2026-W46-7`, `2026W467`).
    ///
    /// A date to the day may be followed by `T` and a time: `hh`, `hh:mm` or `hh:mm:ss`, with no
    /// colons in the basic form. The last part may have a fraction (`.` or `,`). `24:00` means the
    /// end of the day.
    ///
    /// After the time may come `Z` or an offset: `+hh`, `+hh:mm` (`+hhmm`), or the same with `-`.
    /// The date and the time are both in the extended form, with separators, or both in the basic
    /// form, without.
    pub fn new(text: &str) -> Result<Self, Iso8601DateError> {
        if !is_date_with_optional_time(text) {
            return Err(Iso8601DateError);
        }
        text.parse().map(Self).map_err(|_| Iso8601DateError)
    }

    /// Returns the text it was parsed from.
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

/// Why a text is not a [`SyllableBody`].
///
/// It holds more than one syllable, or characters that cannot travel, or is too long.
///
/// M2-104 section 7.5.10 (Lyric Data Message).
#[derive(Error, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SyllableError {
    /// A space, carriage return or line feed: these end a word, a line or a paragraph, and a message
    /// holds one syllable.
    #[error("a syllable holds no space, carriage return or line feed")]
    Separator,
    /// It holds a NUL or a leading byte order mark, or is over 382 bytes.
    #[error(transparent)]
    Text(#[from] BoundedTextError),
}

/// The letters of one syllable of lyrics, such as `hel` in "hello".
///
/// It holds no space, carriage return, line feed or NUL: how the syllable ends is a
/// [`SyllableEnd`]. It may be empty, for a message that only ends a word.
///
/// M2-104 sections 7.5.10 and 7.5.12.
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::{SyllableBody, SyllableError};
///
/// assert_eq!(SyllableBody::new("hel").unwrap().as_str(), "hel");
/// assert_eq!(SyllableBody::new("hello world"), Err(SyllableError::Separator));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SyllableBody(BoundedText<0, TEXT_MAX_LEN>);

impl core::str::FromStr for SyllableBody {
    type Err = SyllableError;

    fn from_str(body: &str) -> Result<Self, SyllableError> {
        Self::new(body)
    }
}

impl SyllableBody {
    /// Creates a syllable.
    ///
    /// # Errors
    ///
    /// Returns [`SyllableError::Separator`] for a space, carriage return or line feed. Returns
    /// [`SyllableError::Text`] for a NUL, a leading byte order mark or more than 382 bytes, which
    /// leaves room for the longest ending.
    ///
    /// # Examples
    ///
    /// See the example on [`SyllableBody`].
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

    /// Returns the syllable.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// What comes after a syllable: nothing, or the end of a word, line or paragraph.
///
/// M2-104 sections 7.5.10 and 7.5.12.
///
/// # Examples
///
/// "Hel-lo" is two messages, the first with no ending:
///
/// ```
/// use tutti_ump::flex::{Lyric, Syllable, SyllableEnd};
///
/// let first = Lyric::Syllable(Syllable { body: "hel".parse().unwrap(), end: SyllableEnd::None });
/// let last = Lyric::Syllable(Syllable { body: "lo".parse().unwrap(), end: SyllableEnd::Word });
/// assert_ne!(first, last);
/// ```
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

/// One syllable and how it ends.
///
/// An empty body with [`SyllableEnd::None`] is the same packet as [`Lyric::Melisma`].
///
/// M2-104 sections 7.5.10 and 7.5.12.
///
/// # Examples
///
/// See the example on [`SyllableEnd`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Syllable {
    /// The letters.
    pub body: SyllableBody,
    /// What comes after them.
    pub end: SyllableEnd,
}

/// The word, line or paragraph that ends after a melisma, one syllable sung over several notes.
///
/// See [`Lyric::WordEnd`] (M2-104 section 7.5.10.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WordEnd {
    /// A space: the word ends.
    Word,
    /// A space and a carriage return: the word and the line end.
    Line,
    /// A space, a carriage return and a line feed: word, line and paragraph end.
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

/// The language of some lyrics, as a BCP 47 code such as `en` or `ja-JP`.
///
/// Only the shape is checked (parts of one to eight ASCII letters or digits, joined by hyphens),
/// not whether the language is registered.
///
/// M2-104 section 7.5.11.
///
/// # Examples
///
/// ```
/// use tutti_ump::flex::Language;
///
/// assert_eq!(Language::new("ja-JP").unwrap().as_str(), "ja-JP");
/// assert!(Language::new("ja_JP").is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Language(BoundedText<0, TEXT_MAX_LEN>);

/// The text does not have the shape of a BCP 47 language code.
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
    /// Creates a language code.
    ///
    /// # Errors
    ///
    /// Returns [`LanguageError`] for an empty text, an empty part, a part over eight characters, a
    /// character other than an ASCII letter, digit or hyphen, or a text over [`TEXT_MAX_LEN`]
    /// bytes.
    ///
    /// # Examples
    ///
    /// See the example on [`Language`].
    pub fn new(text: &str) -> Result<Self, LanguageError> {
        let subtag = |tag: &str| {
            (1..=8).contains(&tag.len()) && tag.bytes().all(|b| b.is_ascii_alphanumeric())
        };
        if !text.split('-').all(subtag) {
            return Err(LanguageError);
        }
        text.parse().map(Self).map_err(|_| LanguageError)
    }

    /// Returns the code.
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

/// One message of lyrics: usually one syllable, sent when it is sung.
///
/// It is also used for *ruby*, a pronunciation guide printed beside the words (M2-104 sections
/// 7.5.10 and 7.5.12).
///
/// # Examples
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::flex::{Address, Lyric, PerformanceText, Syllable, SyllableEnd};
///
/// let la = Lyric::Syllable(Syllable { body: "la".parse().unwrap(), end: SyllableEnd::Word });
/// let packets = PerformanceText::Lyrics(la).packets(Group::MIN, Address::Group);
/// assert_eq!(packets.len(), 1);
/// ```
#[expect(
    clippy::large_enum_variant,
    reason = "a Copy value built once and written, never stored in bulk; boxing would allocate"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lyric {
    /// A syllable and how it ends.
    Syllable(Syllable),
    /// The previous syllable is still being sung, on a new note.
    ///
    /// On the wire it is a `Complete` packet of zeros (M2-104 sections 7.5.10.1 and 7.5.12.1).
    Melisma,
    /// Sent after a [`Melisma`](Self::Melisma) that ends a word, since that had no room to say so.
    WordEnd(WordEnd),
}

/// Text about the song, such as its name or composer.
///
/// Each variant holds the text. Send one with [`packets`](Self::packets) and read it back with a
/// [`TextAssembler`]. A text takes up to [`TEXT_MAX_LEN`] bytes.
///
/// Status Bank 1 of M2-104 Table 16.
///
/// # Examples
///
/// ```
/// use tutti_ump::Group;
/// use tutti_ump::flex::{Address, MetadataText};
///
/// let title = MetadataText::CompositionName("Ode to Joy".parse().unwrap());
/// assert_eq!(title.packets(Group::MIN, Address::Group).len(), 1);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MetadataText {
    /// Text of no stated meaning.
    UnknownMetadataTextEvent(BoundedText<0, TEXT_MAX_LEN>),
    /// The project's name.
    ///
    /// It always goes to the whole group: [`packets`](Self::packets) ignores the address you give
    /// (Table 16).
    ProjectName(BoundedText<0, TEXT_MAX_LEN>),
    /// The song's name.
    CompositionName(BoundedText<0, TEXT_MAX_LEN>),
    /// The name of the clip, a stored piece of MIDI.
    ///
    /// Like a project name, it always goes to the whole group (Table 16).
    MidiClipName(BoundedText<0, TEXT_MAX_LEN>),
    /// The copyright notice.
    CopyrightNotice(BoundedText<0, TEXT_MAX_LEN>),
    /// Who composed it.
    ComposerName(BoundedText<0, TEXT_MAX_LEN>),
    /// Who wrote the words.
    LyricistName(BoundedText<0, TEXT_MAX_LEN>),
    /// Who arranged it.
    ArrangerName(BoundedText<0, TEXT_MAX_LEN>),
    /// Who publishes it.
    PublisherName(BoundedText<0, TEXT_MAX_LEN>),
    /// The main performer.
    PrimaryPerformerName(BoundedText<0, TEXT_MAX_LEN>),
    /// An accompanying performer.
    AccompanyingPerformerName(BoundedText<0, TEXT_MAX_LEN>),
    /// When it was recorded or performed (M2-104 section 7.5.9.2).
    RecordingConcertDate(Iso8601Date),
    /// Where it was recorded or performed.
    RecordingConcertLocation(BoundedText<0, TEXT_MAX_LEN>),
}

/// Text that goes along with the music as it plays, such as lyrics.
///
/// Status Bank 2 of M2-104 Table 16.
///
/// # Examples
///
/// See the example on [`Lyric`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PerformanceText {
    /// Text of no stated meaning.
    UnknownPerformanceTextEvents(BoundedText<0, TEXT_MAX_LEN>),
    /// The words being sung (M2-104 section 7.5.10).
    Lyrics(Lyric),
    /// The language of the lyrics (section 7.5.11).
    LyricsLanguage(Language),
    /// Ruby text: a pronunciation guide for the lyrics (section 7.5.12).
    Ruby(Lyric),
    /// The language of the ruby text.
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
    /// Returns the packets of this message for `address` on `group`.
    ///
    /// A text of up to 12 bytes is one packet. A longer one is split 12 bytes at a time, the last
    /// padded with zeros. Nothing is allocated, and the packets carry no timing. Project and clip
    /// names go to the whole group whatever `address` says.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::flex::{Address, Data, MetadataText};
    /// use tutti_ump::{Form, Group, Message};
    ///
    /// let text = "thirteen byte".parse().unwrap();
    /// let mut packets = MetadataText::CopyrightNotice(text).packets(Group::MIN, Address::Group);
    /// assert_eq!(packets.len(), 2);
    /// let Ok(Message::FlexData(_, Data::MetadataText(first))) = packets.next().unwrap().decode()
    /// else {
    ///     unreachable!()
    /// };
    /// assert_eq!(first.form, Form::Start);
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
    /// Returns the packets of this message for `address` on `group`.
    ///
    /// They are split as [`MetadataText::packets`] splits them. A [`Lyric`] is sent as its syllable
    /// followed by its ending.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_ump::flex::{Address, Lyric, PerformanceText, WordEnd};
    ///
    /// let (group, address) = (Group::MIN, Address::Group);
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

/// The packets of one text message, as an iterator. It holds a copy of the text.
///
/// Created by [`MetadataText::packets`] and [`PerformanceText::packets`].
///
/// M2-104 sections 7.5.1 and 7.5.9.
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
