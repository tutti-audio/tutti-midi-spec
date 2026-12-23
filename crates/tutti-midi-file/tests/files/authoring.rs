//! Writing a file and playing one: the `Track` builder, the timeline a clip
//! plays, the typed refusals, and the byte-stream doors.
//!
//! The expected figures are written from the specifications (SMF 1.0 for the
//! tick grid and the SysEx event, M2-104 section 7.7 for SysEx7 packets), not
//! read back from the code under test.

use crate::common::{self, metrical, sequences, timeline};
use crate::common::{encoded, read_bytes};
use crate::support::{Division, RawEvent, smf_bytes};
use std::sync::Arc;
use tutti_midi_file::smf;
use tutti_midi_file::smf::sysex;

use tutti_midi_file::Smf;
use tutti_midi_file::events::OutOfOrderError;
use tutti_midi_file::smf::header::Format;
use tutti_midi_file::smf::meta::TextType;
use tutti_midi_file::smf::track::{Event, Track};
use tutti_midi_file::smf::{meta, timeline};
use tutti_midi_file::{MidiFile, Tick, midi_file};
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::Form;
use tutti_ump::utility::TicksPerQuarterNote;
use tutti_ump::{Group, Message, Ump};
use tutti_units::{Beat, Bpm};

const TPQ: u16 = 480;
const DIVISION: TicksPerQuarterNote = TicksPerQuarterNote::new(TPQ).unwrap();
const SMF_DIVISION: smf::header::Division = smf::header::Division::per_quarter_note(TPQ);

fn note_on(tick: u64, key: u8) -> (Tick, Event) {
    (
        Tick::new(tick),
        Event::Midi {
            channel: MidiChannel::MIN,
            message: tutti_midi1::channel_voice::Message::note_on(
                NoteNumber::new(key).unwrap(),
                U7::new(100).unwrap(),
            ),
        },
    )
}

fn file(tracks: Vec<Track>) -> Smf {
    let [track] = tracks.as_slice() else {
        return crate::common::format1(SMF_DIVISION, tracks).unwrap();
    };
    crate::common::format0(SMF_DIVISION, track.clone()).unwrap()
}

// ---- Tick ------------------------------------------------------------------

/// A tick is a count: `checked_add` and `ticks_since` move it by that many
/// ticks, and a quarter note is `ticks_per_quarter` of them.
#[test]
fn a_tick_moves_by_counts_and_a_quarter_is_the_division() {
    assert_eq!(Tick::new(1_000).checked_add(480), Some(Tick::new(1_480)));
    assert_eq!(
        Tick::new(1_480).checked_ticks_since(Tick::new(1_000)),
        Some(480)
    );
    assert_eq!(
        Tick::from_quarters(3, TicksPerQuarterNote::new(96).unwrap()),
        Some(Tick::new(288))
    );
    assert_eq!(
        Tick::new(720).to_beats(TicksPerQuarterNote::new(480).unwrap()),
        Beat::new(1.5)
    );
    let seven = Tick::from_quarters(7, DIVISION).unwrap();
    assert_eq!(seven.to_beats(DIVISION), Beat::new(7.0));
}

/// The ends of `u64` are not wrapped: an add past the last tick, a distance
/// to a later tick and a quarter count past it answer `None`.
#[test]
fn tick_arithmetic_past_the_ends_of_u64_is_none() {
    assert_eq!(
        Tick::new(u64::MAX).checked_add(0),
        Some(Tick::new(u64::MAX))
    );
    assert_eq!(Tick::new(u64::MAX).checked_add(1), None);
    assert_eq!(Tick::new(u64::MAX - 5).checked_add(6), None);
    assert_eq!(Tick::new(9).checked_ticks_since(Tick::new(10)), None);
    assert_eq!(Tick::new(10).checked_ticks_since(Tick::new(10)), Some(0));
    let two = TicksPerQuarterNote::new(2).unwrap();
    assert_eq!(
        Tick::from_quarters(u64::MAX / 2, two),
        Some(Tick::new(u64::MAX - 1))
    );
    assert_eq!(Tick::from_quarters(u64::MAX / 2 + 1, two), None);
}

