//! Converting a Standard MIDI File to a MIDI 2.0 Clip File: [`Smf::to_clip`].

use crate::smf::{default_tempo, default_time_signature};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::num::NonZeroU8;
use tutti_ump::flex;
use tutti_ump::sysex7;

use tutti_midi_ci::message::is_property_exchange;
use tutti_ump::flex::{
    BarAccents, Data, KeySharpsFlats, Note, SetKeySignature, SetMetronome, SetTempo,
    SetTimeSignature, Setup,
};
use tutti_ump::flex::{MetadataText, SyllableError};

use tutti_ump::reserved::MaybeReserved;
use tutti_ump::unicode::BoundedText;
use tutti_ump::utility::TicksPerQuarterNote;
use tutti_ump::{Group, Message, Ump};

use unicode_normalization::UnicodeNormalization;

#[cfg(doc)]
use super::Sequence;
use super::Time;
use crate::Clip;
use crate::Smf;
use crate::Tick;
use crate::clip::ConfigurationHeader;
#[cfg(doc)]
use crate::smf::header::Division;
use crate::smf::meta;
use crate::smf::meta::{MicrosecondsPerQuarterNote, TextType};
use crate::smf::sysex;
use crate::smf::track::Event;

use lyrics::Lyrics;

mod lyrics;

/// Why a file cannot be converted to a Clip File.
///
/// Returned by [`Smf::to_clip`] (M2-116 section 3.3, SMF 1.0 section 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The converted clip cannot be made, for example because a gap is too long
    /// ([`crate::clip::BuildError::TooLarge`]).
    #[error(transparent)]
    Clip(#[from] crate::clip::BuildError),
    /// The file counts video frames ([`Division::Smpte`]), but a Clip File counts ticks in a
    /// quarter note.
    #[error("a file in SMPTE time has no ticks per quarter note to make a clip of")]
    Smpte,
    /// The file holds separate pieces (format 2 or above), but a Clip File has one timeline.
    #[error("a file of independent sequences has no one timeline to make a clip of")]
    Format2,
}

/// Why an event of the file is not in the clip.
///
/// M2-116 section 3.3 gives the message that stands for each meta-event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reason {
    /// MIDI 2.0 has no message for it (M2-116 Appendix B lists none).
    ///
    /// This covers Sequence Number, Marker, Cue Point, Instrument, Program and Device Name,
    /// Sequencer Specific, any other meta event, and an `F7` escape.
    NoReplacement,
    /// SMPTE Offset: M2-116 Appendix B names a successor, but M2-104 v1.1.2 defines none yet.
    ReplacementUndefined,
    /// Channel Prefix or MIDI Port Prefix, which the packet itself already says.
    ///
    /// A prefix says which channel or port later meta events are about. In a clip every converted
    /// message is addressed to the whole Group, so nothing is left to say.
    Addressing,
    /// The name of a track other than the first: a clip has no tracks to name (SMF 1.0 section
    /// 3.3).
    TrackName,
    /// A text that is not UTF-8.
    ///
    /// The clip's text is UTF-8 (M2-104 sections 1.8 and 7.5.9), and the file does not say its
    /// encoding.
    TextNotUtf8,
    /// A text the message cannot carry: one with a NUL byte, or over 384 bytes.
    Text(SyllableError),
    /// A lyric of only line breaks, or empty (a note sung on, RP-017 section 7), with no syllable
    /// before it.
    LyricWithoutSyllable,
    /// A lyric with bytes that are no character of the set in use (RP-026 section 5).
    LyricNotInCharacterSet,
    /// A lyric in a character set RP-026 does not define; lyrics are ignored until a defined one
    /// (section 5).
    UndefinedCharacterSet,
    /// A lyric whose song information tag names no item RP-026 section 5 lists.
    UndefinedSongItem,
    /// A key signature of more than 7 sharps or flats.
    KeySignatureOutOfRange,
    /// A time signature whose bottom number is a whole note, which the clip's field reads as
    /// non-standard (M2-104 section 7.5.4).
    WholeNoteDenominator,
    /// A time signature of no beats; the field holds 1 to 256 (M2-104 section 7.5.4).
    ZeroNumerator,
    /// A System Exclusive that is not one whole message from `F0` to `F7`.
    SysExNotComplete,
    /// A MIDI-CI Property Exchange message, which a Clip File may not hold.
    ///
    /// It is Universal System Exclusive `7E`, sub-ID#1 `0D`, sub-ID#2 `30` to `3F` (M2-101 section
    /// 8; M2-116 sections 6.4 and 7.2).
    PropertyExchange,
    /// A tempo or time signature that a later one took the place of.
    ///
    /// A clip holds one of each at a position (see [`Smf::to_clip`]).
    Replaced,
    /// A meta event whose data makes no sense for its type ([`meta::Event::Malformed`]).
    MalformedMeta,
    /// A tempo of zero microseconds, which is no tempo (M2-104 section 7.5.3).
    ///
    /// Where nothing else sets one, the clip's default of 120 beats per minute stands.
    ZeroTempo,
    /// A text with no bytes, other than a lyric.
    EmptyText,
}

