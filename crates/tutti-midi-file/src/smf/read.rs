//! What reading or building a Standard MIDI File refused ([`ReadError`],
//! [`ParseError`], [`BuildError`]) and what a read corrected ([`Change`],
//! [`Placement`]).

// The reader: SMF bytes into `SmfParts`.
//
// # Shape
//
// Every rule is a function over `&mut &[u8]` that reads its field from the
// front, gives a [`ParseError`] when it cannot, and is composed with `?` in the
// specification's order; a choice is a `match` on the byte that decides it.
// Two passes, in this order:
//
// 1. **Framing** ([`chunk`], [`smf`]): the header chunk, then chunks of
//    `type, length, body` until the input ends. A chunk cut off anywhere is
//    [`ParseError::ChunkTruncated`]; an unknown chunk type is skipped (SMF 1.0 section
//    2: a program expects alien chunks and treats them as absent).
// 2. **Tracks** ([`track`]): each `MTrk` body into events.
//
// # Running status is a value
//
// [`event`] takes the running status and returns the next one beside the
// event, and [`track`] threads it from one to the next. Nothing hides the status
// in the input type, so one event is a function of its bytes and the status
// before it. SMF 1.0 section 3 (Track Chunks): a channel event may omit its
// status byte when it equals the previous event's, and a sysex or meta event
// cancels the running status. Real-time and system-common statuses are not in
// a file at all (section 3.4: `F1` to `F6` and `F8` to `FE` are undefined
// there), so they are refused.
//
// # What decodes a message
//
// The rules here frame the file; a channel message is `tutti-ump`'s: its
// data-byte count is `tutti_midi1::channel_voice::Message::data_len` and the status and data bytes become
// a message through `parse_exact`, the one-message decode. Track
// bytes are never fed to `tutti_midi1::data_format::Parser::feed` as a stream: in a file the delta
// bytes would read as running-status data and `FF` (meta) as a real-time
// Reset, so the streaming parser is wrong for file framing.
//
// # What this reads strictly
//
// A chunk that runs past the end, fewer tracks than the header declares
// ([`ParseError::TracksTruncated`]); more tracks than declared, a format 0 file without
// exactly one track, a second header chunk, a data byte with its top bit set,
// a running status with none active, a variable-length quantity over four
// bytes, an event cut off inside its chunk, a zero division, and an SMPTE
// division with a frame rate of none of the four or no resolution
// ([`ParseError`]). A track with no End of Track ends at its last event, and an End of Track that is
// not the track's last event is refused (SMF 1.0 section 3.3: it is the last
// event in the track).

use alloc::boxed::Box;
use alloc::vec::Vec;

use tutti_midi1::Message;
use tutti_midi1::MidiChannel;
use tutti_midi1::sysex::ManufacturerId;

use tutti_midi1::data_format::parse_exact;

pub use super::error::{BuildError, ReadError};
pub use super::fault::ParseError;
use super::gm_lite;
pub use super::opening::{Change, Placement};
use super::{ESCAPE_STATUS, META_STATUS, MetaType, RunningStatus, SYSEX_STATUS, SmfParts, Source};
use crate::smf::header::Division;
use crate::smf::meta::{MicrosecondsPerQuarterNote, SmpteOffset, TextType};
use crate::smf::track::{Event, Track};
use crate::smf::{DividedSysex, SysexRole, split_extra};
use crate::smf::{Kind, OpeningFields, Tick, meta, sysex};

type ReadResult<T> = core::result::Result<T, ParseError>;

// ---- primitives ------------------------------------------------------------

/// The next byte of an event.
fn byte(input: &mut &[u8]) -> ReadResult<u8> {
    let (&first, rest) = input.split_first().ok_or(ParseError::EventTruncated)?;
    *input = rest;
    Ok(first)
}