// ---- the builder -----------------------------------------------------------

/// A note is a Note On at its start and a Note Off at its end on its channel, and
/// the track ends where the last event does.
#[test]
fn a_note_is_an_on_at_its_start_and_an_off_at_its_end() {
    let ch = MidiChannel::new(4).unwrap();
    let track = Track::new().note(
        Tick::new(100),
        Tick::new(150),
        ch,
        NoteNumber::new(60).unwrap(),
        U7::new(90).unwrap(),
    );
    assert_eq!(track.events().len(), 2);
    let (t0, e0) = &track.events()[0];
    let (t1, e1) = &track.events()[1];
    assert_eq!((*t0, *t1), (Tick::new(100), Tick::new(150)));
    assert!(matches!(
        e0,
        Event::Midi { channel, message: tutti_midi1::channel_voice::Message::NoteOn { note, velocity } }
            if *channel == ch && note.get() == 60 && velocity.get() == 90
    ));
    assert!(matches!(
        e1,
        Event::Midi { channel, message: tutti_midi1::channel_voice::Message::NoteOff { note, .. } }
            if *channel == ch && note.get() == 60
    ));
    assert_eq!(track.end_of_track(), Tick::new(150));
}

/// A note whose end is before its start is a note of no length, at the
/// start: its Note Off is never before its Note On.
#[test]
fn a_note_ending_before_it_starts_has_no_length() {
    let track = Track::new().note(
        Tick::new(100),
        Tick::new(40),
        MidiChannel::MIN,
        NoteNumber::new(60).unwrap(),
        U7::new(100).unwrap(),
    );
    let ticks: Vec<Tick> = track.events().iter().map(|(t, _)| *t).collect();
    assert_eq!(ticks, [Tick::new(100), Tick::new(100)]);
    assert_eq!(track.end_of_track(), Tick::new(100));
}

/// Notes added in any order, a chord and overlapping notes all leave the
/// events in non-decreasing tick order, which the file layer requires.
#[test]
fn notes_in_any_order_leave_the_events_in_tick_order() {
    let ch = MidiChannel::MIN;
    let note_number = |k| NoteNumber::new(k).unwrap();
    let track = Track::new()
        .note(
            Tick::new(480),
            Tick::new(960),
            ch,
            note_number(64),
            U7::new(100).unwrap(),
        )
        .note(
            Tick::new(0),
            Tick::new(960),
            ch,
            note_number(60),
            U7::new(100).unwrap(),
        ) // overlaps the first
        .note(
            Tick::new(0),
            Tick::new(480),
            ch,
            note_number(67),
            U7::new(100).unwrap(),
        ); // a chord with it
    let ticks: Vec<u64> = track.events().iter().map(|(t, _)| t.get()).collect();
    assert_eq!(ticks, [0, 0, 480, 480, 960, 960]);
    assert_eq!(track.end_of_track(), Tick::new(960));
    // And a file takes it as it is.
    crate::common::format0(SMF_DIVISION, track).unwrap();
}

/// `meta(tick, meta::Event::tempo(bpm))` is the one way to place a Set Tempo, and
/// like any meta event it is placed by tick.
#[test]
fn a_tempo_is_a_meta_event_at_its_tick() {
    let track = Track::new()
        .meta(Tick::new(960), meta::Event::text(TextType::Marker, "B"))
        .meta(
            Tick::new(0),
            meta::Event::tempo(Bpm::new(90.0).unwrap()).unwrap(),
        );
    assert_eq!(
        track.events(),
        [
            (
                Tick::new(0),
                Event::Meta(meta::Event::tempo(Bpm::new(90.0).unwrap()).unwrap())
            ),
            (
                Tick::new(960),
                Event::Meta(meta::Event::text(TextType::Marker, "B"))
            ),
        ]
    );
    assert_eq!(track.end_of_track(), Tick::new(960));
}

