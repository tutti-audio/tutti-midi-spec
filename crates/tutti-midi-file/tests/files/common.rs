//! What the file tests share: a track of events and a note.

use crate::support::event_spans;
use tutti_midi_file::Clip;
use tutti_midi_file::Smf;
use tutti_midi_file::Tick;
use tutti_midi_file::smf::header::{Division, FirstTrack, Format, Pattern};
use tutti_midi_file::smf::track::{Event, Track};
use tutti_midi_file::smf::{Metrical, Time, meta, read, sysex};
use tutti_midi_file::{clip, smf};
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_units::Beat;

/// A track of `events`, in tick order, ending at the last of them.
pub(crate) fn track(events: Vec<(u64, Event)>) -> Track {
    events.into_iter().map(|(t, e)| (Tick::new(t), e)).collect()
}

/// A Note On of `key` at velocity 100 on `channel`.
pub(crate) fn note(channel: u8, key: u8) -> Event {
    Event::Midi {
        channel: MidiChannel::new(channel).unwrap(),
        message: tutti_midi1::channel_voice::Message::note_on(
            NoteNumber::new(key).unwrap(),
            U7::new(100).unwrap(),
        ),
    }
}

/// The sequence of `file`'s one timeline, a file of format 0 or 1.
pub(crate) fn sequence(file: &Smf) -> smf::Sequence<'_> {
    assert!(
        matches!(file.format(), Format::Format0(_) | Format::Format1 { .. }),
        "a file of one timeline"
    );
    file.sequences().next().expect("a file has a sequence")
}

/// The metrical time of `file`'s one timeline: a test of a metrical file of
/// format 0 or 1 reads its beats, tempo map and meter through it.
pub(crate) fn metrical(file: &Smf) -> &Metrical {
    metrical_of(sequence(file))
}

/// The metrical time of `sequence`.
pub(crate) fn metrical_of(sequence: smf::Sequence<'_>) -> &Metrical {
    let Time::Metrical(metrical) = sequence.time() else {
        panic!("a metrical file");
    };
    metrical
}

/// The events of `file`'s one timeline at their beats, a metrical file.
pub(crate) fn beat_events(file: &Smf) -> Vec<(Beat, &Event)> {
    sequence(file).events(metrical(file).tempo_map()).collect()
}

/// `file`'s one timeline as the packets a clip plays, a metrical file.
pub(crate) fn timeline(file: &Smf) -> smf::timeline::Timeline {
    sequence(file).timeline(metrical(file).tempo_map())
}

/// The independent sequences of `file`, a file of format 2 or above.
pub(crate) fn sequences(file: &Smf) -> Vec<smf::Sequence<'_>> {
    assert!(
        matches!(file.format(), Format::Format2 { .. }),
        "a file of independent sequences"
    );
    file.sequences().collect()
}

/// A whole SysEx message of the 7-bit `bytes`.
pub(crate) fn complete_sysex(bytes: &[u8]) -> sysex::Event {
    sysex::Event::complete(bytes).expect("7-bit data")
}

/// The first packet of a divided SysEx message, of the 7-bit `bytes`.
pub(crate) fn first_packet(bytes: &[u8]) -> sysex::Event {
    sysex::Event::first_packet(bytes).expect("7-bit data")
}

/// A format 0 file of `track`.
pub(crate) fn format0(division: Division, track: Track) -> Result<Smf, smf::read::BuildError> {
    Smf::new(division, Format::Format0(FirstTrack::new(track)))
}

/// A format 1 file of `tracks`, the first of which is its lead.
///
/// # Panics
///
/// If `tracks` is empty.
pub(crate) fn format1(
    division: Division,
    mut tracks: Vec<Track>,
) -> Result<Smf, smf::read::BuildError> {
    let first = FirstTrack::new(tracks.remove(0));
    Smf::new(division, Format::Format1 { first, tracks })
}

/// A format 2 file of `tracks`, each a pattern numbered by its place.
pub(crate) fn format2(
    division: Division,
    tracks: Vec<Track>,
) -> Result<Smf, smf::read::BuildError> {
    Smf::new(
        division,
        Format::Format2 {
            copyright_notice: None,
            patterns: tracks.into_iter().map(Pattern::new).collect(),
            unknown: None,
        },
    )
}