/// A variable-length quantity (SMF 1.0 section 1.1): seven bits a byte,
/// most significant first, the top bit set on every byte but the last, and at
/// most four bytes (28 bits).
fn vlq(input: &mut &[u8]) -> ReadResult<u32> {
    let mut value = 0;
    for _ in 0..4 {
        let (&next, rest) = input
            .split_first()
            .ok_or(ParseError::VariableLengthQuantity)?;
        *input = rest;
        value = value << 7 | u32::from(next & 0x7F);
        if next & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(ParseError::VariableLengthQuantity)
}

/// A variable-length quantity and that many bytes of an event.
fn counted<'a>(input: &mut &'a [u8]) -> ReadResult<&'a [u8]> {
    // A length past `usize`, on a 16-bit target, is past the end of the input too.
    let len = usize::try_from(vlq(input)?).map_err(|_| ParseError::EventTruncated)?;
    let (data, rest) = input
        .split_at_checked(len)
        .ok_or(ParseError::EventTruncated)?;
    *input = rest;
    Ok(data)
}

// ---- framing ---------------------------------------------------------------

/// What the header chunk says.
struct Header {
    kind: Kind,
    tracks: u16,
    division: Division,
}

/// A chunk's four-byte length and that many bytes.
fn chunk_body<'a>(input: &mut &'a [u8]) -> ReadResult<&'a [u8]> {
    let (&len, rest) = input
        .split_first_chunk()
        .ok_or(ParseError::ChunkTruncated)?;
    // A length past `usize`, on a 16-bit target, is past the end of the input too.
    let len = usize::try_from(u32::from_be_bytes(len)).map_err(|_| ParseError::ChunkTruncated)?;
    let (body, rest) = rest
        .split_at_checked(len)
        .ok_or(ParseError::ChunkTruncated)?;
    *input = rest;
    Ok(body)
}

/// A two-byte field of the header chunk's body.
fn header_word(input: &mut &[u8]) -> ReadResult<u16> {
    let (&word, rest) = input
        .split_first_chunk()
        .ok_or(ParseError::ShortHeaderChunk)?;
    *input = rest;
    Ok(u16::from_be_bytes(word))
}

/// The division word: ticks per quarter note, or (top bit set) an SMPTE
/// frame rate and ticks per frame (SMF 1.0 section 2.1).
fn division(input: &mut &[u8]) -> ReadResult<Division> {
    Division::from_word(header_word(input)?)
}

/// The header chunk's body: format, track count, division. Bytes after the
/// first six are ignored (section 2.1: a reader skips what a later revision
/// adds).
fn header_body(input: &mut &[u8]) -> ReadResult<Header> {
    Ok(Header {
        kind: Kind::from_word(header_word(input)?),
        tracks: header_word(input)?,
        division: division(input)?,
    })
}

/// The header chunk: `MThd`, a length of at least six, the body.
fn header(input: &mut &[u8]) -> ReadResult<Header> {
    *input = input
        .strip_prefix(b"MThd")
        .ok_or(ParseError::MissingHeaderChunk)?;
    header_body(&mut chunk_body(input)?)
}

/// A chunk after the header: a track's body to decode later, or one skipped.
enum Chunk<'a> {
    Track(&'a [u8]),
    Alien,
}

/// `type, length, body`, framed and not yet read.
fn chunk<'a>(input: &mut &'a [u8]) -> ReadResult<Chunk<'a>> {
    let (kind, rest) = input
        .split_first_chunk::<4>()
        .ok_or(ParseError::ChunkTruncated)?;
    *input = rest;
    let body = chunk_body(input)?;
    match kind {
        b"MTrk" => Ok(Chunk::Track(body)),
        b"MThd" => Err(ParseError::SecondHeaderChunk),
        _ => Ok(Chunk::Alien),
    }
}

/// The whole file, framed: the header and the offset and body of each `MTrk`
/// chunk.
fn smf(bytes: &[u8]) -> Result<(Header, Vec<(usize, &[u8])>), ReadError> {
    let refused = |offset, error| ReadError::Parse {
        track: None,
        offset,
        error,
    };
    let mut input = bytes;
    let header = header(&mut input).map_err(|error| refused(0, error))?;
    let mut tracks = Vec::new();
    while !input.is_empty() {
        let at = bytes.len() - input.len();
        match chunk(&mut input).map_err(|error| refused(at, error))? {
            Chunk::Track(body) => tracks.push((at, body)),
            Chunk::Alien => {}
        }
    }
    Ok((header, tracks))
}

