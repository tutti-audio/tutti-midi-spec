//! Converting a Standard MIDI File to a MIDI 2.0 Clip File: see [`Smf::to_clip`].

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

/// Why a file cannot be converted to a Clip File ([`Smf::to_clip`]).
///
/// M2-116 section 3.3 and SMF 1.0 section 3 give the two sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The converted clip cannot be built: for example a gap between events is
    /// so long that it would need more padding messages than the writer
    /// supports ([`crate::clip::BuildError::TooLarge`]).
    #[error(transparent)]
    Clip(#[from] crate::clip::BuildError),
    /// The file's ticks are fractions of a second ([`Division::Smpte`]), but a
    /// Clip File counts ticks per quarter note (the DCTPQ of M2-116).
    #[error("a file in SMPTE time has no ticks per quarter note to make a clip of")]
    Smpte,
    /// The file has independent sequences (format 2 or above), but a Clip File
    /// has one timeline.
    #[error("a file of independent sequences has no one timeline to make a clip of")]
    Format2,
}

/// Why an SMF event is not in the converted clip.
///
/// M2-116 section 3.3, Messages Replace the Former Meta Events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reason {
    /// No UMP message replaces it (M2-116 Appendix B lists none): Sequence
    /// Number, Marker, Cue Point, Instrument, Program and Device Name,
    /// Sequencer Specific, any other meta event, and an `F7` escape.
    NoReplacement,
    /// SMPTE Offset. M2-116 Appendix B names an SMPTE Offset message as its
    /// successor, defined in M2-104, but M2-104 v1.1.2 defines no such
    /// message, so there is nothing to write it as yet.
    ReplacementUndefined,
    /// Channel Prefix and MIDI Port Prefix. They address the meta events
    /// that follow to a channel or port, which the UMP does in the packet: a
    /// Flex Data message carries its own address and a group names the port.
    /// This conversion addresses every meta message to the whole group, so
    /// the prefix has nothing left to say.
    Addressing,
    /// The name of a track that is not the sequence's: a clip has no tracks
    /// to name (SMF 1.0 section 3.3: only the first track of a format 1 file
    /// names the sequence).
    TrackName,
    /// A text that is not UTF-8. Flex Data text is UTF-8 (M2-104 sections
    /// 1.8 and 7.5.9) and the SMF text is in no declared encoding, so it
    /// cannot be carried as it is.
    TextNotUtf8,
    /// A text or lyric syllable Flex Data cannot carry: one with a NUL, which
    /// is its padding, or one past the 384 bytes of a message.
    Text(SyllableError),
    /// A lyric that is only breaks, or empty (a melisma, RP-017 section 7),
    /// with no syllable before it to end or to go on.
    LyricWithoutSyllable,
    /// A lyric with bytes that are no character of the character code set in
    /// effect (RP-026 section 5).
    LyricNotInCharacterSet,
    /// A lyric in Shift-JIS (`{@JP}`, RP-026 section 5), which is not read.
    CharacterSetNotRead,
    /// A lyric in a character code set RP-026 does not define: such lyrics are
    /// ignored until a defined set (section 5).
    UndefinedCharacterSet,
    /// A lyric whose song information tag names no item RP-026 section 5
    /// lists.
    UndefinedSongItem,
    /// A Key Signature past 7 sharps or flats, which the Flex message does
    /// not hold.
    KeySignatureOutOfRange,
    /// A Time Signature with a denominator power of 0 (a whole note): the
    /// Flex field reads 0 as non-standard (M2-104 section 7.5.4).
    WholeNoteDenominator,
    /// A Time Signature with a numerator of 0, a bar of no beats: the Flex
    /// field holds a value from 1 to 256 (M2-104 section 7.5.4).
    ZeroNumerator,
    /// A System Exclusive event that is not one complete message from `F0` to
    /// `F7`: the first packet of a divided message (its `F0` part has no `F7`).
    /// SysEx7 carries only the complete one.
    SysExNotComplete,
    /// A MIDI-CI Property Exchange message (Universal System Exclusive
    /// `7E`, sub-ID#1 `0D`, sub-ID#2 `30` to `3F`, M2-101 section 8):
    /// Property Data for PE Resources is not included in a Clip File
    /// (M2-116 section 6.4), and the sequence data holds no Property Exchange
    /// message (7.2).
    PropertyExchange,
    /// A Set Tempo or Time Signature that a later one of its kind replaced:
    /// a clip holds one of each at a position, and the later event wins
    /// where both land on one (see [`Smf::to_clip`]).
    Replaced,
    /// A meta event of a typed kind whose data the kind does not define
    /// ([`meta::Event::Malformed`]): its value cannot be read.
    MalformedMeta,
    /// A Set Tempo of zero microseconds per quarter note: no valid tempo, and a
    /// Flex Set Tempo field of 0 is none either (M2-104 section 7.5.3). It
    /// is not the file's first tempo, and the clip's default 120 BPM stands
    /// where nothing else sets one.
    ZeroTempo,
    /// A text event with no bytes, other than a lyric: SMF gives it no
    /// meaning. (An empty lyric is a melisma, RP-017 section 7.)
    EmptyText,
}