/// `push` appends: an event before the last is refused with both ticks, and
/// the track is as it was; at the same tick is allowed.
#[test]
fn push_refuses_an_event_before_the_last() {
    let track = Track::new()
        .push(
            Tick::new(10),
            Event::Midi {
                channel: MidiChannel::MIN,
                message: tutti_midi1::channel_voice::Message::note_on(
                    NoteNumber::new(60).unwrap(),
                    U7::new(1).unwrap(),
                ),
            },
        )
        .unwrap()
        .push(
            Tick::new(10),
            meta::Event::tempo(Bpm::new(100.0).unwrap()).unwrap(),
        )
        .unwrap();
    assert_eq!(track.events().len(), 2);
    assert_eq!(track.end_of_track(), Tick::new(10));
    let err = track
        .clone()
        .push(
            Tick::new(9),
            meta::Event::tempo(Bpm::new(100.0).unwrap()).unwrap(),
        )
        .unwrap_err();
    assert_eq!(
        err,
        OutOfOrderError {
            last: Tick::new(10),
            tick: Tick::new(9)
        }
    );
    assert!(err.to_string().contains("tick 9"), "{err}");
}

/// Collecting pairs puts them in tick order, stable: events at one tick keep
/// the order they were given in, so a Note Off before a Note On stays so.
#[test]
fn collecting_events_sorts_them_by_tick_keeping_ties_in_order() {
    let (a, b, c) = (note_on(480, 1), note_on(0, 2), note_on(480, 3));
    let track: Track = [a.clone(), b.clone(), c.clone()].into_iter().collect();
    assert_eq!(track.events(), [b.clone(), a.clone(), c.clone()]);
    assert_eq!(track.end_of_track(), Tick::new(480));
    // Extending an existing track merges into the same order.
    let mut more = Track::new().push(b.0, b.1.clone()).unwrap();
    more.extend([c.clone(), a.clone()]);
    assert_eq!(more.events(), [b, c, a]);
    assert_eq!(more.end_of_track(), Tick::new(480));
}

// ---- the timeline ----------------------------------------------------------

/// The timeline of an SMF is its messages as their packets at tick over
/// division beats, in tick order across tracks, with the tempo and text meta
/// events left out (the tempo is the file's map).
#[test]
fn the_timeline_is_the_messages_at_their_beats_and_not_the_meta_events() {
    let tempo_track = Track::new()
        .meta(
            Tick::new(0),
            meta::Event::tempo(Bpm::new(60.0).unwrap()).unwrap(),
        )
        .named("tempo");
    let notes = Track::new()
        .note(
            Tick::new(480),
            Tick::new(720),
            MidiChannel::MIN,
            NoteNumber::new(60).unwrap(),
            U7::new(100).unwrap(),
        )
        .note(
            Tick::new(0),
            Tick::new(120),
            MidiChannel::new(1).unwrap(),
            NoteNumber::new(62).unwrap(),
            U7::new(80).unwrap(),
        );
    let f = file(vec![tempo_track, notes]);
    let line: Vec<(Beat, Ump)> = timeline(&f).packets;
    let words = |ump: &Ump| ump.words()[0];
    let got: Vec<(f64, u32)> = line.iter().map(|(b, u)| (b.get(), words(u))).collect();
    // M2-104 7.3: type 2, group 0, status, channel, note, velocity.
    assert_eq!(
        got,
        [
            (0.0, 0x2091_3E50),  // channel 1, note 62, velocity 80
            (0.25, 0x2081_3E40), // its off, release 64
            (1.0, 0x2090_3C64),  // channel 0, note 60, velocity 100
            (1.5, 0x2080_3C40),
        ]
    );
}