// ---- events ----------------------------------------------------------------

/// The data bytes of a channel status (how many is
/// `tutti_midi1::channel_voice::Message::data_len`'s) as a channel message. `parse_exact` owns the
/// status bit layout.
fn channel(input: &mut &[u8], status: u8) -> ReadResult<Event> {
    let count = tutti_midi1::channel_voice::Message::data_len(status).map_or(0, usize::from);
    let (data, rest) = input
        .split_at_checked(count)
        .ok_or(ParseError::ChannelData)?;
    *input = rest;
    let bytes = match *data {
        [a] => [status, a, 0],
        [a, b] => [status, a, b],
        _ => return Err(ParseError::ChannelData),
    };
    match parse_exact(&bytes) {
        Some(Message::ChannelVoice(channel, message)) => Ok(Event::Midi { channel, message }),
        _ => Err(ParseError::ChannelData),
    }
}

/// What an event of a track is: an event of the model, one of the meta events
/// that open a track (a [`meta::Opening`], which the model keeps as a field, with the
/// bytes past what it defines), an `F0` event with an 8-bit byte (its data), or
/// the End of Track that ends the track.
#[derive(Clone)]
enum Item {
    Event(Event),
    Opening(meta::Opening, Box<[u8]>),
    EightBitSysEx(Box<[u8]>),
    EndOfTrack,
}

/// A meta event's type byte and data as the model's [`meta::Event`] or [`meta::Opening`], or the
/// track's end. A fixed-size event with more data than it defines is read for the bytes it defines
/// and keeps the rest as `extra` (SMF 1.0 section 3.3: a program ignores what is past what it
/// knows). An event of a typed kind (End of Track, tempo, time and key signature) whose data is
/// shorter than the kind defines or has an undefined value, or whose type byte has its top bit set,
/// is kept as [`meta::Event::Malformed`]: [`meta::Event::Unknown`] holds no typed kind.
fn meta_of(kind: u8, data: &[u8]) -> Item {
    let event = |meta| Item::Event(Event::Meta(meta));
    let malformed = || event(meta::Event::Malformed(meta::Malformed::new(kind, data)));
    if let Some(text_kind) = TextType::new(kind) {
        return event(meta::Event::Text(crate::smf::meta::TextEvent {
            text_type: text_kind,
            bytes: data.into(),
        }));
    }
    let Some(typed) = MetaType::new(kind) else {
        return meta::Type::new(kind).map_or_else(malformed, |kind| {
            event(meta::Event::Unknown(crate::smf::meta::Unknown {
                event_type: kind,
                data: data.into(),
            }))
        });
    };
    match (typed, data) {
        (MetaType::EndOfTrack, []) => Item::EndOfTrack,
        (MetaType::SetTempo, &[a, b, c, ref extra @ ..]) => {
            event(meta::Event::SetTempo(crate::smf::meta::SetTempo {
                microseconds_per_quarter_note: MicrosecondsPerQuarterNote::from_wire([a, b, c]),
                extra: extra.into(),
            }))
        }
        (
            MetaType::TimeSignature,
            &[
                numerator,
                denominator_power,
                midi_clocks_per_metronome_click,
                thirty_second_notes_per_midi_quarter_note,
                ref extra @ ..,
            ],
        ) => event(meta::Event::TimeSignature(
            crate::smf::meta::TimeSignature {
                numerator,
                denominator_power,
                midi_clocks_per_metronome_click,
                thirty_second_notes_per_midi_quarter_note,
                extra: extra.into(),
            },
        )),
        (MetaType::KeySignature, &[sharps, minor @ (0 | 1), ref extra @ ..]) => {
            event(meta::Event::KeySignature(crate::smf::meta::KeySignature {
                sharps_flats: i8::from_be_bytes([sharps]),
                minor: minor == 1,
                extra: extra.into(),
            }))
        }
        (MetaType::Copyright, _) => {
            Item::Opening(meta::Opening::CopyrightNotice(data.into()), Box::default())
        }
        (MetaType::TrackName, _) => Item::Opening(
            meta::Opening::SequenceTrackName(data.into()),
            Box::default(),
        ),
        (MetaType::SequenceNumber, &[a, b, ref extra @ ..]) => Item::Opening(
            meta::Opening::SequenceNumber(u16::from_be_bytes([a, b])),
            extra.into(),
        ),
        (MetaType::SmpteOffset, _) => split_extra(data)
            .and_then(|(wire, extra)| SmpteOffset::from_wire(wire).map(|offset| (offset, extra)))
            .map_or_else(malformed, |(offset, extra)| {
                Item::Opening(meta::Opening::SmpteOffset(offset), extra)
            }),
        (MetaType::ChannelPrefix, _) => split_extra(data)
            .and_then(|([channel], extra)| {
                MidiChannel::new(channel).map(|channel| {
                    meta::Event::MidiChannelPrefix(crate::smf::meta::MidiChannelPrefix {
                        channel,
                        extra,
                    })
                })
            })
            .map_or_else(malformed, event),
        (MetaType::SequencerSpecific, _) => sequencer_specific(data).map_or_else(malformed, event),
        _ => malformed(),
    }
}