/// Something left out: an event, or one of the track's opening items.
///
/// SMF 1.0 sections 3.2 and 3.3.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Part {
    /// An event of the track.
    Event(Event),
    /// An opening item of the track, at tick 0.
    Opening(meta::Opening),
}

/// An event of the file that is not in the clip, and why.
///
/// M2-116 section 3.3.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dropped {
    /// The track it was in.
    pub track: usize,
    /// Where it was.
    pub tick: Tick,
    /// What was left out.
    pub part: Part,
    /// Why.
    pub reason: Reason,
}

/// How the clip's lyric differs from the file's.
///
/// RP-026 sections 3 to 5. Codes read as they are defined (Ruby, tags, breaks) do not count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LyricChange {
    /// Bytes with no character set tag that are also UTF-8 were read as ANSI, as RP-026 section 5
    /// says.
    ///
    /// A file meant as UTF-8 marks it with a byte order mark.
    Utf8ReadAsAnsi,
    /// Part of the event is in an undefined character set; the rest is in the clip.
    UndefinedCharacterSetLeftOut,
    /// A song information tag names no listed item, or its text cannot be carried; the rest is in
    /// the clip.
    SongItemLeftOut,
    /// The text belongs to a tag an earlier event opened, so it is in that tag's message.
    SongItemContinued,
}

/// A lyric the clip holds differently from the file.
///
/// M2-116 section 3.3.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Changed {
    /// The track it was in.
    pub track: usize,
    /// Where it was.
    pub tick: Tick,
    /// The event.
    pub event: Event,
    /// How the clip's text differs.
    pub change: LyricChange,
}

/// A tempo or time signature moved to where a Clip File allows it.
///
/// A tempo must sit on a 1/24 quarter note, and a time signature on a bar line (M2-104 sections
/// 7.5.3 and 7.5.4).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Moved {
    /// The track it was in.
    pub track: usize,
    /// Where the file had it.
    pub from: Tick,
    /// Where the clip has it.
    pub moved_to: Tick,
    /// The event.
    pub event: Event,
}

/// A converted clip and a report of what did not convert exactly.
///
/// Check the lists if an exact conversion matters to you.
///
/// `dropped` is in the order the clip would have had the events: by tick, track, then the track's
/// order.
///
/// M2-116 section 3.3 gives the message that stands for each meta-event.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "`dropped` lists the events the clip lacks"]
#[non_exhaustive]
pub struct Output {
    /// The Clip File.
    pub clip: Clip,
    /// The events with no counterpart.
    pub dropped: Vec<Dropped>,
    /// The tempo and time signature events that were moved, in the order of `from`.
    ///
    /// One that took an earlier one's position appears in `dropped` as [`Reason::Replaced`]
    /// instead.
    pub moved: Vec<Moved>,
    /// The lyrics the clip holds only part of, or reads other than by the file's tags, in tick
    /// order.
    pub altered: Vec<Changed>,
}

/// The distance in ticks between the positions of a grid of `numerator /
/// denominator` ticks that fall on a whole tick: the grid's step cannot
/// divide a tick, so the grid is every position that is one.
fn whole_tick_step(numerator: u64, denominator: u64) -> u64 {
    fn gcd(a: u64, b: u64) -> u64 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    numerator / gcd(numerator, denominator)
}

