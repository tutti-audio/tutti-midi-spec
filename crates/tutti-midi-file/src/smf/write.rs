//! The writer: the reader's inverse, a fold of pure functions.
//!
//! [`measure`] is the length of the file [`write()`] produces and what its
//! length fields hold, run when a file is built; [`write()`] is then
//! infallible. An event is a pure function to its bytes ([`encode`]); a track
//! body is a fold of events over the running status ([`Running`]), which
//! elides a channel status byte equal to the one before it (SMF 1.0 section 3:
//! running status; sysex and meta cancel it); a chunk's length is computed from
//! the body it frames ([`chunk`]), never patched in afterwards. [`measure`]
//! runs the same encoding and the same fold as [`write()`] and keeps only the
//! lengths.

use tutti_midi1::data_format::system_exclusive;

use super::{ESCAPE_STATUS, META_STATUS, MetaType, Running, SYSEX_STATUS, VLQ_MAX};
use crate::limit::TooLarge;
use crate::smf::header::Division;
use crate::smf::read::BuildError;
use crate::smf::track::{Event, Track};
use crate::smf::with_extra;
use crate::smf::{Kind, Tick, meta, sysex};

/// The variable-length quantity of `n`: seven bits a byte, most significant
/// first, the top bit set on all but the last. Only the low 28 bits are
/// written: [`measure`] and the constructor's checks have refused a wider
/// value.
fn vlq(n: u64) -> impl Iterator<Item = u8> {
    let n = n & VLQ_MAX;
    (1..4u32)
        .rev()
        .filter(move |i| n >> (7 * i) != 0)
        .chain(std::iter::once(0))
        .map(move |i| (n >> (7 * i)) as u8 & 0x7F | if i > 0 { 0x80 } else { 0 })
}

/// An event's bytes, status byte first.
enum Encoded {
    /// A channel message: the only kind running status applies to.
    Channel(tutti_midi1::data_format::Bytes),
    /// Sysex, escape or meta: its bytes, and how many of them are the data its
    /// length counts.
    Other { bytes: Vec<u8>, data_len: usize },
}

impl Encoded {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Channel(b) => b.as_slice(),
            Self::Other { bytes, .. } => bytes,
        }
    }

    /// `TooLarge` if the length of the data does not fit the vlq that counts
    /// it.
    fn check(&self) -> Result<(), BuildError> {
        match self {
            Self::Other { data_len, .. } if *data_len as u64 > VLQ_MAX => Err(TooLarge.into()),
            _ => Ok(()),
        }
    }
}

/// `opening`, the length of `data` as a vlq, then `data`.
fn counted(opening: &[u8], data: &[u8]) -> Encoded {
    Encoded::Other {
        bytes: opening
            .iter()
            .copied()
            .chain(vlq(data.len() as u64))
            .chain(data.iter().copied())
            .collect(),
        data_len: data.len(),
    }
}

impl Encoded {
    /// The bytes of this event the file holds after `running`, and the running
    /// status after them: a channel message is the only event running status
    /// applies to, and any other cancels it.
    fn emit(&self, running: Running) -> (&[u8], Running) {
        match self {
            Self::Channel(bytes) => running.elide(bytes.as_slice()),
            Self::Other { bytes, .. } => (bytes, Running::CANCELLED),
        }
    }
}