/// The Sequencer-Specific event of `data`: `None` when there is no
/// manufacturer id.
fn sequencer_specific(data: &[u8]) -> Option<meta::Event> {
    ManufacturerId::split_first(data).map(|(manufacturer, rest)| {
        meta::Event::SequencerSpecific(crate::smf::meta::SequencerSpecific {
            manufacturer,
            data: rest.into(),
        })
    })
}

/// A meta event after its `FF`: type, length, data.
fn meta(input: &mut &[u8]) -> ReadResult<Item> {
    let kind = byte(input)?;
    Ok(meta_of(kind, counted(input)?))
}

/// The `F0` event's data as the model's message: one that ends in `F7` is
/// whole, whose `F7` the model leaves to the writer, and one that does not is
/// the first packet of a divided message. A byte of 128 or more makes neither,
/// and the data is kept as it is.
fn sysex(data: &[u8]) -> Item {
    let message = match data.split_last() {
        Some((&ESCAPE_STATUS, whole)) => sysex::Event::complete(whole),
        _ => sysex::Event::first_packet(data),
    };
    message.map_or_else(
        || Item::EightBitSysEx(data.into()),
        |sysex| Item::Event(Event::SysEx(sysex)),
    )
}

/// The status of the next event: the byte there when its top bit is set, else
/// the running one, and the byte is data.
fn status(input: &mut &[u8], running: RunningStatus) -> ReadResult<u8> {
    let &next = input.first().ok_or(ParseError::EventTruncated)?;
    if RunningStatus::is_status(next) {
        byte(input)
    } else {
        running.status_of(next).ok_or(ParseError::NoRunningStatus)
    }
}

/// One event after its delta, given the running status: the delta, the event
/// and the status after it.
fn event(input: &mut &[u8], running: RunningStatus) -> ReadResult<(u32, Item, RunningStatus)> {
    let delta = vlq(input)?;
    let status = status(input, running)?;
    let (item, running) = match status {
        META_STATUS => (meta(input)?, RunningStatus::CANCELLED),
        SYSEX_STATUS => (sysex(counted(input)?), RunningStatus::CANCELLED),
        ESCAPE_STATUS => {
            let escape = sysex::Event::Escape(counted(input)?.into());
            (Item::Event(Event::SysEx(escape)), RunningStatus::CANCELLED)
        }
        0x80..=0xEF => (
            Item::Event(channel(input, status)?),
            RunningStatus::after_channel(status),
        ),
        _ => return Err(ParseError::SystemStatus),
    };
    Ok((delta, item, running))
}

/// A refusal inside a track body: where the event that was refused starts, and
/// the rule it broke.
struct Failure {
    at: usize,
    error: ParseError,
}