/// The grid position nearest `tick` (a tie goes later), never before
/// `origin`, and the last position at or before `end` when the nearest is past
/// it. The arithmetic cannot overflow: a position past `u64::MAX` is past
/// `end`.
fn snap(tick: u64, origin: u64, step: u64, end: u64) -> u64 {
    let Some(past) = tick.checked_sub(origin).filter(|&d| d > 0) else {
        return origin;
    };
    let steps = past / step + u64::from(past % step >= step - step / 2);
    let at = steps
        .checked_mul(step)
        .and_then(|d| origin.checked_add(d))
        .filter(|&at| at <= end);
    at.unwrap_or_else(|| origin + end.saturating_sub(origin) / step * step)
}

/// Whether `event` is a Set Tempo with a tempo: not a zero, which has no Flex
/// form.
fn has_tempo(event: &Event) -> bool {
    matches!(event, Event::Meta(meta::Event::SetTempo(crate::smf::meta::SetTempo { microseconds_per_quarter_note, .. })) if microseconds_per_quarter_note.bpm().is_some())
}

/// Whether a Time Signature converts: a whole-note denominator or a numerator
/// of 0 does not (see [`Reason`]), so it has no bar grid either.
const fn has_bar_grid(numerator: u8, denominator_power: u8) -> bool {
    numerator != 0 && denominator_power != 0
}

/// The step in ticks between bar boundaries of a bar of `numerator` notes of
/// `2^power` per whole note: `4 * numerator * tpq / 2^power` ticks, reduced to
/// the whole-tick boundaries.
fn bar_step(ticks_per_quarter: TicksPerQuarterNote, numerator: u8, power: u8) -> u64 {
    let bar = 4 * u64::from(numerator) * u64::from(ticks_per_quarter.get());
    bar >> bar.trailing_zeros().min(u32::from(power))
}

/// Where in a tick's events a message goes: M2-116 sections 7.1.1 and 7.1.2
/// put the first Set Tempo, then the first Set Time Signature, at the Start
/// of Clip.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Tempo,
    Signature,
    Other,
}

fn flex(setup: Setup) -> Ump {
    Message::FlexData(Group::MIN, Data::Setup(setup)).into()
}

/// The Set Tempo message of `microseconds_per_quarter_note`, `None` for the zero that is
/// no tempo.
fn tempo(microseconds_per_quarter_note: MicrosecondsPerQuarterNote) -> Option<Ump> {
    SetTempo::from_micros_per_quarter(microseconds_per_quarter_note.get())
        .map(|tempo| flex(Setup::SetTempo(tempo)))
}

fn signature(
    numerator: NonZeroU8,
    denominator: u8,
    number_of_32nd_notes: u8,
    midi_clocks_per_metronome_click: u8,
) -> [Ump; 2] {
    [
        flex(Setup::SetTimeSignature(SetTimeSignature {
            numerator: numerator.get(),
            denominator,
            number_of_32nd_notes,
        })),
        // SMF has the clocks per click only, so the bar is not divided:
        // An undivided bar has Bar Accent Part 1 equal to the beats in the
        // bar and Parts 2 and 3 zero, and a Subdivision Clicks value of 0
        // means none (M2-104 section 7.5.5).
        flex(Setup::SetMetronome(SetMetronome {
            clocks_per_click: midi_clocks_per_metronome_click,
            accents: BarAccents::Undivided(numerator),
            subdivision_clicks_1: 0,
            subdivision_clicks_2: 0,
        })),
    ]
}

/// The key signature of `sharps` and `minor`: the sharps or flats, and the
/// tonic's letter (the field has no accidental: the sharps and flats say it).
///
/// A major key's tonic goes round the circle of fifths F C G D A E B as the
/// sharps rise from -1 (C at 0, G at 1); a minor key is the relative minor of
/// the major key 3 sharps higher (A minor, no sharps, shares its signature
/// with C major and the key 3 sharps up is A major), so its tonic is that
/// key's.
fn key_signature(sharps: i8, minor: bool) -> Option<SetKeySignature> {
    const CIRCLE: [Note; 7] = [
        Note::F,
        Note::C,
        Note::G,
        Note::D,
        Note::A,
        Note::E,
        Note::B,
    ];
    let sharps_flats = KeySharpsFlats::new(sharps)?;
    let major = i16::from(sharps) + if minor { 3 } else { 0 };
    Some(SetKeySignature {
        sharps_flats: Some(sharps_flats),
        tonic: Some(MaybeReserved::Value(
            CIRCLE[(major + 1).rem_euclid(7) as usize],
        )),
    })
}

