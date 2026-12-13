//! What reading or building a Standard MIDI File refused ([`ReadError`],
//! [`ParseError`], [`BuildError`]) and what a read corrected ([`Change`],
//! [`Placement`]).

// The reader: SMF bytes into `SmfParts`, built from `winnow` combinators.
//
// # Shape
//
// Every parser is `fn(&mut &[u8]) -> Res<T>` (or a function returning one),
// composed with `?` and winnow's combinators; there is no cursor type and no
// index arithmetic. Two passes, in this order:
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
// event; [`steps`] threads it with `successors`. Nothing hides the status in
// the input type, so one event is a function of its bytes and the status
// before it. SMF 1.0 section 3 (Track Chunks): a channel event may omit its
// status byte when it equals the previous event's, and a sysex or meta event
// cancels the running status. Real-time and system-common statuses are not in
// a file at all (section 3.4: `F1` to `F6` and `F8` to `FE` are undefined
// there), so they are refused.
//
// # What decodes a message
//
// The combinators frame the file; a channel message is `tutti-ump`'s: its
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

use std::iter::successors;

use winnow::Parser;
use winnow::binary::{be_u16, be_u32, length_take, u8 as byte};
use winnow::combinator::{alt, dispatch, eof, fail, peek, repeat};
use winnow::error::ContextError;
use winnow::token::{literal, take};

use tutti_midi1::Message;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{MidiChannel, U7};

use tutti_midi1::data_format::parse_exact;

pub use super::error::{BuildError, ReadError};
pub use super::fault::ParseError;
pub use super::opening::{Change, Placement};
use super::{ESCAPE_STATUS, META_STATUS, MetaType, Running, SYSEX_STATUS, SmfParts, Source};
use crate::smf::header::Division;
use crate::smf::meta::{MicrosecondsPerQuarterNote, SmpteOffset, TextType};
use crate::smf::track::{Event, Track};
use crate::smf::{Kind, OpeningFields, Tick, meta, sysex};
use crate::smf::{RunPart, SysexRun, split_extra};

type Res<T> = std::result::Result<T, ContextError<ParseError>>;

/// A parser that always refuses, for `what`.
fn refuse<'a, T>(what: ParseError) -> impl Parser<&'a [u8], T, ContextError<ParseError>> {
    fail.context(what)
}

// ---- primitives ------------------------------------------------------------

/// A variable-length quantity (SMF 1.0 section 1.1): seven bits a byte,
/// most significant first, the top bit set on every byte but the last, and at
/// most four bytes (28 bits).
fn vlq(input: &mut &[u8]) -> Res<u32> {
    (
        repeat(0..=3, byte.verify(|b| b & 0x80 != 0))
            .fold(|| 0u32, |acc, b| acc << 7 | u32::from(b & 0x7F)),
        byte.verify(|b| b & 0x80 == 0),
    )
        .map(|(high, last)| high << 7 | u32::from(last))
        .context(ParseError::VariableLengthQuantity)
        .parse_next(input)
}

/// A length (a `u32` or a vlq) and that many bytes.
fn counted<'a>(
    length: impl Parser<&'a [u8], u32, ContextError<ParseError>>,
) -> impl Parser<&'a [u8], &'a [u8], ContextError<ParseError>> {
    length_take(length.map(|n| n as usize))
}

// ---- framing ---------------------------------------------------------------

/// What the header chunk says.
struct Header {
    kind: Kind,
    tracks: u16,
    division: Division,
}

/// The division word: ticks per quarter note, or (top bit set) an SMPTE
/// frame rate and ticks per frame (SMF 1.0 section 2.1).
fn division(input: &mut &[u8]) -> Res<Division> {
    let word = be_u16.parse_next(input)?;
    match Division::from_word(word) {
        Ok(division) => Ok(division),
        Err(error) => refuse(error).parse_next(input),
    }
}

/// The header chunk's body: format, track count, division. Bytes after the
/// first six are ignored (section 2.1: a reader skips what a later revision
/// adds).
fn header_body(input: &mut &[u8]) -> Res<Header> {
    let kind = be_u16.map(Kind::from_word).parse_next(input)?;
    let tracks = be_u16.parse_next(input)?;
    let division = division.parse_next(input)?;
    Ok(Header {
        kind,
        tracks,
        division,
    })
}