/// A meta event's type byte and data.
fn meta_parts(meta: &meta::Event) -> (u8, Vec<u8>) {
    match meta {
        meta::Event::Text(crate::smf::meta::TextEvent {
            text_type: kind,
            bytes,
        }) => (kind.get(), bytes.to_vec()),
        meta::Event::SetTempo(crate::smf::meta::SetTempo {
            microseconds_per_quarter_note,
            extra,
        }) => (
            MetaType::SetTempo.get(),
            with_extra(&microseconds_per_quarter_note.to_wire(), extra),
        ),
        meta::Event::TimeSignature(crate::smf::meta::TimeSignature {
            numerator,
            denominator_power,
            midi_clocks_per_metronome_click,
            thirty_second_notes_per_midi_quarter_note,
            extra,
        }) => (
            MetaType::TimeSignature.get(),
            with_extra(
                &[
                    *numerator,
                    *denominator_power,
                    *midi_clocks_per_metronome_click,
                    *thirty_second_notes_per_midi_quarter_note,
                ],
                extra,
            ),
        ),
        meta::Event::KeySignature(crate::smf::meta::KeySignature {
            sharps_flats,
            minor,
            extra,
        }) => (
            MetaType::KeySignature.get(),
            with_extra(&[sharps_flats.cast_unsigned(), u8::from(*minor)], extra),
        ),
        meta::Event::MidiChannelPrefix(crate::smf::meta::MidiChannelPrefix { channel, extra }) => (
            MetaType::ChannelPrefix.get(),
            with_extra(&[channel.get()], extra),
        ),
        meta::Event::SequencerSpecific(crate::smf::meta::SequencerSpecific {
            manufacturer,
            data,
        }) => {
            let id = manufacturer.to_bytes().map(tutti_midi1::U7::get);
            let id_len = if manufacturer.is_extended() { 3 } else { 1 };
            (
                MetaType::SequencerSpecific.get(),
                with_extra(&id[..id_len], data),
            )
        }
        meta::Event::Unknown(crate::smf::meta::Unknown {
            event_type: kind,
            data,
        }) => (kind.get(), data.to_vec()),
        meta::Event::Malformed(malformed) => (malformed.event_type(), malformed.data().to_vec()),
    }
}

/// One event as bytes.
fn encode(event: &Event) -> Encoded {
    match event {
        Event::Midi { channel, message } => Encoded::Channel(message.to_bytes(*channel)),
        // `F0`, then the length of the rest: the payload and its `F7`.
        Event::SysEx(sysex::Event::Complete(data)) => {
            let framed: Vec<u8> = system_exclusive(data).collect();
            counted(&[SYSEX_STATUS], &framed[1..])
        }
        Event::SysEx(sysex::Event::FirstPacket(data)) => counted(
            &[SYSEX_STATUS],
            &data.iter().map(|b| b.get()).collect::<Vec<u8>>(),
        ),
        Event::SysEx(sysex::Event::Escape(data)) => counted(&[ESCAPE_STATUS], data),
        Event::Meta(meta) => {
            let (kind, data) = meta_parts(meta);
            counted(&[META_STATUS, kind], &data)
        }
    }
}

/// A track body's fold state: the bytes so far and the running status.
type Fold = (Vec<u8>, Running);

/// A opening as the meta event at delta 0 that it is.
fn opening_event(opening: &meta::Opening) -> Encoded {
    let (kind, data) = opening.wire();
    counted(&[META_STATUS, kind], &data)
}

/// Folds one event onto the body: its `delta` in ticks, then its bytes without a
/// status byte the running status already holds. The delta fits a vlq: the
/// constructor's checks and [`measure`] have refused one that does not.
fn append((mut out, running): Fold, delta: u64, event: &Event) -> Fold {
    let encoded = encode(event);
    out.extend(vlq(delta));
    let (bytes, running) = encoded.emit(running);
    out.extend(bytes);
    (out, running)
}

/// A track body's opening: each opening after a delta of 0. Each is a meta event,
/// so no running status survives it.
fn opening(openings: &[meta::Opening]) -> Vec<u8> {
    openings
        .iter()
        .flat_map(|opening| std::iter::once(0).chain(opening_event(opening).bytes().to_vec()))
        .collect()
}

/// A track's body: its events, then End of Track at its `end`.
fn body(track: &Track, openings: &[meta::Opening]) -> Vec<u8> {
    let (out, _) = track.run.deltas().fold(
        (opening(openings), Running::default()),
        |fold, (delta, _, event)| append(fold, delta, event),
    );
    out.into_iter()
        .chain(vlq(track.run.end_delta()))
        .chain(END_OF_TRACK)
        .collect()
}

/// `FF 2F 00`, after its delta.
const END_OF_TRACK: [u8; 3] = [META_STATUS, MetaType::EndOfTrack.get(), 0x00];

/// A chunk: its type, the length of `body` as [`measure`] counted it, the body.
fn chunk(kind: &[u8; 4], len: u32, body: &[u8]) -> Vec<u8> {
    kind.iter()
        .copied()
        .chain(len.to_be_bytes())
        .chain(body.iter().copied())
        .collect()
}

