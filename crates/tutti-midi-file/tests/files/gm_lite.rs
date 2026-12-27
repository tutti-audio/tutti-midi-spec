//! General MIDI Lite files (RP-033 section 5), from bytes written out here.

use tutti_midi_file::smf::gm_lite;
use tutti_midi_file::smf::read::{ParseError, ReadError};
use tutti_midi_file::{Smf, Tick};

/// 96 ticks per quarter note.
const DIVISION: [u8; 2] = [0x00, 0x60];
const END_OF_TRACK: [u8; 4] = [0x00, 0xFF, 0x2F, 0x00];
/// Time Signature 1/4.
const ONE_FOUR: [u8; 8] = [0x00, 0xFF, 0x58, 0x04, 0x01, 0x02, 0x24, 0x08];
/// Set Tempo, 240 beats per minute.
const TEMPO_240: [u8; 7] = [0x00, 0xFF, 0x51, 0x03, 0x03, 0xD0, 0x90];
/// GM1 System On.
const SYSTEM_ON: [u8; 8] = [0x00, 0xF0, 0x05, 0x7E, 0x7F, 0x09, 0x01, 0xF7];
const NOTE: [u8; 8] = [0x00, 0x90, 0x3C, 0x64, 0x60, 0x80, 0x3C, 0x40];

fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut bytes = kind.to_vec();
    bytes.extend(u32::try_from(body.len()).unwrap().to_be_bytes());
    bytes.extend(body);
    bytes
}

fn header(format: u16, tracks: u16, division: [u8; 2]) -> Vec<u8> {
    let body = [format.to_be_bytes(), tracks.to_be_bytes(), division].concat();
    chunk(b"MThd", &body)
}

fn file(events: &[&[u8]]) -> Vec<u8> {
    let track = chunk(b"MTrk", &events.concat());
    [header(0, 1, DIVISION), track].concat()
}

/// Section 5.1.1: the chunks are found, and are as long as they say, whatever is around them.
///
/// Spec: rp-033/5.1.1#1
#[test]
fn bytes_around_the_chunks_are_skipped() {
    let track = chunk(b"MTrk", &[&NOTE[..], &END_OF_TRACK].concat());
    let plain = [header(0, 1, DIVISION), track.clone()].concat();
    let wrapped = [
        &b"RIFF\x01\x02"[..],
        &header(0, 1, DIVISION),
        b"\x00\x00\x00",
        &track,
        b"trailing",
    ]
    .concat();
    assert!(Smf::from_bytes(&wrapped).is_err());
    let read = gm_lite::File::from_bytes(&wrapped).unwrap();
    assert_eq!(read.as_smf(), &Smf::from_bytes(&plain).unwrap());
    assert_eq!(read.as_smf().tracks()[0].notes().count(), 1);
}

/// Section 5.1.2: the chunk type, a length of 6, format 0 and one track.
///
/// Spec: rp-033/5.1.2#1
#[test]
fn a_header_that_is_not_as_given_is_refused_by_name() {
    let track = chunk(b"MTrk", &END_OF_TRACK);
    let read = |head: Vec<u8>| gm_lite::File::from_bytes(&[head, track.clone()].concat()).err();
    assert_eq!(
        read(chunk(b"MThd", &[0, 0, 0, 1, 0x00, 0x60, 0, 0])),
        Some(gm_lite::ReadError::HeaderLength { length: 8 })
    );
    assert_eq!(
        read(chunk(b"MThd", &[0, 0, 0, 1])),
        Some(gm_lite::ReadError::HeaderLength { length: 4 })
    );
    assert_eq!(
        read(header(1, 1, DIVISION)),
        Some(gm_lite::ReadError::Format { format: 1 })
    );
    assert_eq!(
        read(header(0, 2, DIVISION)),
        Some(gm_lite::ReadError::TrackCount { tracks: 2 })
    );
    assert_eq!(
        read(chunk(b"MTxx", &[0, 0, 0, 1, 0x00, 0x60])),
        Some(gm_lite::ReadError::Smf(ReadError::Parse {
            track: None,
            offset: 0,
            error: ParseError::MissingHeaderChunk,
        }))
    );
    assert_eq!(read(header(0, 1, DIVISION)), None);
}

/// Section 5.1.2.1: metrical time only.
///
/// Spec: rp-033/5.1.2#2
#[test]
fn a_time_code_division_is_refused() {
    // 25 frames a second, 40 ticks a frame.
    let bytes = [header(0, 1, [0xE7, 0x28]), chunk(b"MTrk", &END_OF_TRACK)].concat();
    assert!(Smf::from_bytes(&bytes).is_ok());
    assert_eq!(
        gm_lite::File::from_bytes(&bytes).err(),
        Some(gm_lite::ReadError::SmpteDivision)
    );
}

/// Section 5.1.3.1: what the track chunk holds past End of Track is invalid, so it is not read,
/// well formed or not.
///
/// Spec: rp-033/5.1.3#1
#[test]
fn bytes_after_the_end_of_track_are_not_read() {
    for tail in [&NOTE[..], &[0xFF, 0xFF, 0xFF, 0xFF, 0xFF]] {
        let bytes = file(&[&NOTE, &END_OF_TRACK, tail]);
        assert!(Smf::from_bytes(&bytes).is_err());
        let read = gm_lite::File::from_bytes(&bytes).unwrap();
        let track = &read.as_smf().tracks()[0];
        assert_eq!(track.notes().count(), 1);
        assert_eq!(track.end_of_track(), Tick::new(96));
    }
}

/// Section 5.3.1: 1/4, tempo 240 and GM1 System On at the first tick, in any order; the bar is
/// one beat. Without one of them the file has none.
///
/// Spec: rp-033/5.3.1#1
#[test]
fn a_set_up_bar_is_three_events_at_the_first_tick() {
    let bar = |events: &[&[u8]]| {
        let mut events = events.to_vec();
        events.push(&END_OF_TRACK);
        let read = gm_lite::File::from_bytes(&file(&events)).unwrap();
        read.set_up_bar().map(|bar| bar.end())
    };
    let end = Some(Tick::new(96));
    assert_eq!(bar(&[&ONE_FOUR, &TEMPO_240, &SYSTEM_ON]), end);
    assert_eq!(bar(&[&SYSTEM_ON, &TEMPO_240, &ONE_FOUR, &NOTE]), end);
    assert_eq!(bar(&[&TEMPO_240, &SYSTEM_ON]), None);
    assert_eq!(bar(&[&ONE_FOUR, &SYSTEM_ON]), None);
    assert_eq!(bar(&[&ONE_FOUR, &TEMPO_240]), None);
    // One of the three after the first tick.
    let mut late = SYSTEM_ON;
    late[0] = 0x01;
    assert_eq!(bar(&[&ONE_FOUR, &TEMPO_240, &late]), None);
}