/// The text of an SMF text event as message text, or why it has none.
///
/// Message text is NFC-normalized UTF-8 with no Byte Order Mark (M2-104
/// section 1.8): a leading BOM goes and the rest is
/// composed to NFC, which changes how the text is spelled, never what it says.
fn message_text(bytes: &[u8]) -> core::result::Result<String, Reason> {
    if bytes.is_empty() {
        return Err(Reason::EmptyText);
    }
    let text = core::str::from_utf8(bytes).map_err(|_| Reason::TextNotUtf8)?;
    Ok(text
        .strip_prefix('\u{FEFF}')
        .unwrap_or(text)
        .nfc()
        .collect())
}

/// A text as its Flex packets, or why it has none.
fn text(
    message: fn(BoundedText<0, { flex::TEXT_MAX_LEN }>) -> MetadataText,
    bytes: &[u8],
) -> core::result::Result<Vec<Ump>, Reason> {
    let text = message_text(bytes)?
        .parse::<BoundedText<0, { flex::TEXT_MAX_LEN }>>()
        .map_err(|e| Reason::Text(e.into()))?;
    let packets = message(text).packets(Group::MIN, flex::Address::Group);
    Ok(packets.collect())
}

/// What one of a track's [`meta::Opening`]s becomes: its clip events, or the reason it
/// has none.
fn convert_opening(
    track: usize,
    opening: &meta::Opening,
) -> core::result::Result<Vec<Ump>, Reason> {
    match opening {
        // SMF 1.0 section 3.3: in a format 0 track, or the first track of a
        // format 1 file, the name is the sequence's, otherwise the track's. The
        // sequence is the Composition (Song) Name of Appendix B.
        meta::Opening::SequenceTrackName(name) if track == 0 => {
            text(MetadataText::CompositionName, name)
        }
        meta::Opening::SequenceTrackName(_) => Err(Reason::TrackName),
        meta::Opening::CopyrightNotice(notice) => text(MetadataText::CopyrightNotice, notice),
        meta::Opening::SmpteOffset(_) => Err(Reason::ReplacementUndefined),
        meta::Opening::SequenceNumber(_) => Err(Reason::NoReplacement),
    }
}

/// Places at tick 0 what `event`, one a file is read as having, becomes.
fn place_default(placed: &mut Vec<(Tick, Rank, Ump)>, event: meta::Event) {
    let (rank, umps) = convert(&Event::Meta(event)).expect("a default has a clip event");
    placed.extend(umps.into_iter().map(|ump| (Tick::new(0), rank, ump)));
}