/// Something dropped from a track: an [`Event`], or one of the track's starting
/// metadata items ([`meta::Opening`]).
///
/// SMF 1.0 section 3.3 (meta events) and section 3.2 (SysEx).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Part {
    /// An event of the track.
    Event(Event),
    /// A field of the track, at tick 0.
    Opening(meta::Opening),
}

/// An SMF event or track field that is not in the clip: where it was (`track`,
/// `tick`), what it was (`part`) and why it was left out (`reason`).
///
/// M2-116 section 3.3.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dropped {
    /// The track the part was in.
    pub track: usize,
    /// Where it was.
    pub tick: Tick,
    /// What was left out.
    pub part: Part,
    /// Why it was left out.
    pub reason: Reason,
}

/// How what the clip has of a lyric differs from its text in the file
/// ([`Changed`]).
///
/// RP-026 sections 3 to 5. A command code, a Ruby part, a tag or a break moved
/// to the syllable it ends is the text read as it is defined, and is not
/// listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LyricChange {
    /// Bytes with no character code set tag that are also UTF-8 were read as
    /// ANSI, the set RP-026 section 5 gives such a file. A file meant as UTF-8
    /// says so with a byte order mark.
    Utf8ReadAsAnsi,
    /// Part of the event is in a character code set RP-026 does not define,
    /// and the rest is in the clip.
    UndefinedCharacterSetLeftOut,
    /// A song information tag of the event names no item RP-026 lists, or its
    /// text is one a message cannot carry; the rest is in the clip.
    SongItemLeftOut,
    /// The event's text belongs to a song information tag that an earlier
    /// event opened and did not close: it is in that tag's message, not in a
    /// Lyric.
    SongItemContinued,
}

/// A lyric the clip does not have as the file spells it, with where it was and
/// what differs.
///
/// M2-116 section 3.3.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Changed {
    /// The track the event was in.
    pub track: usize,
    /// Where it was.
    pub tick: Tick,
    /// The event.
    pub event: Event,
    /// How the clip's text differs.
    pub change: LyricChange,
}

/// A Set Tempo or Time Signature that was shifted onto the grid a Clip File
/// requires (M2-104 sections 7.5.3 and 7.5.4: a Set Tempo on a
/// 1/24-quarter-note position, a Set Time Signature on a bar line).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Moved {
    /// The track the event was in.
    pub track: usize,
    /// Where the SMF had it.
    pub from: Tick,
    /// Where the clip has it.
    pub moved_to: Tick,
    /// The event.
    pub event: Event,
}

