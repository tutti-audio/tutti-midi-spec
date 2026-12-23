//! The rules SMF 1.0 puts on what a track holds and where: the Sequence Number,
//! Track Name, SMPTE Offset and copyright notice a track holds as fields and
//! the writer puts first, the MIDI Channel Prefix and Sequencer-Specific
//! events, the SysEx and placement rules a writer keeps, what a reader changes
//! in a file that breaks them, and the tempo and time signature a file
//! specifies. Each figure is a byte or a value written from the specification.

use crate::common::{
    self, DEFAULTS, metrical, note, placed, sequences, track, unspecified, without_defaults,
};
use crate::common::{encoded, read_bytes};
use crate::support::{Division, RawEvent, chunk_bodies, smf_bytes};
use tutti_midi_file::Smf;
use tutti_midi_file::Tick;
use tutti_midi_file::smf;
use tutti_midi_file::smf::header::{FirstTrack, Format, Pattern};
use tutti_midi_file::smf::meta::{SmpteOffset, TextType};
use tutti_midi_file::smf::track::{Event, Track};
use tutti_midi_file::smf::{meta, read, sysex};
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{MidiChannel, U7};
use tutti_music::{SmpteFrameRate, SmpteTimecode};
use tutti_test_support::range_contract::{RangeContract, check_range_contract};
use tutti_units::{Beat, Bpm};
use tutti_universal_sysex::machine_control::Subframes;

mod formats;
mod meta_events;
mod read_changes;

const TPQ: u16 = 480;
const BEAT: u32 = TPQ as u32;
const DIVISION: smf::header::Division = smf::header::Division::per_quarter_note(TPQ);

fn meta(delta: u32, kind: u8, data: &[u8]) -> RawEvent {
    let mut bytes = vec![0xFF, kind, data.len() as u8];
    bytes.extend_from_slice(data);
    RawEvent::new(delta, bytes)
}

fn read(format: u16, tracks: &[Vec<RawEvent>]) -> Smf {
    read_bytes(smf_bytes(format, Division::Metrical(TPQ), tracks)).unwrap()
}

/// The three formats a file can be authored in.
#[derive(Clone, Copy)]
enum FileFormat {
    Zero,
    One,
    Two,
}

fn smf(format: FileFormat, mut tracks: Vec<Track>) -> Result<Smf, smf::read::BuildError> {
    match format {
        FileFormat::Zero => crate::common::format0(DIVISION, tracks.remove(0)),
        FileFormat::One => crate::common::format1(DIVISION, tracks),
        FileFormat::Two => crate::common::format2(DIVISION, tracks),
    }
}

/// A format 0 file whose only track is `lead`.
fn format0_smf(lead: FirstTrack) -> Smf {
    Smf::new(DIVISION, Format::Format0(lead)).unwrap()
}

fn single_track(events: Vec<(u64, Event)>) -> Result<Smf, smf::read::BuildError> {
    smf(FileFormat::Zero, vec![track(events)])
}

fn meta_event(meta: meta::Event) -> Event {
    Event::Meta(meta)
}

/// A whole SysEx message and the first packet of a divided one.
fn complete_sysex(data: &[u8]) -> Event {
    Event::SysEx(common::complete_sysex(data))
}

fn first_packet(data: &[u8]) -> Event {
    Event::SysEx(common::first_packet(data))
}

/// What a read changed: a `meta::Opening` event of `track` at `at`, and what was done.
fn changed(
    track: usize,
    at: u64,
    opening: meta::Opening,
    placement: read::Placement,
) -> read::Change {
    read::Change::Opening {
        track,
        tick: Tick::new(at),
        opening,
        placement,
    }
}

/// What a malformed meta event holds: its type byte and data.
fn malformed(kind: u8, data: &[u8]) -> (u8, Vec<u8>) {
    (kind, data.to_vec())
}

fn kept(event: &Event) -> (u8, Vec<u8>) {
    let Event::Meta(meta::Event::Malformed(m)) = event else {
        panic!("a malformed meta event, not {event:?}");
    };
    (m.event_type(), m.data().to_vec())
}

fn tempo(bpm: f64) -> Event {
    meta_event(meta::Event::tempo(Bpm::new(bpm).unwrap()).unwrap())
}

fn one_note_track() -> Track {
    Track::new().note(
        Tick::new(0),
        Tick::new(10),
        MidiChannel::MIN,
        NoteNumber::new(60).unwrap(),
        U7::new(100).unwrap(),
    )
}

/// The body of the only track of `file`, from after its MTrk length, without
/// the default tempo and time signature it is written with.
fn body(file: &Smf) -> Vec<u8> {
    without_defaults(&encoded(file)[22..])
}

fn smpte_offset(h: u8, m: u8, s: u8, f: u8, rate: SmpteFrameRate, ff: u8) -> SmpteOffset {
    SmpteOffset::new(
        SmpteTimecode::new(h, m, s, f, rate).unwrap(),
        Subframes::new(ff).unwrap(),
    )
    .unwrap()
}

/// SMF 1.0 section 3.3: the hour byte is encoded as in MIDI Time Code, whose drop-frame count
/// skips frames 00 and 01 of each minute but every tenth (RP-013 p.10). An offset at a skipped
/// label cannot be made, and one in a file is kept as a malformed event.
///
/// Spec: smf/smpte-offset#3
#[test]
fn an_smpte_offset_at_a_skipped_drop_frame_label_is_refused() {
    for minutes in [1, 9, 11, 19, 59] {
        for frames in [0, 1] {
            let time =
                SmpteTimecode::new(1, minutes, 0, frames, SmpteFrameRate::Fps2997Df).unwrap();
            assert_eq!(SmpteOffset::new(time, Subframes::new(0).unwrap()), None);
            let data = [0x41, minutes, 0, frames, 0];
            let file = read(0, &[vec![meta(0, 0x54, &data)]]);
            assert_eq!(
                kept(&file.tracks()[0].events()[0].1),
                malformed(0x54, &data),
                "{minutes} {frames}"
            );
        }
    }
    for (minutes, frames) in [(0, 0), (10, 1), (50, 0), (1, 2)] {
        smpte_offset(1, minutes, 0, frames, SmpteFrameRate::Fps2997Df, 0);
    }
}
