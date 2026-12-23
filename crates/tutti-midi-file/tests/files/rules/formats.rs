use super::*;
use tutti_midi_file::smf;

// ---- formats ----------------------------------------------------------------

/// In a format 1 file the tempo map (Set Tempo and Time Signature) is the first
/// track: a writer refuses it in another track, a format 2 file has one in each
/// pattern, and a reader keeps a file with it elsewhere and its tempo map pools
/// every track.
/// Spec: smf/formats#7, smf/formats#9, smf/formats#14
#[test]
fn a_format_1_tempo_map_is_the_first_track() {
    let time = meta_event(meta::Event::TimeSignature(smf::meta::TimeSignature {
        numerator: 3,
        denominator_power: 2,
        midi_clocks_per_metronome_click: 24,
        thirty_second_notes_per_midi_quarter_note: 8,
        extra: Box::default(),
    }));
    let tracks = |event: Event| vec![one_note_track(), track(vec![(480, event)])];
    for event in [tempo(90.0), time] {
        assert_eq!(
            smf(FileFormat::One, tracks(event.clone())).map(drop),
            Err(smf::read::BuildError::TempoMapNotInFirstTrack {
                track: 1,
                tick: Tick::new(480)
            })
        );
        assert!(smf(FileFormat::Two, tracks(event)).is_ok());
    }
    let first = vec![track(vec![(0, tempo(90.0))]), one_note_track()];
    assert!(smf(FileFormat::One, first).is_ok());
    let kept = read(
        1,
        &[
            vec![RawEvent::note_on(0, 0, 60, 100)],
            vec![RawEvent::tempo(0, 1_000_000)],
        ],
    );
    assert_eq!(
        metrical(&kept).tempo_map().tempo_at(Beat::ZERO),
        Bpm::new(60.0).unwrap()
    );
}

/// In a format 0 file the tempo is scattered through the one track, and the tempo
/// map is the tempo events and none of what is between them.
/// Spec: smf/formats#8
#[test]
fn a_format_0_tempo_map_is_the_scattered_tempos() {
    let file = read(
        0,
        &[vec![
            RawEvent::tempo(0, 500_000),
            RawEvent::note_on(BEAT, 0, 60, 100),
            RawEvent::tempo(BEAT, 1_000_000),
            RawEvent::note_off(BEAT, 0, 60, 0),
            RawEvent::time_signature(BEAT, 3, 2),
            RawEvent::tempo(BEAT, 250_000),
        ]],
    );
    let map = metrical(&file).tempo_map().clone();
    assert_eq!(map.points().len(), 3);
    let tempo_at_beat = |beat| map.tempo_at(Beat::new(beat));
    assert_eq!(
        (tempo_at_beat(0.5), tempo_at_beat(2.5), tempo_at_beat(5.5)),
        (
            Bpm::new(120.0).unwrap(),
            Bpm::new(60.0).unwrap(),
            Bpm::new(240.0).unwrap()
        )
    );
}

/// A format 0 file with no tempo or time signature is written with the defaults
/// at the start of its track, before the events it has.
/// Spec: smf/formats#11, smf/formats#13
#[test]
fn a_format_0_file_is_written_with_tempo_and_time_signature_first() {
    let bodies = chunk_bodies(&encoded(
        &smf(FileFormat::Zero, vec![one_note_track()]).unwrap(),
    ));
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0][..15], DEFAULTS);
    assert_eq!(bodies[0][15..19], [0x00, 0x90, 60, 100]);
}

/// A format 1 file's tempo and time signature are written at the start of its
/// first track and in no other.
/// Spec: smf/formats#11, smf/formats#14
#[test]
fn a_format_1_file_is_written_with_tempo_and_time_signature_in_the_first_track() {
    let bodies = chunk_bodies(&encoded(
        &smf(FileFormat::One, vec![one_note_track(), one_note_track()]).unwrap(),
    ));
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[0][..15], DEFAULTS);
    assert_eq!(bodies[1][..4], [0x00, 0x90, 60, 100]);
}

/// Each pattern of a format 2 file is written with its own tempo and time
/// signature at its start.
/// Spec: smf/formats#11, smf/formats#15
#[test]
fn a_format_2_file_is_written_with_tempo_and_time_signature_in_each_pattern() {
    let bodies = chunk_bodies(&encoded(
        &smf(FileFormat::Two, vec![one_note_track(), one_note_track()]).unwrap(),
    ));
    assert_eq!(bodies.len(), 2);
    for body in &bodies {
        assert_eq!(body[..15], DEFAULTS);
        assert_eq!(body[15..19], [0x00, 0x90, 60, 100]);
    }
}