/// A SysEx event goes out as its SysEx7 packets (M2-104 section 7.7) on
/// the first Group, all at the event's beat: ten payload bytes are a Start of six
/// and an End of four. A message with a byte of 128 or more is listed as dropped.
/// Spec: smf/track-chunks#19
#[test]
fn a_sysex_event_is_its_sysex7_packets_at_its_beat() {
    let mut whole = vec![0xF0, 11];
    whole.extend(1..=10u8);
    whole.push(0xF7);
    let f = read_bytes(smf_bytes(
        0,
        Division::Metrical(TPQ),
        &[vec![
            RawEvent::tempo(0, 500_000),
            RawEvent::new(960, whole),
            RawEvent::new(0, [0xF0, 2, 0x90, 0xF7]), // 8-bit data
        ]],
    ))
    .unwrap();
    let timeline = timeline(&f);
    assert_eq!(timeline.packets.len(), 2);
    assert!(timeline.packets.iter().all(|(b, _)| *b == Beat::new(2.0)));
    assert_eq!(
        sysex7(&timeline.packets),
        [
            (Beat::new(2.0), Form::Start, vec![1, 2, 3, 4, 5, 6]),
            (Beat::new(2.0), Form::End, vec![7, 8, 9, 10]),
        ]
    );
    // An `F0` event with an 8-bit byte is read as the escape of the bytes it
    // sends, which no SysEx7 packet holds.
    assert_eq!(
        timeline.dropped,
        [(
            Beat::new(2.0),
            Event::SysEx(sysex::Event::Escape(vec![0xF0, 0x90, 0xF7].into())),
            timeline::Dropped::BareEscape
        ),]
    );
}

/// The SysEx7 packets of a timeline as `(beat, status, data)`.
fn sysex7(packets: &[(Beat, Ump)]) -> Vec<(Beat, Form, Vec<u8>)> {
    packets
        .iter()
        .map(|(beat, u)| match u.decode() {
            Ok(Message::SysEx7(group, p)) => {
                assert_eq!(group, Group::MIN);
                (*beat, p.form(), p.bytes().to_vec())
            }
            other => panic!("not SysEx7: {other:?}"),
        })
        .collect()
}

/// SMF 1.0 section 3.2's example: `F0 03 43 12 00`, 200 ticks, `F7 06 43 12 00
/// 43 12 00`, 100 ticks, `F7 04 43 12 00 F7` is the bytes `F0 43 12 00`, then
/// `43 12 00 43 12 00`, then `43 12 00 F7`. Each part is a SysEx7 packet of its
/// own at its own beat (M2-104 section 7.7: Start, Continue, End), and the
/// message's `F0` and `F7` are not in the packets.
/// Spec: smf/track-chunks#15, smf/track-chunks#16, smf/track-chunks#17
#[test]
fn a_divided_sysex_is_a_start_continues_and_an_end_each_at_its_events_beat() {
    let track = Track::new()
        .push(
            Tick::new(0),
            Event::SysEx(common::first_packet(&[0x43, 0x12, 0x00])),
        )
        .unwrap()
        .push(
            Tick::new(200),
            Event::SysEx(sysex::Event::Escape(
                vec![0x43, 0x12, 0x00, 0x43, 0x12, 0x00].into(),
            )),
        )
        .unwrap()
        .push(
            Tick::new(300),
            Event::SysEx(sysex::Event::Escape(vec![0x43, 0x12, 0x00, 0xF7].into())),
        )
        .unwrap();
    let f = file(vec![track]);
    let timeline = timeline(&f);
    assert!(timeline.dropped.is_empty());
    let beat = |ticks: f64| Beat::new(ticks / f64::from(TPQ));
    assert_eq!(
        sysex7(&timeline.packets),
        [
            (beat(0.0), Form::Start, vec![0x43, 0x12, 0x00]),
            (
                beat(200.0),
                Form::Continue,
                vec![0x43, 0x12, 0x00, 0x43, 0x12, 0x00]
            ),
            (beat(300.0), Form::End, vec![0x43, 0x12, 0x00]),
        ]
    );
}

/// A part of more than six bytes is several packets at its event's beat, and a
/// meta event between the parts does not end the message.
#[test]
fn a_divided_sysex_part_over_six_bytes_is_several_packets_and_a_meta_event_may_intervene() {
    let part: Vec<u8> = (1..=8).collect();
    let track = Track::new()
        .push(
            Tick::new(0),
            Event::SysEx(common::first_packet(&part.clone())),
        )
        .unwrap()
        .push(Tick::new(10), meta::Event::text(TextType::Marker, "m"))
        .unwrap()
        .push(
            Tick::new(20),
            Event::SysEx(sysex::Event::Escape(vec![9, 0xF7].into())),
        )
        .unwrap();
    let timeline = timeline(&file(vec![track]));
    let beat = |ticks: f64| Beat::new(ticks / f64::from(TPQ));
    assert_eq!(
        sysex7(&timeline.packets),
        [
            (beat(0.0), Form::Start, vec![1, 2, 3, 4, 5, 6]),
            (beat(0.0), Form::Continue, vec![7, 8]),
            (beat(20.0), Form::End, vec![9]),
        ]
    );
}