/// What one SMF event becomes: its clip events (in order) and where among its
/// tick's they go, or the reason it has none.
fn convert(event: &Event) -> core::result::Result<(Rank, Vec<Ump>), Reason> {
    let other = |events| Ok((Rank::Other, events));
    match event {
        // A MIDI 1.0 channel message on the first Group.
        Event::Midi { channel, message } => other(vec![super::channel_packet(*channel, *message)]),
        // A divided message's first packet is not one complete message.
        Event::SysEx(sysex::Event::FirstPacket(_)) => Err(Reason::SysExNotComplete),
        Event::SysEx(sysex::Event::Complete(body)) => {
            let payload = sysex7::Payload::from(&body[..]);
            if is_property_exchange(payload) {
                return Err(Reason::PropertyExchange);
            }
            other(sysex7::Packets::from_payload(Group::MIN, payload).collect())
        }
        Event::SysEx(sysex::Event::Escape(_)) => Err(Reason::NoReplacement),
        Event::Meta(meta) => match meta {
            meta::Event::SetTempo(crate::smf::meta::SetTempo {
                microseconds_per_quarter_note,
                ..
            }) => tempo(*microseconds_per_quarter_note)
                .map(|ump| (Rank::Tempo, vec![ump]))
                .ok_or(Reason::ZeroTempo),
            meta::Event::TimeSignature(crate::smf::meta::TimeSignature {
                numerator,
                denominator_power,
                midi_clocks_per_metronome_click,
                thirty_second_notes_per_midi_quarter_note,
                ..
            }) => {
                if *denominator_power == 0 {
                    return Err(Reason::WholeNoteDenominator);
                }
                let numerator = NonZeroU8::new(*numerator).ok_or(Reason::ZeroNumerator)?;
                Ok((
                    Rank::Signature,
                    signature(
                        numerator,
                        *denominator_power,
                        *thirty_second_notes_per_midi_quarter_note,
                        *midi_clocks_per_metronome_click,
                    )
                    .to_vec(),
                ))
            }
            meta::Event::KeySignature(crate::smf::meta::KeySignature {
                sharps_flats,
                minor,
                ..
            }) => {
                let key =
                    key_signature(*sharps_flats, *minor).ok_or(Reason::KeySignatureOutOfRange)?;
                other(vec![flex(Setup::SetKeySignature(
                    flex::Address::Group,
                    key,
                ))])
            }
            meta::Event::Text(crate::smf::meta::TextEvent {
                text_type: kind,
                bytes,
            }) => {
                let kind = match kind {
                    // Any text is what the Unknown Metadata Text message is
                    // for (M2-104 Table 16, bank 1 status 0).
                    TextType::Text => MetadataText::UnknownMetadataTextEvent,
                    // The rest have no successor. A lyric is read with the
                    // lyrics around it (see `Source`), so it is not here.
                    _ => return Err(Reason::NoReplacement),
                };
                other(text(kind, bytes)?)
            }
            meta::Event::Malformed(_) => Err(Reason::MalformedMeta),
            meta::Event::MidiChannelPrefix(crate::smf::meta::MidiChannelPrefix { .. }) => {
                Err(Reason::Addressing)
            }
            meta::Event::SequencerSpecific(crate::smf::meta::SequencerSpecific { .. }) => {
                Err(Reason::NoReplacement)
            }
            meta::Event::Unknown(crate::smf::meta::Unknown {
                event_type: kind, ..
            }) => Err(match kind.get() {
                0x21 => Reason::Addressing,
                _ => Reason::NoReplacement,
            }),
        },
    }
}

/// What an event of the SMF converts from: the event, or for a lyric the
/// clip events read with the lyrics around it.
enum Source {
    Event,
    Lyric(core::result::Result<Vec<Ump>, Reason>, Vec<LyricChange>),
}