/// What a reader makes of the bytes of a track's chunk past an End of Track.
#[derive(Clone, Copy, PartialEq)]
enum AfterEnd {
    /// The file is refused (SMF 1.0 section 3.3).
    Refused,
    /// They are not read: General MIDI Lite takes them as invalid data (RP-033 section 5.1.3.1).
    Ignored,
}

/// The events of a track body at their ticks, each with where it starts.
fn items(body: &[u8], after_end: AfterEnd) -> Result<Vec<(Tick, Item, usize)>, Failure> {
    let mut input = body;
    let mut running = RunningStatus::default();
    let mut tick = 0u64;
    let mut items = Vec::new();
    while !input.is_empty() {
        let at = body.len() - input.len();
        let (delta, item, next) =
            event(&mut input, running).map_err(|error| Failure { at, error })?;
        running = next;
        tick += u64::from(delta);
        let ends = matches!(item, Item::EndOfTrack);
        items.push((Tick::new(tick), item, at));
        if ends && after_end == AfterEnd::Ignored {
            break;
        }
    }
    Ok(items)
}

/// The opening metas a track's chunk kept, before the file's format says which
/// the file keeps.
#[derive(Default)]
struct TrackOpenings {
    number: Option<u16>,
    name: Option<Box<[u8]>>,
    smpte_start: Option<SmpteOffset>,
    copyright: Option<Box<[u8]>>,
}

/// Puts a track's `opening` at `tick` into its field, and answers what the file
/// had wrong: the event with its [`Placement`] when it is not where SMF 1.0
/// section 3.3 puts it. `leading` says the track has had only meta events at
/// tick 0 so far.
fn place_opening(
    track: &mut TrackOpenings,
    opening: meta::Opening,
    tick: Tick,
    leading: bool,
) -> Option<(meta::Opening, Placement)> {
    // A Sequence Number and an SMPTE Offset are at the very start; a name and
    // a notice only at time 0.
    let at_start_only = matches!(
        opening,
        meta::Opening::SequenceNumber(_) | meta::Opening::SmpteOffset(_)
    );
    if tick != Tick::new(0) || (at_start_only && !leading) {
        return Some((opening, Placement::Late));
    }
    let taken = match opening {
        meta::Opening::SequenceNumber(_) => track.number.is_some(),
        meta::Opening::SequenceTrackName(_) => track.name.is_some(),
        meta::Opening::SmpteOffset(_) => track.smpte_start.is_some(),
        meta::Opening::CopyrightNotice(_) => track.copyright.is_some(),
    };
    if taken {
        return Some((opening, Placement::Duplicate));
    }
    let moved = (!at_start_only && !leading).then(|| (opening.clone(), Placement::Moved));
    match opening {
        meta::Opening::SequenceNumber(number) => track.number = Some(number),
        meta::Opening::SequenceTrackName(name) => track.name = Some(name),
        meta::Opening::SmpteOffset(offset) => track.smpte_start = Some(offset),
        meta::Opening::CopyrightNotice(notice) => track.copyright = Some(notice),
    }
    moved
}

/// Ends the divided System Exclusive messages of `events` that are interrupted
/// by a channel message or another `F0` event, or never end in an `F7` packet
/// (SMF 1.0 section 3): the first packet becomes a whole message.
///
/// `raw`, in ascending order, are the events that are an `F0` event read as an escape.
fn close_sysex(
    track: usize,
    events: &mut [(Tick, Event)],
    raw: &[usize],
    changes: &mut Vec<Change>,
) {
    let mut close = |events: &mut [(Tick, Event)], parts: &[usize]| {
        let Some(&first) = parts.first() else {
            return;
        };
        let (at, event) = &mut events[first];
        if let Event::SysEx(sysex::Event::FirstPacket(data)) = event {
            *event = Event::SysEx(sysex::Event::Complete(core::mem::take(data)));
            changes.push(Change::SysExClosed { track, tick: *at });
        }
    };
    let mut divided = DividedSysex::new();
    for index in 0..events.len() {
        let part = if raw.binary_search(&index).is_ok() {
            SysexRole::Raw
        } else {
            SysexRole::from(&events[index].1)
        };
        close(events, &divided.feed(part, index).interrupted);
    }
    close(events, &divided.finish());
}