/// The Set Tempo for 500 000 us a quarter (120 beats a minute) and the Time
/// Signature of 4/4 with 24 clocks a click and 8 32nd notes to the quarter (SMF
/// 1.0 section 3.3's example), each at delta-time 0: what a file that gives
/// none is written with.
pub(crate) const DEFAULTS: [u8; 15] = [
    0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, 0x00, 0xFF, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08,
];

/// `bytes` of a track, or of a file of one track, without the default Set Tempo
/// and Time Signature of [`DEFAULTS`], for a test of what else it holds. Each
/// found must be an event of the track that has only meta events at delta-time
/// 0 before it (the place the writer puts it, before any other event); one
/// elsewhere fails. A file's track length is kept true.
pub(crate) fn without_defaults(bytes: &[u8]) -> Vec<u8> {
    let file = bytes.starts_with(b"MThd");
    let (head, body) = bytes.split_at(if file { 22 } else { 0 });
    let spans = event_spans(body);
    let mut out = body.to_vec();
    let mut removed = 0;
    for event_bytes in [&DEFAULTS[..7], &DEFAULTS[7..]] {
        let Some(nth) = spans
            .iter()
            .position(|&(a, b, _)| body[a..b] == *event_bytes)
        else {
            continue;
        };
        assert!(
            spans[..nth].iter().all(|&(_, _, opening)| opening),
            "a default event {event_bytes:02X?} after an event that is not an opening meta event"
        );
        let (a, b, _) = spans[nth];
        out.drain(a - removed..b - removed);
        removed += b - a;
    }
    let mut out = [head, &out].concat();
    if file {
        let length = u32::from_be_bytes(out[18..22].try_into().unwrap()) - removed as u32;
        out[18..22].copy_from_slice(&length.to_be_bytes());
    }
    out
}

/// `file`'s changes a read made other than giving it the default tempo and
/// time signature.
pub(crate) fn placed(file: &Smf) -> Vec<read::Change> {
    file.read_changes()
        .iter()
        .filter(|n| {
            !matches!(
                n,
                read::Change::DefaultTempo { .. } | read::Change::DefaultTimeSignature { .. }
            )
        })
        .cloned()
        .collect()
}

/// The events of track `track` of `file`, a read file, without the Set Tempo and
/// Time Signature the read inserted there ([`read::Change::DefaultTempo`],
/// [`read::Change::DefaultTimeSignature`]): the first of each kind at tick 0.
pub(crate) fn unspecified(file: &Smf, track: usize) -> Vec<(Tick, Event)> {
    let inserted = |wanted: read::Change| file.read_changes().contains(&wanted);
    let mut tempo = inserted(read::Change::DefaultTempo { track });
    let mut meter = inserted(read::Change::DefaultTimeSignature { track });
    let events = file.tracks()[track].events();
    let opening = events
        .iter()
        .take_while(|(tick, e)| *tick == Tick::new(0) && matches!(e, Event::Meta(_)))
        .count();
    events
        .iter()
        .enumerate()
        .filter(|&(at, (_, event))| {
            let drop = at < opening
                && match event {
                    Event::Meta(meta::Event::SetTempo(smf::meta::SetTempo { .. })) => {
                        std::mem::take(&mut tempo)
                    }
                    Event::Meta(meta::Event::TimeSignature(smf::meta::TimeSignature {
                        ..
                    })) => std::mem::take(&mut meter),
                    _ => false,
                };
            !drop
        })
        .map(|(_, e)| e.clone())
        .collect()
}

/// Reads `bytes` as a Standard MIDI File.
pub(crate) fn read_bytes(bytes: impl AsRef<[u8]>) -> Result<Smf, smf::read::ReadError> {
    Smf::from_bytes(bytes.as_ref())
}

/// Reads `bytes` as a Clip File.
pub(crate) fn read_clip(bytes: impl AsRef<[u8]>) -> Result<Clip, clip::ReadError> {
    Clip::from_bytes(bytes.as_ref())
}

/// `file` written to a `Vec`.
pub(crate) fn encoded(file: &Smf) -> Vec<u8> {
    file.to_bytes()
}

/// `file` written to a `Vec`.
pub(crate) fn encoded_clip(file: &Clip) -> Vec<u8> {
    file.to_bytes()
}