/// The result of [`Smf::to_clip`]: the clip, and a report of everything that
/// did not convert exactly.
///
/// `dropped` lists each event the clip lacks, in the order the clip's sequence
/// would have had them (by tick, then track, then the track's own order).
/// `moved` lists the tempo and time signature events shifted to a valid
/// position, and `altered` the lyrics with a [`LyricChange`]. Check them if exact
/// conversion matters to you, for example to refuse a file that loses
/// something you care about.
///
/// M2-116 section 3.3, Messages Replace the Former Meta Events.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "`dropped` lists the events the clip lacks"]
#[non_exhaustive]
pub struct Output {
    /// The Clip File.
    pub clip: Clip,
    /// The events with no UMP equivalent.
    pub dropped: Vec<Dropped>,
    /// The tempo and time signature events that were off their grid and sit
    /// on the nearest grid position in the clip, in the order of `from`. An
    /// event that took the position of an earlier one of its kind is in
    /// `dropped` as [`Reason::Replaced`] instead.
    pub moved: Vec<Moved>,
    /// The lyrics the clip has only part of, or reads other than by a tag of
    /// the file, by event and change, in the order of `tick`
    /// ([`LyricChange`]).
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
    /// It works for a format 0 or 1 file whose division is ticks per quarter
    /// note. Channel and System Exclusive messages become UMP packets, and
    /// meta events become the Flex Data messages that M2-116 Appendix B
    /// assigns to them. Anything with no UMP equivalent is returned in
    /// [`Output::dropped`] instead of being lost silently.
    ///
    /// # Mapping
    ///
    /// Each row is from M2-116 section 3.3 and Appendix B (fields from M2-104
    /// section 7.5):
    ///
    /// | SMF | clip |
    /// |---|---|
    /// | channel message | the same [`Message::Midi1ChannelVoice`] packet, the first Group |
    /// | Set Tempo `FF 51`, us per quarter | Flex Set Tempo, `us * 100` (10 ns units per quarter) |
    /// | Time Signature `FF 58` | Flex Set Time Signature (numerator, denominator power, 32nds per quarter) then Flex Set Metronome (clocks per click; the bar undivided, its one accent part the numerator; no subdivisions) |
    /// | Key Signature `FF 59` | Flex Set Key Signature: the sharps or flats, and the tonic's letter from the circle of fifths (a minor key's from the major key 3 sharps up) |
    /// | Copyright `FF 02` | Flex Copyright Notice |
    /// | Lyric `FF 05` | Flex Lyrics, a syllable a message; Ruby parts as Flex Ruby; song information as Flex metadata text (below) |
    /// | Track Name `FF 03` of format 0, or the first track of format 1 | Flex Composition Name (SMF 1.0 section 3.3: it names the sequence) |
    /// | Text `FF 01` | Flex Unknown Metadata Text |
    /// | `F0` System Exclusive, complete and 7-bit | SysEx7 packets |
    /// | divisions per quarter | the DCTPQ, and ticks carry over |
    /// | End of Track | End of Clip, at the longest track's end |
    ///
    /// Texts are split over Flex packets by [`tutti_ump::flex::MetadataText::packets`].
    /// Nothing else is converted: [`Reason`] lists what has no successor.
    ///
    /// Format 1's tracks are merged into the clip's one sequence by tick, with
    /// ties in track order and then the track's own order, as
    /// [`events`](Sequence::events) does. The [header](Clip::configuration_header) is empty,
    /// because the sequence data carries the tempo (M2-116 section 7.1.1).
    ///
    /// # Tempo and time signature
    ///
    /// A clip states its tempo and time signature at tick 0 (M2-116 sections
    /// 7.1.1 and 7.1.2): the Set Tempo messages come first, then the Set Time
    /// Signature messages, each with its Set Metronome, then the rest. If the
    /// file has no Set Tempo at tick 0 the clip gets 120 beats per minute, and
    /// if it has no Time Signature the clip gets 4/4 with 24 clocks per click
    /// and eight 32nds per quarter (SMF 1.0 section 3.3), so the clip says
    /// what an SMF reader assumed. Whether tick 0 has one is decided after the
    /// events are placed, so a tempo that moves to tick 0 is the clip's first
    /// and no default is added.
    ///
    /// A later tempo or time signature stays on its own tick when that tick is
    /// on the clip's grid. A Set Tempo must sit on a 1/24-quarter-note
    /// position and a Set Time Signature on a bar boundary (M2-104 sections
    /// 7.5.3 and 7.5.4, required in a file; M2-116 sections 6.1.1, 6.1.2 and
    /// 7.1). An event off its grid moves to the nearest position (a tie goes
    /// later; the last position at or before the clip's end if the nearest is
    /// past it) and is listed in [`Output::moved`]. A bar is counted from
    /// the previous Time Signature (as moved), the first from tick 0 in 4/4,
    /// and a Time Signature never moves before it. When the division does not
    /// make every 1/24 quarter or every bar line a whole tick, the grid is
    /// the positions that are.
    ///
    /// A moved event can end up on the other side of a note than it was in the
    /// file, by less than the grid step. The notes keep their own ticks and
    /// their order among themselves.
    ///
    /// A clip holds one Set Tempo and one Set Time Signature at a position.
    /// When a tempo (or a Time Signature) lands on the position of the
    /// previous one of its kind, whether both moved there or both were at that
    /// tick, the later one wins and the earlier is in [`Output::dropped`]
    /// as [`Reason::Replaced`]. A Time Signature that replaces another
    /// counts its bars from the signature before the replaced one.
    ///
    /// # Lyrics
    ///
    /// A lyric is read as RP-017 (SMF Lyric Meta Event Definition) and RP-026
    /// (SMF Language and Display Extensions) define it, and written as Lyric
    /// Data, one syllable per message (M2-104 section 7.5.10).
    ///
    /// | SMF lyric text | clip |
    /// |---|---|
    /// | a syllable | a Lyric message at its tick (RP-017 section 1) |
    /// | a space at its end | the space: the word ends (section 2); without one the word goes on |
    /// | punctuation, hyphens, `/` | text (sections 3 and 6) |
    /// | carriage return, `\r` | the end of the line, on the syllable before (section 4) |
    /// | line feed, `\n` | a carriage return and line feed, the end of the paragraph (section 5) |
    /// | no characters | a melisma (section 7); a word end the syllable before had follows it (M2-104 section 7.5.10.1) |
    /// | `\t` | a tab (RP-026 section 3) |
    /// | `\\` `\[` `\]` `\{` `\}` | the character (section 3) |
    /// | `[..]` | Ruby Data (section 4; M2-104 section 7.5.12) |
    /// | `{@LATIN}`, no tag | Windows code page 1252, written as UTF-8 (section 5) |
    /// | a byte order mark | UTF-8 or UTF-16, written as UTF-8 (section 5) |
    /// | `{@JP}` | not read: [`Reason::CharacterSetNotRead`] |
    /// | any other code set | ignored until a defined one (section 5) |
    /// | `{#Title=..}` | Flex Composition Name |
    /// | `{#Composer=..}` | Flex Composer Name |
    /// | `{#Lyrics=..}` | Flex Lyricist Name |
    /// | `{#Artist=..}` | Flex Primary Performer Name |
    /// | `{#}` | ends the tag before it |
    ///
    /// Lyrics are read in the order of the merged sequence: the character code
    /// set, an open tag and the syllable a break or melisma refers to carry
    /// from one event to the next, over tracks. An event of several words
    /// becomes one message per word, all at its tick.
    ///
    /// A Ruby part annotates the text before it in its event, and its messages
    /// follow that event's lyrics. With no text before it, it annotates the
    /// event before, and its messages are at that event's tick. The last of
    /// them ends a word, line or paragraph where the lyric does.
    ///
    /// The spaces around a song information text are not part of it. A tag ends
    /// at its `}`, at the next `{#`, or with the file.
    ///
    /// What is not in the clip is in [`Output::dropped`], and an event the clip
    /// has only part of, or reads other than by its tags, is in
    /// [`Output::altered`] ([`LyricChange`]).
    ///
    /// # Errors
    ///
    /// - [`Error::Format2`] for a format 2 file, whose sequences are
    ///   independent and have no one timeline.
    /// - [`Error::Smpte`] for a file whose division is SMPTE time.
    /// - [`Error::Clip`] if the writer cannot hold the resulting clip.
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