/// A track body: its events at absolute ticks, its end, and what was changed
/// to make it writable (`index` is the track's). The last event, if it is an
/// End of Track (`FF 2F 00`), is the track's end and not an event.
fn track(
    index: usize,
    body: &[u8],
    after_end: AfterEnd,
) -> Result<(Track, TrackOpenings, Vec<Change>), Failure> {
    let items = items(body, after_end)?;
    // SMF 1.0 section 3.3: an end-of-track event is the last
    // event in the track. One before the last is refused, not read as the
    // track's end: what follows it would be dropped, and the model is lossless.
    let count = items.len();
    let mut events = Vec::with_capacity(count);
    let mut kept = TrackOpenings::default();
    let mut changes = Vec::new();
    let mut raw = Vec::new();
    // Only meta events, all at tick 0, so far.
    let mut leading = true;
    let mut end = None;
    // The last tick of any item, a dropped one included: a track with no End
    // of Track ends there.
    let mut last = Tick::new(0);
    for (position, (tick, item, at)) in items.into_iter().enumerate() {
        if !matches!(item, Item::EndOfTrack) {
            last = last.max(tick);
        }
        match item {
            Item::Event(event) => {
                leading &= tick == Tick::new(0) && matches!(event, Event::Meta(_));
                events.push((tick, event));
            }
            Item::EightBitSysEx(data) => {
                leading = false;
                raw.push(events.len());
                let bytes = core::iter::once(SYSEX_STATUS)
                    .chain(data.iter().copied())
                    .collect();
                events.push((tick, Event::SysEx(sysex::Event::Escape(bytes))));
                changes.push(Change::SysExEscaped { track: index, tick });
            }
            Item::Opening(opening, extra) => {
                if !extra.is_empty() {
                    changes.push(Change::Opening {
                        track: index,
                        tick,
                        opening: opening.clone(),
                        placement: Placement::Truncated(extra),
                    });
                }
                changes.extend(place_opening(&mut kept, opening, tick, leading).map(
                    |(opening, placement)| Change::Opening {
                        track: index,
                        tick,
                        opening,
                        placement,
                    },
                ));
                leading &= tick == Tick::new(0);
            }
            Item::EndOfTrack if position + 1 == count => end = Some(tick),
            Item::EndOfTrack => {
                return Err(Failure {
                    at,
                    error: ParseError::EndOfTrackNotLast,
                });
            }
        }
    }
    close_sysex(index, &mut events, &raw, &mut changes);
    let end = end.unwrap_or(last);
    let mut track = Track::from_read(events, end);
    track.name = kept.name.take();
    Ok((track, kept, changes))
}

// ---- the edge --------------------------------------------------------------

/// Parses SMF bytes.
///
/// # Errors
///
/// - [`ReadError::Parse`] for anything malformed or cut off, with where.
pub(crate) fn read(bytes: &[u8]) -> Result<SmfParts, ReadError> {
    let (header, chunks) = smf(bytes)?;
    parts(header, &chunks, bytes.len(), AfterEnd::Refused)
}