/// What [`measure`] found out about the SMF [`write()`] makes of some tracks: the
/// length every field of it holds. [`write()`] takes one, so a count or a
/// length is never one it had to cut to fit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Measured {
    /// The header's track count.
    tracks: u16,
    /// Each track chunk's body length.
    bodies: Vec<u32>,
    /// The whole file's length.
    len: u64,
}

/// The lengths of the SMF [`write()`] makes of `tracks`, checked against the
/// format's length fields: at most 65535 tracks, every event's data is at most 28 bits long, and
/// every track chunk is at most 32 bits long.
///
/// It runs [`write()`]'s encoding and running-status fold event by event and
/// keeps only the lengths, so a size rule is written once. It allocates the
/// bytes of one event at a time (a sysex, escape or meta event's, and a
/// opening's), none for a channel message, and never a track body.
///
/// # Errors
///
/// [`BuildError::TooManyTracks`] for more tracks than the header counts,
/// [`BuildError::DeltaTimeTooLarge`] for a delta past a vlq and
/// [`BuildError::TooLarge`] for an event or a chunk past its length field. A
/// caller has checked the rest ([`Smf`](crate::Smf)'s constructor):
/// events in order and only group-0 MIDI 1.0 messages.
pub(crate) fn measure(
    tracks: &[Track],
    openings: &[Vec<meta::Opening>],
) -> Result<Measured, BuildError> {
    let count = u16::try_from(tracks.len()).map_err(|_| BuildError::TooManyTracks {
        tracks: tracks.len(),
    })?;
    let mut file = (HEADER_CHUNK_LEN + CHUNK_FRAME_LEN) as u64;
    let mut bodies = Vec::with_capacity(tracks.len());
    for (index, (track, track_openings)) in tracks.iter().zip(openings).enumerate() {
        let mut running = Running::default();
        let mut total = 0u64;
        for opening in track_openings {
            let encoded = opening_event(opening);
            encoded.check()?;
            // The delta of 0, then the event.
            total += 1 + encoded.bytes().len() as u64;
        }
        for (delta, tick, event) in track.run.deltas() {
            let encoded = encode(event);
            encoded.check()?;
            let (bytes, after) = encoded.emit(running);
            total += (vlq_len(delta, index, tick)? + bytes.len()) as u64;
            running = after;
        }
        total += (vlq_len(track.run.end_delta(), index, track.end_of_track())? + END_OF_TRACK.len())
            as u64;
        bodies.push(u32::try_from(total).map_err(|_| TooLarge)?);
        file += CHUNK_FRAME_LEN as u64 + total;
    }
    Ok(Measured {
        tracks: count,
        bodies,
        len: file,
    })
}

/// The bytes of the vlq of `delta`, the gap before `at` in track `track`.
fn vlq_len(delta: u64, track: usize, at: Tick) -> Result<usize, BuildError> {
    if delta > VLQ_MAX {
        return Err(BuildError::DeltaTimeTooLarge { track, at });
    }
    Ok(vlq(delta).count())
}

/// The bytes of a chunk's type and length.
const CHUNK_FRAME_LEN: usize = 8;

/// The bytes of the header chunk's body: format, track count and division.
const HEADER_CHUNK_LEN: usize = 6;

/// Writes `tracks` as an SMF of `format` and `division`.
///
/// Each track ends with an End of Track at its `end`. `measured` is what
/// [`measure`] said of these same tracks and openings.
pub(crate) fn write(
    kind: Kind,
    division: Division,
    tracks: &[Track],
    openings: &[Vec<meta::Opening>],
    measured: &Measured,
) -> Vec<u8> {
    let header: Vec<u8> = [kind.word(), measured.tracks, division.word()]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect();
    // The length is a capacity hint only.
    let mut out = Vec::with_capacity(usize::try_from(measured.len).unwrap_or_default());
    out.extend(chunk(b"MThd", HEADER_CHUNK_LEN as u32, &header));
    for ((track, track_openings), &len) in tracks.iter().zip(openings).zip(&measured.bodies) {
        out.extend(chunk(b"MTrk", len, &body(track, track_openings)));
    }
    out
}

#[cfg(test)]
mod tests;