/// The header chunk: `MThd`, a length of at least six, the body.
fn header(input: &mut &[u8]) -> Res<Header> {
    literal(b"MThd")
        .context(ParseError::MissingHeaderChunk)
        .parse_next(input)?;
    let mut body = counted(be_u32)
        .context(ParseError::ChunkTruncated)
        .parse_next(input)?;
    header_body
        .context(ParseError::ShortHeaderChunk)
        .parse_next(&mut body)
}

/// A chunk after the header: a track's body to decode later, or one skipped.
enum Chunk<'a> {
    Track(&'a [u8]),
    Alien,
}

/// `type, length, body`, framed and not yet read.
fn chunk<'a>(input: &mut &'a [u8]) -> Res<Chunk<'a>> {
    let (kind, body) = (take(4usize), counted(be_u32))
        .context(ParseError::ChunkTruncated)
        .parse_next(input)?;
    match kind {
        b"MTrk" => Ok(Chunk::Track(body)),
        b"MThd" => refuse(ParseError::SecondHeaderChunk).parse_next(input),
        _ => Ok(Chunk::Alien),
    }
}

/// The whole file, framed: the header and the offset and body of each `MTrk`
/// chunk.
fn smf(bytes: &[u8]) -> Result<(Header, Vec<(usize, &[u8])>), ReadError> {
    let mut input = bytes;
    let header = header
        .parse_next(&mut input)
        .map_err(|e| refused(None, 0, &faults(&e)))?;
    let mut tracks = Vec::new();
    while !input.is_empty() {
        let at = bytes.len() - input.len();
        match chunk.parse_next(&mut input) {
            Ok(Chunk::Track(body)) => tracks.push((at, body)),
            Ok(Chunk::Alien) => {}
            Err(e) => return Err(refused(None, at, &faults(&e))),
        }
    }
    Ok((header, tracks))
}

// ---- events ----------------------------------------------------------------

/// The data bytes of a channel status (how many is `tutti_midi1::channel_voice::Message::data_len`'s) as a
/// channel message. `parse_exact` owns the status bit layout.
fn channel<'a>(status: u8) -> impl Parser<&'a [u8], Event, ContextError<ParseError>> {
    let count = tutti_midi1::channel_voice::Message::data_len(status).map_or(0, usize::from);
    take(count)
        .verify_map(move |data: &[u8]| {
            let bytes = match *data {
                [a] => [status, a, 0],
                [a, b] => [status, a, b],
                _ => return None,
            };
            match parse_exact(&bytes)? {
                Message::ChannelVoice(channel, message) => Some(Event::Midi { channel, message }),
                _ => None,
            }
        })
        .context(ParseError::ChannelData)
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

/// A meta event's type byte and data as the model's [`meta::Event`] or [`meta::Opening`], or the track's
/// end. A fixed-size event with more data than it defines is read for the
/// bytes it defines and keeps the rest as `extra` (SMF 1.0 section 3.3: a
/// program ignores what is past what it knows). An event of a typed kind (End
/// of Track, tempo, time and key signature) whose data is shorter than the
/// kind defines or has an undefined value, or whose type byte has its top bit
/// set, is kept as [`meta::Event::Malformed`]: [`meta::Event::Unknown`] holds no typed kind.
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
    // One id byte, or a `00` and two.
    let id_len = if data.first() == Some(&0) { 3 } else { 1 };
    let (id, rest) = data.split_at_checked(id_len)?;
    let mut bytes = [0u8; 3];
    bytes[..id_len].copy_from_slice(id);
    let [Some(a), Some(b), Some(c)] = bytes.map(U7::new) else {
        return None;
    };
    ManufacturerId::try_from([a, b, c])
        .ok()
        .map(|manufacturer| {
            meta::Event::SequencerSpecific(crate::smf::meta::SequencerSpecific {
                manufacturer,
                data: rest.into(),
            })
        })
}

/// A meta event after its `FF`: type, length, data.
fn meta(input: &mut &[u8]) -> Res<Item> {
    (byte, counted(vlq))
        .map(|(kind, data)| meta_of(kind, data))
        .parse_next(input)
}

/// The `F0` event's data as the model's message: one that ends in `F7` is
/// whole, whose `F7` the model leaves to the writer, and one that does not is
/// the first packet of a divided message. `None` for a byte of 128 or more.
fn sysex(data: &[u8]) -> Option<sysex::Event> {
    match data.split_last() {
        Some((&ESCAPE_STATUS, whole)) => sysex::Event::complete(whole),
        _ => sysex::Event::first_packet(data),
    }
}