/// A tempo or time signature the track has at tick 0 stays, and only the
/// missing one is added after it and after the lead's own events.
/// Spec: smf/formats#11
#[test]
fn a_given_tempo_stays_and_the_missing_time_signature_joins_it() {
    let given = Track::new().meta(
        Tick::new(0),
        meta::Event::tempo(Bpm::new(90.0).unwrap()).unwrap(),
    );
    let bodies = chunk_bodies(&encoded(&format0_smf(
        FirstTrack::new(given).copyright_notice("c"),
    )));
    // The copyright first, then the 90 BPM (666 667 us), then the signature.
    let mut expected = vec![
        0x00, 0xFF, 0x02, 0x01, b'c', 0x00, 0xFF, 0x51, 0x03, 0x0A, 0x2C, 0x2B,
    ];
    expected.extend_from_slice(&DEFAULTS[7..]);
    assert_eq!(bodies[0][..expected.len()], expected[..]);
}

/// A file read without a tempo or time signature is given the defaults at the
/// start of the track that holds them, and each is listed; one that has both
/// is not changed, and one with only a tempo is given only the signature.
/// Spec: smf/formats#11, smf/formats#12
#[test]
fn a_read_file_without_tempo_and_time_signature_is_given_the_defaults() {
    let note = |delta| vec![RawEvent::note_on(delta, 0, 60, 100)];
    let head = |file: &Smf, track: usize| -> Vec<Event> {
        let events = file.tracks()[track].events();
        events.iter().take(2).map(|(_, e)| e.clone()).collect()
    };
    let signature = Event::Meta(meta::Event::TimeSignature(smf::meta::TimeSignature {
        numerator: 4,
        denominator_power: 2,
        midi_clocks_per_metronome_click: 24,
        thirty_second_notes_per_midi_quarter_note: 8,
        extra: Box::default(),
    }));
    let defaults = vec![tempo(120.0), signature];
    let both = |track: usize| {
        [
            read::Change::DefaultTempo { track },
            read::Change::DefaultTimeSignature { track },
        ]
    };

    let zero = read(0, &[note(0)]);
    assert_eq!(head(&zero, 0), defaults);
    assert_eq!(zero.read_changes(), both(0));

    let one = read(1, &[note(0), note(0)]);
    assert_eq!(head(&one, 0), defaults);
    assert_eq!(one.tracks()[1].events().len(), 1);
    assert_eq!(one.read_changes(), both(0));

    let two = read(2, &[note(0), note(0)]);
    assert_eq!((head(&two, 0), head(&two, 1)), (defaults.clone(), defaults));
    assert_eq!(two.read_changes(), [both(0), both(1)].concat());

    // A format above 2 is read as format 2: each track its own pattern.
    let three = read(3, &[note(0), note(0)]);
    assert_eq!(three.read_changes(), [both(0), both(1)].concat());

    let tempo_only = read(0, &[vec![RawEvent::tempo(0, 1_000_000)]]);
    assert_eq!(
        tempo_only.read_changes(),
        [read::Change::DefaultTimeSignature { track: 0 }]
    );
    let given = read(
        0,
        &[vec![
            RawEvent::tempo(0, 500_000),
            RawEvent::time_signature(0, 3, 2),
        ]],
    );
    assert!(given.read_changes().is_empty());
}

/// The tracks of a format 0 or 1 file share one timeline, so a tempo or time
/// signature at tick 0 of any track is the file's: no default is added in the
/// first track and none is reported. A format 2 pattern does not borrow one.
/// Spec: smf/formats#11
#[test]
fn a_tempo_or_time_signature_in_any_track_of_a_shared_timeline_is_the_files() {
    let note = || vec![RawEvent::note_on(0, 0, 60, 100)];
    let tempo_here = || vec![RawEvent::tempo(0, 1_000_000)];
    let meter_here = || vec![RawEvent::time_signature(0, 3, 2)];
    let tempo_in_second = read(1, &[note(), tempo_here()]);
    assert_eq!(
        tempo_in_second.read_changes(),
        [read::Change::DefaultTimeSignature { track: 0 }]
    );
    assert!(
        !tempo_in_second.tracks()[0]
            .events()
            .iter()
            .any(|(_, e)| matches!(
                e,
                Event::Meta(meta::Event::SetTempo(smf::meta::SetTempo { .. }))
            ))
    );
    let meter_in_third = read(1, &[note(), note(), meter_here()]);
    assert_eq!(
        meter_in_third.read_changes(),
        [read::Change::DefaultTempo { track: 0 }]
    );
    assert!(
        !meter_in_third.tracks()[0]
            .events()
            .iter()
            .any(|(_, e)| matches!(
                e,
                Event::Meta(meta::Event::TimeSignature(smf::meta::TimeSignature { .. }))
            ))
    );
    let both = read(0, &[tempo_here().into_iter().chain(meter_here()).collect()]);
    assert!(both.read_changes().is_empty());
    let pattern = read(2, &[note(), tempo_here()]);
    assert_eq!(
        pattern.read_changes(),
        [
            read::Change::DefaultTempo { track: 0 },
            read::Change::DefaultTimeSignature { track: 0 },
            read::Change::DefaultTimeSignature { track: 1 },
        ]
    );
}