impl Smf {
    /// Converts this file to a MIDI 2.0 Clip File.
    ///
    /// It works for a format 0 or 1 file that counts in beats. Notes and System Exclusive become
    /// UMP packets. Meta events become the Flex Data messages M2-116 Appendix B names. What has no
    /// counterpart is in [`Output::dropped`].
    ///
    /// # Errors
    ///
    /// - [`Error::Format2`] for a format 2 file, which has no one timeline.
    /// - [`Error::Smpte`] for a file that counts video frames.
    /// - [`Error::Clip`] if the clip cannot be made.
    ///
    /// # Mapping
    ///
    /// Each row is from M2-116 section 3.3 and Appendix B, with fields from M2-104 section 7.5.
    ///
    /// | file | clip |
    /// |---|---|
    /// | channel message | the same [`Message::Midi1ChannelVoice`] packet, first Group |
    /// | Set Tempo `FF 51`, microseconds per quarter | Flex Set Tempo, `us * 100` (10 ns units) |
    /// | Time Signature `FF 58` | Flex Set Time Signature (numerator, denominator power, 32nds per quarter), then Flex Set Metronome (clocks per click; the bar one accent part, no subdivisions) |
    /// | Key Signature `FF 59` | Flex Set Key Signature: sharps or flats and the tonic's letter, by the circle of fifths (a minor key's from the major key 3 sharps up) |
    /// | Copyright `FF 02` | Flex Copyright Notice |
    /// | Lyric `FF 05` | Flex Lyrics, a syllable each; see below |
    /// | name of the song (`FF 03` of format 0, or of format 1's first track) | Flex Composition Name |
    /// | Text `FF 01` | Flex Unknown Metadata Text |
    /// | whole `F0` System Exclusive | SysEx7 packets |
    /// | ticks per quarter | the DCTPQ; ticks carry over |
    /// | End of Track | End of Clip, at the longest track's end |
    ///
    /// Long texts are split over packets by [`tutti_ump::flex::MetadataText::packets`]. [`Reason`]
    /// lists what is left behind.
    ///
    /// Format 1's tracks are merged by tick, ties in track order then each track's own, as
    /// [`events`](Sequence::events) does. The [header](Clip::configuration_header) is empty, since
    /// the music carries the tempo (M2-116 section 7.1.1).
    ///
    /// # Tempo and time signature
    ///
    /// A clip states both at tick 0 (M2-116 sections 7.1.1 and 7.1.2): tempo first, then time
    /// signature with its Set Metronome, then the rest.
    ///
    /// A file without a tempo at tick 0 gets 120 beats per minute. One without a time signature
    /// gets 4/4, with 24 clocks per click and eight 32nds per quarter (SMF 1.0 section 3.3). This
    /// is decided after moves, so a tempo that moves to tick 0 counts.
    ///
    /// A tempo must sit on a 1/24 quarter note and a time signature on a bar line (M2-104 sections
    /// 7.5.3 and 7.5.4; M2-116 sections 6.1.1, 6.1.2 and 7.1). One off its grid moves to the
    /// nearest position, later on a tie, and no further than the last position before the clip's
    /// end. It is listed in [`Output::moved`].
    ///
    /// Bars count from the previous time signature, as moved, and the first from tick 0 in 4/4. A
    /// time signature never moves before the previous one. If the division does not make every
    /// position a whole tick, the grid is those that are.
    ///
    /// A moved event can cross a note by less than one grid step. Notes keep their ticks and order.
    ///
    /// When two of a kind land on one position, the later wins. The earlier is in
    /// [`Output::dropped`] as [`Reason::Replaced`], and a time signature that replaces another
    /// counts its bars from the one before.
    ///
    /// # Lyrics
    ///
    /// A lyric is read by RP-017 (SMF Lyric Meta Event) and RP-026 (language and display
    /// extensions). It is written as Lyric Data, one syllable a message (M2-104 section 7.5.10).
    ///
    /// | lyric text in the file | clip |
    /// |---|---|
    /// | a syllable | a Lyric message at its tick (RP-017 section 1) |
    /// | a space at its end | the word ends; without one it goes on (section 2) |
    /// | punctuation, hyphens, `/` | text (sections 3 and 6) |
    /// | carriage return, `\r` | end of line, on the syllable before (section 4) |
    /// | line feed, `\n` | carriage return and line feed: end of paragraph (section 5) |
    /// | nothing | the syllable sung on (section 7); a word end before follows it (M2-104 section 7.5.10.1) |
    /// | `\t` | a tab (RP-026 section 3) |
    /// | `\\` `\[` `\]` `\{` `\}` | the character (section 3) |
    /// | `[..]` | Ruby Data, a reading guide above text (section 4; M2-104 section 7.5.12) |
    /// | `{@LATIN}`, or no tag | Windows code page 1252, written as UTF-8 (section 5) |
    /// | a byte order mark | UTF-8 or UTF-16, written as UTF-8 (section 5) |
    /// | `{@JP}` | Shift-JIS, written as UTF-8 (section 5) |
    /// | any other character set | ignored until a defined one (section 5) |
    /// | `{#Title=..}` | Flex Composition Name |
    /// | `{#Composer=..}` | Flex Composer Name |
    /// | `{#Lyrics=..}` | Flex Lyricist Name |
    /// | `{#Artist=..}` | Flex Primary Performer Name |
    /// | `{#}` | ends the tag before it |
    ///
    /// The character set, an open tag and the syllable a break refers to carry from one event to
    /// the next, over tracks. An event of several words becomes a message per word, all at its
    /// tick.
    ///
    /// A Ruby part annotates the text before it in its event, after that event's lyrics. With no
    /// text before it, it annotates the event before, at that event's tick. The last of them ends a
    /// word, line or paragraph where the lyric does.
    ///
    /// Spaces around a song information text are not part of it. A tag ends at `}`, the next `{#`
    /// or the end of the file. A lyric the clip holds differently is in [`Output::altered`].
    ///
    /// # Examples
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::Tick;
    /// use tutti_midi_file::Smf;
    /// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// use tutti_midi_file::smf::track::Track;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi1::channel_voice::NoteNumber;
    ///
    /// let track = Track::new().note(
    ///     Tick::new(0),
    ///     Tick::new(480),
    ///     MidiChannel::MIN,
    ///     NoteNumber::new(60).unwrap(),
    ///     U7::new(100).unwrap(),
    /// );
    /// let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// let converted = file.to_clip()?;
    /// assert!(converted.dropped.is_empty());
    /// assert_eq!(converted.clip.dctpq().get(), 480);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use = "the Converted's `dropped` lists the events the clip lacks"]
    pub fn to_clip(&self) -> Result<Output, Error> {
        let file = self;
        let Some(sequence) = file
            .sequences()
            .next()
            .filter(|_| file.kind.shares_timeline())
        else {
            return Err(Error::Format2);
        };
        let Time::Metrical(metrical) = sequence.time() else {
            return Err(Error::Smpte);
        };
        let tpq = TicksPerQuarterNote::from(metrical.ticks_per_quarter_note());
        // Track order, then the track's own: the stable sort by tick keeps it.
        let mut all: Vec<(Tick, usize, &Event)> = file
            .tracks()
            .iter()
            .enumerate()
            .flat_map(|(i, t)| {
                t.events()
                    .iter()
                    .map(move |(tick, event)| (*tick, i, event))
            })
            .collect();
        all.sort_by_key(|&(tick, ..)| tick);

        let end = file
            .tracks()
            .iter()
            .map(|t| t.end_of_track())
            .max()
            .unwrap_or_default();
        let tempo_step = whole_tick_step(u64::from(tpq.get()), 24);

        // Where each event lands: tempos and time signatures on their grids,
        // in order. A bar grid starts at the last time signature's position
        // (4/4 from tick 0 until one), and a position never precedes it, so
        // the positions do not decrease. An event that lands where the last
        // of its kind did replaces it.
        struct Landing<'a> {
            track: usize,
            from: Tick,
            to: Tick,
            event: &'a Event,
            superseded: bool,
        }
        let mut landings: Vec<Landing<'_>> = Vec::with_capacity(all.len());
        // The bar grids of the signatures that stand, the last being current.
        let four_four = (0, bar_step(tpq, 4, 2));
        let mut grids = vec![four_four];
        let (mut last_tempo, mut last_signature) = (None::<usize>, None::<usize>);
        for (from, track, event) in all {
            // A zero tempo is no tempo (a Flex field of 0 is none, M2-104
            // section 7.5.3): it is dropped and replaces no other.
            let is_tempo = has_tempo(event);
            let bar = match event {
                Event::Meta(meta::Event::TimeSignature(crate::smf::meta::TimeSignature {
                    numerator,
                    denominator_power,
                    ..
                })) if has_bar_grid(*numerator, *denominator_power) => {
                    Some(bar_step(tpq, *numerator, *denominator_power))
                }
                _ => None,
            };
            let snapped = |grid: (u64, u64)| Tick::new(snap(from.get(), grid.0, grid.1, end.get()));
            let mut to = from;
            if is_tempo {
                to = snapped((0, tempo_step));
                if let Some(earlier) = last_tempo.filter(|&i| landings[i].to == to) {
                    landings[earlier].superseded = true;
                }
                last_tempo = Some(landings.len());
            } else if let Some(step) = bar {
                let current = grids.last().copied().unwrap_or(four_four);
                to = snapped(current);
                if let Some(earlier) = last_signature.filter(|&i| landings[i].to == to) {
                    // The earlier signature is replaced, so the later one
                    // counts its bars from the signature before it.
                    landings[earlier].superseded = true;
                    grids.pop();
                    to = snapped(grids.last().copied().unwrap_or(four_four));
                }
                last_signature = Some(landings.len());
                grids.push((to.get(), step));
            }
            landings.push(Landing {
                track,
                from,
                to,
                event,
                superseded: false,
            });
        }