/// Parses the bytes of a General MIDI Lite file (RP-033 section 5.1): the header chunk and the
/// track chunk, each found by its type whatever is around them, as long as its length says.
pub(crate) fn read_gm_lite(bytes: &[u8]) -> Result<SmfParts, gm_lite::ReadError> {
    let refused = |offset, error| ReadError::Parse {
        track: None,
        offset,
        error,
    };
    let find = |from: usize, kind: &[u8; 4]| {
        let rest = bytes.get(from..)?;
        let at = rest.windows(kind.len()).position(|window| window == kind)?;
        Some(from + at)
    };
    let at = find(0, b"MThd").ok_or_else(|| refused(0, ParseError::MissingHeaderChunk))?;
    let mut input = &bytes[at + 4..];
    let body = chunk_body(&mut input).map_err(|error| refused(at, error))?;
    let &[f0, f1, t0, t1, d0, d1] = body else {
        return Err(gm_lite::ReadError::HeaderLength { length: body.len() });
    };
    let format = u16::from_be_bytes([f0, f1]);
    if format != 0 {
        return Err(gm_lite::ReadError::Format { format });
    }
    let tracks = u16::from_be_bytes([t0, t1]);
    if tracks != 1 {
        return Err(gm_lite::ReadError::TrackCount { tracks });
    }
    let division = division(&mut &[d0, d1][..]).map_err(|error| refused(at, error))?;
    if !matches!(division, Division::Metrical(_)) {
        return Err(gm_lite::ReadError::SmpteDivision);
    }
    let header = Header {
        kind: Kind::Format0,
        tracks,
        division,
    };
    let after_header = bytes.len() - input.len();
    let track = find(after_header, b"MTrk")
        .ok_or_else(|| refused(bytes.len(), ParseError::TracksTruncated))?;
    let mut input = &bytes[track + 4..];
    let body = chunk_body(&mut input).map_err(|error| refused(track, error))?;
    let chunks = [(track, body)];
    Ok(parts(header, &chunks, bytes.len(), AfterEnd::Ignored)?)
}

/// What the header chunk and the track chunks make, each chunk with where it starts.
fn parts(
    header: Header,
    chunks: &[(usize, &[u8])],
    len: usize,
    after_end: AfterEnd,
) -> Result<SmfParts, ReadError> {
    let declared_tracks = usize::from(header.tracks);
    // Fewer than declared is a cut file; more, or a format 0 with other
    // than one, disagrees with its own header.
    let smf_error = |offset, error| ReadError::Parse {
        track: None,
        offset,
        error,
    };
    if chunks.len() < declared_tracks {
        return Err(smf_error(len, ParseError::TracksTruncated));
    }
    if chunks.len() > declared_tracks {
        return Err(smf_error(
            chunks[declared_tracks].0,
            ParseError::ExtraTracks,
        ));
    }
    if header.kind == Kind::Format0 && declared_tracks != 1 {
        return Err(smf_error(0, ParseError::FormatZeroTracks));
    }
    let (mut tracks, mut found, mut read_changes) = (Vec::new(), Vec::new(), Vec::new());
    for (index, &(at, body)) in chunks.iter().enumerate() {
        // The body starts after the chunk's type and length.
        let (read, kept, changes) =
            track(index, body, after_end).map_err(|f| ReadError::Parse {
                track: Some(index),
                offset: at + 8 + f.at,
                error: f.error,
            })?;
        tracks.push(read);
        found.push(kept);
        read_changes.extend(changes);
    }
    // SMF 1.0 section 3.3: a format 0 or 1 file's one sequence is numbered in
    // its first track, a format 1 file's SMPTE Offset is stored with its tempo
    // map, and a copyright notice is in the first track. What the file keeps
    // is the opening's and the patterns'; a meta event found elsewhere is dropped
    // and listed.
    let mut copyright = None;
    let mut openings = Vec::new();
    for (index, mut kept) in found.into_iter().enumerate() {
        if index == 0 {
            copyright = kept.copyright.take();
        }
        let mut outside = |opening: Option<meta::Opening>| {
            read_changes.extend(opening.map(|opening| Change::Opening {
                track: index,
                tick: Tick::new(0),
                opening,
                placement: Placement::NotInFirstTrack,
            }));
        };
        if index > 0 {
            if header.kind.shares_timeline() {
                outside(kept.number.take().map(meta::Opening::SequenceNumber));
            }
            if header.kind == Kind::Format1 {
                outside(kept.smpte_start.take().map(meta::Opening::SmpteOffset));
            }
            outside(kept.copyright.take().map(meta::Opening::CopyrightNotice));
        }
        openings.push(OpeningFields {
            number: kept.number,
            smpte_start: kept.smpte_start,
        });
    }
    Ok(SmfParts {
        kind: header.kind,
        division: header.division,
        tracks,
        openings,
        copyright,
        source: Source::Read(read_changes),
    })
}
