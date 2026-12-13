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
use crate::support::{Division, RawEvent, build_smf, chunk_bodies};
use tutti_midi_file::{
    Layout, Lead, LeadRepair, LeadTrack, Meta, Pattern, ReadRepair, SmfDivision, SmfEvent,
    SmpteFractionalFrames, SmpteOffset, StandardMidiFile, SysEx, TextKind, Tick, Track,
    TracksError,
};
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{MidiChannel, U7};
use tutti_music::{SmpteFrameRate, SmpteTimecode};
use tutti_test_support::range_contract::{RangeContract, check_range_contract};
use tutti_units::{Beat, Bpm};

mod formats;
mod meta;
mod read_changes;

const TPQ: u16 = 480;
const BEAT: u32 = TPQ as u32;
const DIVISION: SmfDivision = SmfDivision::per_quarter(TPQ);

fn meta(delta: u32, kind: u8, data: &[u8]) -> RawEvent {
    let mut bytes = vec![0xFF, kind, data.len() as u8];
    bytes.extend_from_slice(data);
    RawEvent::new(delta, bytes)
}

fn read(format: u16, tracks: &[Vec<RawEvent>]) -> StandardMidiFile {
    read_bytes(build_smf(format, Division::Metrical(TPQ), tracks)).unwrap()
}

/// The three formats a file can be authored in.
#[derive(Clone, Copy)]
enum Format {
    Zero,
    One,
    Two,
}

fn smf(format: Format, mut tracks: Vec<Track>) -> Result<StandardMidiFile, TracksError> {
    match format {
        Format::Zero => crate::common::format0(DIVISION, tracks.remove(0)),
        Format::One => crate::common::format1(DIVISION, tracks),
        Format::Two => crate::common::format2(DIVISION, tracks),
    }
}

/// A format 0 file whose only track is `lead`.
fn lead(lead: LeadTrack) -> StandardMidiFile {
    StandardMidiFile::new(DIVISION, Layout::Format0(lead)).unwrap()
}

fn one(events: Vec<(u64, SmfEvent)>) -> Result<StandardMidiFile, TracksError> {
    smf(Format::Zero, vec![track(events)])
}

fn ev(meta: Meta) -> SmfEvent {
    SmfEvent::Meta(meta)
}

/// A whole SysEx message and the first packet of a divided one.
fn complete(data: &[u8]) -> SmfEvent {
    SmfEvent::SysEx(common::complete(data))
}

fn start(data: &[u8]) -> SmfEvent {
    SmfEvent::SysEx(common::start(data))
}

/// What a read changed: a `Lead` event of `track` at `at`, and what was done.
fn changed(track: usize, at: u64, lead: Lead, placement: LeadRepair) -> ReadRepair {
    ReadRepair::Lead {
        track,
        at: Tick::new(at),
        lead,
        placement,
    }
}

/// What a malformed meta event holds: its type byte and data.
fn malformed(kind: u8, data: &[u8]) -> (u8, Vec<u8>) {
    (kind, data.to_vec())
}

fn held(event: &SmfEvent) -> (u8, Vec<u8>) {
    let SmfEvent::Meta(Meta::Malformed(m)) = event else {
        panic!("a malformed meta event, not {event:?}");
    };
    (m.kind(), m.data().to_vec())
}

fn tempo(bpm: f64) -> SmfEvent {
    ev(Meta::tempo(Bpm::new(bpm).unwrap()).unwrap())
}

fn played() -> Track {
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
fn body(file: &StandardMidiFile) -> Vec<u8> {
    without_defaults(&encoded(file)[22..])
}

fn offset(h: u8, m: u8, s: u8, f: u8, rate: SmpteFrameRate, ff: u8) -> SmpteOffset {
    SmpteOffset::new(
        SmpteTimecode::new(h, m, s, f, rate).unwrap(),
        SmpteFractionalFrames::new(ff).unwrap(),
    )
    .unwrap()
}