        // The defaults a SMF reader assumes, unless an event lands at tick 0.
        let live_at_start = |wanted: fn(&meta::Event) -> bool| {
            landings.iter().any(|l| {
                l.to == Tick::new(0)
                    && !l.superseded
                    && matches!(l.event, Event::Meta(m) if wanted(m))
            })
        };
        let mut placed: Vec<(Tick, Rank, Ump)> = Vec::new();
        if !live_at_start(
            |m| matches!(m, meta::Event::SetTempo(crate::smf::meta::SetTempo { microseconds_per_quarter_note, .. }) if microseconds_per_quarter_note.bpm().is_some()),
        ) {
            place_default(&mut placed, default_tempo());
        }
        if !live_at_start(|m| {
            matches!(
                m,
                meta::Event::TimeSignature(crate::smf::meta::TimeSignature { .. })
            )
        }) {
            place_default(&mut placed, default_time_signature());
        }
        let mut lyrics = Lyrics::default();
        for (index, landing) in landings.iter().enumerate() {
            if let Event::Meta(meta::Event::Text(crate::smf::meta::TextEvent {
                text_type: TextType::Lyric,
                bytes,
            })) = landing.event
            {
                lyrics.push(index, bytes);
            }
        }
        let mut sources: Vec<Source> = landings.iter().map(|_| Source::Event).collect();
        for (index, events, changes) in lyrics.into_events() {
            sources[index] = Source::Lyric(events, changes);
        }
        let mut dropped = Vec::new();
        let mut moved = Vec::new();
        let mut altered = Vec::new();
        // The fields that open each track are at tick 0, ahead of its events.
        for (track, track_openings) in file.openings().into_iter().enumerate() {
            for opening in track_openings {
                match convert_opening(track, &opening) {
                    Ok(events) => {
                        placed.extend(events.into_iter().map(|e| (Tick::new(0), Rank::Other, e)))
                    }
                    Err(reason) => dropped.push(Dropped {
                        track,
                        tick: Tick::new(0),
                        part: Part::Opening(opening),
                        reason,
                    }),
                }
            }
        }
        for (
            Landing {
                track,
                from,
                to,
                event,
                superseded,
            },
            source,
        ) in landings.into_iter().zip(sources)
        {
            let mut changes = Vec::new();
            let converted = if superseded {
                Err(Reason::Replaced)
            } else {
                match source {
                    Source::Event => convert(event),
                    Source::Lyric(events, made) => {
                        changes = made;
                        events.map(|events| (Rank::Other, events))
                    }
                }
            };
            match converted {
                Ok((rank, events)) => {
                    if to != from {
                        moved.push(Moved {
                            track,
                            from,
                            moved_to: to,
                            event: event.clone(),
                        });
                    }
                    altered.extend(changes.into_iter().map(|change| Changed {
                        track,
                        tick: from,
                        event: event.clone(),
                        change,
                    }));
                    // Only tick 0 is ordered by rank; a later tempo is where it was.
                    let rank = if to == Tick::new(0) {
                        rank
                    } else {
                        Rank::Other
                    };
                    placed.extend(events.into_iter().map(|e| (to, rank, e)));
                }
                Err(reason) => dropped.push(Dropped {
                    track,
                    tick: from,
                    part: Part::Event(event.clone()),
                    reason,
                }),
            }
        }
        // The fields of a track are dropped before its events, so they sort
        // into the documented order (by tick, then track, then the track's own).
        dropped.sort_by_key(|d| (d.tick, d.track));
        // Stable: within a tick and rank, the merge order.
        placed.sort_by_key(|&(tick, rank, _)| (tick, rank));

        let sequence = crate::clip::SequenceData::from_read(
            placed.into_iter().map(|(tick, _, e)| (tick, e)).collect(),
            end,
        );
        // The sequence is ordered, holds packets only and the header is empty,
        // so the one rule it can break is the writer's size.
        let clip = Clip::new(tpq, ConfigurationHeader::new(), sequence).map_err(Error::Clip)?;
        Ok(Output {
            clip,
            dropped,
            moved,
            altered,
        })
    }
}

#[cfg(test)]
mod tests;