/// SMF 1.0 section 3.2: an `F7` event with no `F0` before it is an escape of
/// arbitrary bytes, which no SysEx7 packet holds, and it is reported; a divided
/// message with a transmittable event of another track between its parts is
/// reported whole and its parts send nothing.
/// Spec: smf/track-chunks#20, smf/track-chunks#21
#[test]
fn a_bare_escape_and_an_unfinished_divided_message_are_dropped_and_listed() {
    let escape = Event::SysEx(sysex::Event::Escape(vec![0xF3, 0x01].into()));
    let first = Event::SysEx(common::first_packet(&[1, 2]));
    let second = Event::SysEx(sysex::Event::Escape(vec![3, 0xF7].into()));
    let f = read_bytes(smf_bytes(
        1,
        Division::Metrical(TPQ),
        &[
            vec![
                RawEvent::new(0, [0xF7, 2, 0xF3, 0x01]),
                RawEvent::new(10, [0xF0, 2, 1, 2]),
                RawEvent::new(20, [0xF7, 2, 3, 0xF7]),
            ],
            vec![RawEvent::note_on(15, 0, 60, 100)],
        ],
    ))
    .unwrap();
    let timeline = timeline(&f);
    // The note is the only packet; the `F7` after it has no `F0` open.
    assert_eq!(timeline.packets.len(), 1);
    let beat = |ticks: f64| Beat::new(ticks / f64::from(TPQ));
    assert_eq!(
        timeline.dropped,
        [
            (beat(0.0), escape, timeline::Dropped::BareEscape),
            (beat(10.0), first, timeline::Dropped::Unfinished),
            (beat(30.0), second, timeline::Dropped::BareEscape),
        ]
    );
}

/// A format 2 file has no one timeline; each of its sequences has its own, on
/// its own division.
#[test]
fn a_format_2_file_has_no_metrical_view_but_each_track_has_a_timeline() {
    let a = Track::new().note(
        Tick::new(480),
        Tick::new(960),
        MidiChannel::MIN,
        NoteNumber::new(60).unwrap(),
        U7::new(100).unwrap(),
    );
    let f = crate::common::format2(SMF_DIVISION, vec![a, Track::new()]).unwrap();
    assert!(matches!(f.format(), Format::Format2 { .. }));
    let smf::header::Division::Metrical(ticks) = sequences(&f)[0].division() else {
        panic!("a metrical file");
    };
    let beats: Vec<Beat> = f.tracks()[0]
        .timeline(ticks.into())
        .packets
        .into_iter()
        .map(|(b, _)| b)
        .collect();
    assert_eq!(beats, [Beat::new(1.0), Beat::new(2.0)]);
}

/// A divided message with a byte of 128 or more is dropped whole, each part
/// listed as `NotSevenBit`.
#[test]
fn an_eight_bit_divided_message_is_listed() {
    let part = Event::SysEx(common::first_packet(&[1]));
    let end = Event::SysEx(sysex::Event::Escape(vec![0x90, 0xF7].into()));
    let track = Track::new()
        .push(Tick::new(0), part.clone())
        .unwrap()
        .push(Tick::new(10), end.clone())
        .unwrap();
    let timeline = timeline(&file(vec![track]));
    assert!(timeline.packets.is_empty());
    let beat = |ticks: f64| Beat::new(ticks / f64::from(TPQ));
    assert_eq!(
        timeline.dropped,
        [
            (beat(0.0), part, timeline::Dropped::NotSevenBit),
            (beat(10.0), end, timeline::Dropped::NotSevenBit),
        ]
    );
}

// ---- the tempo map ---------------------------------------------------------