/// One event after its delta, given the running status: the event and the
/// status after it. A status byte is read when the next byte has its top bit
/// set; otherwise the running one stands in and the byte is data.
fn event<'a>(
    running: Running,
) -> impl Parser<&'a [u8], (u32, Item, Running), ContextError<ParseError>> {
    let status = alt((
        byte.verify(|&b| Running::is_status(b)),
        peek(byte).verify_map(move |data| running.status_of(data)),
    ))
    .context(ParseError::NoRunningStatus);
    (vlq, status).flat_map(|(delta, status)| {
        dispatch! { move |_: &mut &'a [u8]| Ok::<u8, ContextError<ParseError>>(status);
            META_STATUS => meta.map(|e| (e, Running::CANCELLED)),
            SYSEX_STATUS => counted(vlq).map(|d| {
                let item = sysex(d).map_or_else(
                    || Item::EightBitSysEx(d.into()),
                    |sysex| Item::Event(Event::SysEx(sysex)),
                );
                (item, Running::CANCELLED)
            }),
            ESCAPE_STATUS => counted(vlq).map(|d| (Item::Event(Event::SysEx(sysex::Event::Escape(d.into()))), Running::CANCELLED)),
            0x80..=0xEF => channel(status).map(move |e| (Item::Event(e), Running::after_channel(status))),
            _ => refuse(ParseError::SystemStatus),
        }
        .map(move |(event, status)| (delta, event, status))
    })
}

/// One step of a track: the event at `delta`, where it starts, the bytes
/// after it, and the status after it. `None` at the end of the bytes.
struct Step<'a> {
    at: usize,
    delta: u32,
    event: Item,
    rest: &'a [u8],
    running: Running,
}

/// A refusal inside a track body: where the event that was refused starts, and
/// the faults that refused it.
struct Failure {
    at: usize,
    faults: Vec<ParseError>,
}

fn step<'a>(
    body: &'a [u8],
    input: &'a [u8],
    running: Running,
) -> Result<Option<Step<'a>>, Failure> {
    let at = body.len() - input.len();
    alt((eof.value(None), event(running).map(Some)))
        .parse_peek(input)
        .map(|(rest, parsed)| {
            parsed.map(|(delta, event, running)| Step {
                at,
                delta,
                event,
                rest,
                running,
            })
        })
        .map_err(|e| Failure {
            at,
            faults: faults(&e),
        })
}

/// Every step of a track body, an error ending the sequence.
fn steps(body: &[u8]) -> impl Iterator<Item = Result<Step<'_>, Failure>> {
    successors(
        Some(step(body, body, Running::default())),
        |prev| match prev {
            Ok(Some(s)) => Some(step(body, s.rest, s.running)),
            _ => None,
        },
    )
    .map_while(std::result::Result::transpose)
}

/// The opening metas a track's chunk held, before the file's format says which
/// the file keeps.
#[derive(Default)]
struct TrackOpenings {
    number: Option<u16>,
    name: Option<Box<[u8]>>,
    smpte_start: Option<SmpteOffset>,
    copyright: Option<Box<[u8]>>,
}

/// Settles a track's `opening` at `tick` into its field, and answers what the file
/// had wrong: the event with its [`Placement`] when it is not where SMF 1.0
/// section 3.3 puts it. `leading` says the track has had only meta events at
/// tick 0 so far.
fn settle(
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
            *event = Event::SysEx(sysex::Event::Complete(std::mem::take(data)));
            changes.push(Change::SysExClosed { track, at: *at });
        }
    };
    let mut run = SysexRun::new();
    for index in 0..events.len() {
        let part = if raw.binary_search(&index).is_ok() {
            RunPart::Raw
        } else {
            RunPart::from(&events[index].1)
        };
        close(events, &run.feed(part, index).interrupted);
    }
    close(events, &run.finish());
}

/// A track body: its events at absolute ticks, its end, and what was changed
/// to make it writable (`index` is the track's). The last event, if it is an
/// End of Track (`FF 2F 00`), is the track's end and not an event.
fn track(index: usize, body: &[u8]) -> Result<(Track, TrackOpenings, Vec<Change>), Failure> {
    let items = steps(body)
        .scan(0u64, |tick, step| {
            Some(step.map(|s| {
                *tick += u64::from(s.delta);
                (Tick::new(*tick), s.event, s.at)
            }))
        })
        .collect::<Result<Vec<_>, _>>()?;
    // SMF 1.0 section 3.3: an end-of-track event is the last
    // event in the track. One before the last is refused, not read as the
    // track's end: what follows it would be dropped, and the model is lossless.
    let count = items.len();
    let mut events = Vec::with_capacity(count);
    let mut held = TrackOpenings::default();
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
                let bytes = std::iter::once(SYSEX_STATUS)
                    .chain(data.iter().copied())
                    .collect();
                events.push((tick, Event::SysEx(sysex::Event::Escape(bytes))));
                changes.push(Change::SysExEscaped {
                    track: index,
                    at: tick,
                });
            }
            Item::Opening(opening, extra) => {
                if !extra.is_empty() {
                    changes.push(Change::Opening {
                        track: index,
                        at: tick,
                        opening: opening.clone(),
                        placement: Placement::Truncated(extra),
                    });
                }
                changes.extend(settle(&mut held, opening, tick, leading).map(
                    |(opening, placement)| Change::Opening {
                        track: index,
                        at: tick,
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
                    faults: vec![ParseError::EndOfTrackNotLast],
                });
            }
        }
    }
    close_sysex(index, &mut events, &raw, &mut changes);
    let end = end.unwrap_or(last);
    let mut track = Track::from_read(events, end);
    track.name = held.name.take();
    Ok((track, held, changes))
}

// ---- the edge --------------------------------------------------------------

/// The faults a parser refused with, innermost first.
fn faults(e: &ContextError<ParseError>) -> Vec<ParseError> {
    e.context().copied().collect()
}

/// The one place winnow's error becomes ours: the error of the refusal
/// `faults` at byte `offset`. A refusal that names no rule ran out of bytes
/// inside an event.
fn refused(track: Option<usize>, offset: usize, faults: &[ParseError]) -> ReadError {
    ReadError::Parse {
        track,
        offset,
        error: faults
            .first()
            .copied()
            .unwrap_or(ParseError::EventTruncated),
    }
}

/// Parses SMF bytes.
///
/// # Errors
///
/// - [`ReadError::Parse`] for anything malformed or cut off, with where.
pub(crate) fn read(bytes: &[u8]) -> Result<SmfParts, ReadError> {
    let (header, chunks) = smf(bytes)?;
    let declared = usize::from(header.tracks);
    // Fewer than declared is a cut file; more, or a format 0 with other
    // than one, disagrees with its own header.
    let smf_error = |offset, error| ReadError::Parse {
        track: None,
        offset,
        error,
    };
    if chunks.len() < declared {
        return Err(smf_error(bytes.len(), ParseError::TracksTruncated));
    }
    if chunks.len() > declared {
        return Err(smf_error(chunks[declared].0, ParseError::ExtraTracks));
    }
    if header.kind == Kind::Format0 && declared != 1 {
        return Err(smf_error(0, ParseError::FormatZeroTracks));
    }
    let (mut tracks, mut found, mut read_changes) = (Vec::new(), Vec::new(), Vec::new());
    for (index, &(at, body)) in chunks.iter().enumerate() {
        // The body starts after the chunk's type and length.
        let (read, held, changes) =
            track(index, body).map_err(|f| refused(Some(index), at + 8 + f.at, &f.faults))?;
        tracks.push(read);
        found.push(held);
        read_changes.extend(changes);
    }
    // SMF 1.0 section 3.3: a format 0 or 1 file's one sequence is numbered in
    // its first track, a format 1 file's SMPTE Offset is stored with its tempo
    // map, and a copyright notice is in the first track. What the file keeps
    // is the opening's and the patterns'; a meta event found elsewhere is dropped
    // and listed.
    let mut copyright = None;
    let mut openings = Vec::new();
    for (index, mut held) in found.into_iter().enumerate() {
        if index == 0 {
            copyright = held.copyright.take();
        }
        let mut outside = |opening: Option<meta::Opening>| {
            read_changes.extend(opening.map(|opening| Change::Opening {
                track: index,
                at: Tick::new(0),
                opening,
                placement: Placement::NotInFirstTrack,
            }));
        };
        if index > 0 {
            if header.kind.shares_timeline() {
                outside(held.number.take().map(meta::Opening::SequenceNumber));
            }
            if header.kind == Kind::Format1 {
                outside(held.smpte_start.take().map(meta::Opening::SmpteOffset));
            }
            outside(held.copyright.take().map(meta::Opening::CopyrightNotice));
        }
        openings.push(OpeningFields {
            number: held.number,
            smpte_start: held.smpte_start,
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