/// The tempo map is shared, not copied: a clone of the file hands out the
/// one map.
#[test]
fn the_tempo_map_is_one_shared_value() {
    let f = file(vec![Track::new().meta(
        Tick::new(0),
        meta::Event::tempo(Bpm::new(75.0).unwrap()).unwrap(),
    )]);
    let again = f.clone();
    assert!(Arc::ptr_eq(
        metrical(&f).tempo_map(),
        metrical(&again).tempo_map()
    ));
    assert_eq!(
        metrical(&f).tempo_map().tempo_at(Beat::ZERO),
        Bpm::new(75.0).unwrap()
    );
}

// ---- typed refusals --------------------------------------------------------

/// Each rule a track list breaks is its own variant, with the track and the
/// tick that broke it.
#[test]
fn a_refused_track_list_names_the_rule_and_where() {
    let config = |r: Result<Smf, smf::read::BuildError>| r.expect_err("the list is refused");
    assert_eq!(
        config(crate::common::format2(SMF_DIVISION, vec![])),
        smf::read::BuildError::NoTracks
    );
}

// ---- bytes in and out ------------------------------------------------------

/// A byte slice reads back the file `write` gives.
#[test]
fn a_file_round_trips_through_a_slice() {
    let f = file(vec![
        Track::new()
            .meta(
                Tick::new(0),
                meta::Event::tempo(Bpm::new(100.0).unwrap()).unwrap(),
            )
            .note(
                Tick::new(0),
                Tick::new(480),
                MidiChannel::MIN,
                NoteNumber::new(60).unwrap(),
                U7::new(100).unwrap(),
            ),
    ]);
    let out = encoded(&f);
    assert_eq!(read_bytes(&out).unwrap(), f);
    // Bytes of neither container are refused.
    assert!(matches!(
        MidiFile::from_bytes(b"RIFF...."),
        Err(midi_file::ReadError::Unrecognized)
    ));
}

/// Two Set Tempos at one tick are both kept, in the order added, and neither is
/// refused: an SMF may hold any number of them, and the later one governs the
/// tempo map (the reader's rule, so a file written and read back agrees).
#[test]
fn two_tempos_on_one_tick_are_kept_and_the_later_governs() {
    let track = Track::new()
        .meta(
            Tick::new(0),
            meta::Event::tempo(Bpm::new(90.0).unwrap()).unwrap(),
        )
        .meta(
            Tick::new(0),
            meta::Event::tempo(Bpm::new(60.0).unwrap()).unwrap(),
        );
    assert_eq!(
        track.events(),
        [
            (
                Tick::new(0),
                Event::Meta(meta::Event::tempo(Bpm::new(90.0).unwrap()).unwrap())
            ),
            (
                Tick::new(0),
                Event::Meta(meta::Event::tempo(Bpm::new(60.0).unwrap()).unwrap())
            ),
        ]
    );
    let file = crate::common::format0(smf::header::Division::per_quarter_note(480), track).unwrap();
    assert_eq!(
        metrical(&file).tempo_map().tempo_at(Beat::ZERO),
        Bpm::new(60.0).unwrap()
    );
}

/// `format()` is the value `Smf::new` takes: a file rebuilt from its own
/// division and format is the file, in each of the three formats and for a
/// format word above 2, which stays in `Format2`'s `undefined`.
#[test]
fn a_files_format_rebuilds_the_file() {
    let built = [
        common::format0(smf::header::Division::per_quarter_note(96), Track::new()).unwrap(),
        common::format1(
            smf::header::Division::per_quarter_note(96),
            vec![Track::new(), Track::new()],
        )
        .unwrap(),
        common::format2(
            smf::header::Division::per_quarter_note(96),
            vec![Track::new(), Track::new()],
        )
        .unwrap(),
        read_bytes(smf_bytes(3, Division::Metrical(96), &[vec![], vec![]])).unwrap(),
    ];
    for file in built {
        let rebuilt = Smf::new(file.division(), file.format()).unwrap();
        assert_eq!(rebuilt, file);
        assert_eq!(encoded(&rebuilt), encoded(&file));
    }
    let undefined = read_bytes(smf_bytes(7, Division::Metrical(96), &[vec![]])).unwrap();
    let Format::Format2 { unknown, .. } = undefined.format() else {
        panic!("a format word above 2 is read as format 2");
    };
    assert_eq!(unknown.map(|word| word.get()), Some(7));
}
