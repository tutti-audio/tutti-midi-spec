//! An SMF's division word and format word (SMF 1.0 section 2.1): SMPTE time,
//! a metrical division, and a format the specification leaves undefined.

use crate::common::{encoded, read_bytes};
use crate::common::{sequence, sequences};
use crate::support::{Division, RawEvent, smf_bytes};
use tutti_midi_file::Smf;
use tutti_midi_file::Tick;
use tutti_midi_file::smf;
use tutti_midi_file::smf::header::{
    Format, FrameRate, TicksPerFrame, TicksPerQuarterNote, UnknownFormat,
};
use tutti_midi_file::smf::meta::MicrosecondsPerQuarterNote;
use tutti_midi_file::smf::track::Event;
use tutti_midi_file::smf::{Time, meta, to_clip};
use tutti_music::SmpteFrameRate;
use tutti_tempo::TempoMap;
use tutti_test_support::range_contract::{RangeContract, check_range_contract};
use tutti_units::Seconds;
use tutti_units::{Beat, Bpm};

fn read(bytes: &[u8]) -> Smf {
    read_bytes(bytes).expect("reads")
}

/// The sequence of one timeline of `file`, an SMPTE file.
fn smpte(file: &Smf) -> smf::Sequence<'_> {
    let sequence = sequence(file);
    assert!(matches!(sequence.time(), Time::Smpte(_)));
    sequence
}

/// A format 0 file of one note at `division`.
fn one_note(division: Division) -> Vec<u8> {
    smf_bytes(0, division, &[vec![RawEvent::note_on(0, 0, 60, 100)]])
}

/// The two division bytes of a header (offset 12 of the file).
fn division_bytes(bytes: &[u8]) -> [u8; 2] {
    [bytes[12], bytes[13]]
}

/// SMF 1.0 section 2.1: with bit 15 set, bits 14 to 8 are -24, -25, -29 or -30
/// in two's complement and the low byte is the resolution in a frame. The
/// specification's own words: 25 frames a second at 40 a frame is the
/// millisecond file (`E7 28`), and 30 frames at bit resolution (80) is `E250`.
/// -29 is 30 drop frame, 29.97.
/// Spec: smf/header-chunk#11, smf/header-chunk#12, smf/header-chunk#14, smf/header-chunk#15, smf/header-chunk#16, smf/header-chunk#17, smf/header-chunk#18
#[test]
fn a_division_word_with_its_top_bit_set_is_a_frame_rate_and_ticks_per_frame() {
    for (word, fps, ticks_per_frame) in [
        ([0xE7, 0x28], FrameRate::Fps25, 40),
        ([0xE2, 0x50], FrameRate::Fps30, 80),
        ([0xE8, 0x04], FrameRate::Fps24, 4),
        ([0xE3, 0x64], FrameRate::Fps2997Df, 100),
    ] {
        let bytes = one_note(Division::Smpte {
            fps: i8::from_be_bytes([word[0]]),
            ticks_per_frame: word[1],
        });
        assert_eq!(division_bytes(&bytes), word);
        let file = read(&bytes);
        let division = smf::header::Division::Smpte {
            frames_per_second: fps,
            ticks_per_frame: TicksPerFrame::new(ticks_per_frame).unwrap(),
        };
        assert_eq!(file.division(), division, "{word:02X?}");
        assert_eq!(division.word(), u16::from_be_bytes(word));
        // A write gives the division word back.
        assert_eq!(division_bytes(&encoded(&file)), word);
        assert_eq!(read(&encoded(&file)), file);
    }
}

/// A metrical word keeps its 15 bits and writes back as it was.
/// Spec: smf/header-chunk#11, smf/header-chunk#12, smf/header-chunk#13
#[test]
fn a_division_word_with_its_top_bit_clear_is_ticks_per_quarter() {
    for tpq in [1u16, 96, 480, 0x7FFF] {
        let file = read(&one_note(Division::Metrical(tpq)));
        assert_eq!(
            file.division(),
            smf::header::Division::per_quarter_note(tpq)
        );
        assert_eq!(division_bytes(&encoded(&file)), tpq.to_be_bytes());
    }
}

/// A frame rate that is none of -24, -25, -29 and -30, and a resolution of zero,
/// are not divisions.
/// Spec: smf/header-chunk#15
#[test]
fn a_division_with_a_foreign_frame_rate_or_no_resolution_is_refused() {
    for (fps, ticks_per_frame, error) in [
        (-23, 40, smf::read::ParseError::InvalidFrameRate),
        (-26, 40, smf::read::ParseError::InvalidFrameRate),
        (-28, 40, smf::read::ParseError::InvalidFrameRate),
        (-31, 40, smf::read::ParseError::InvalidFrameRate),
        (-128, 40, smf::read::ParseError::InvalidFrameRate),
        (-25, 0, smf::read::ParseError::ZeroTicksPerFrame),
    ] {
        let bytes = one_note(Division::Smpte {
            fps,
            ticks_per_frame,
        });
        assert!(
            matches!(
                read_bytes(&bytes),
                Err(smf::read::ReadError::Parse { track: None, offset: 0, error: c }) if c == error
            ),
            "{fps} x {ticks_per_frame}"
        );
    }
}

/// A tick of an SMPTE file is `1 / (frames per second * ticks per frame)`
/// seconds. 25 x 40 is 1000 ticks a second (the specification's millisecond
/// file); 24 x 4 is 96; 30 x 80 is 2400.
/// Spec: smf/header-chunk#14
#[test]
fn an_smpte_tick_is_a_fixed_fraction_of_a_second() {
    for (fps, ticks_per_frame, ticks_per_second) in
        [(-25, 40, 1_000u64), (-24, 4, 96), (-30, 80, 2_400)]
    {
        let file = read(&one_note(Division::Smpte {
            fps,
            ticks_per_frame,
        }));
        assert_eq!(smpte(&file).time().seconds_at(Tick::new(0)), Seconds::ZERO);
        assert_eq!(
            smpte(&file).time().seconds_at(Tick::new(ticks_per_second)),
            Seconds::new(1.0)
        );
        assert_eq!(
            smpte(&file)
                .time()
                .seconds_at(Tick::new(3 * ticks_per_second)),
            Seconds::new(3.0)
        );
        assert_eq!(
            smpte(&file)
                .time()
                .seconds_at(Tick::new(ticks_per_second / 2)),
            Seconds::new(0.5),
            "{fps} x {ticks_per_frame}"
        );
    }
    let millis = read(&one_note(Division::Smpte {
        fps: -25,
        ticks_per_frame: 40,
    }));
    assert_eq!(
        smpte(&millis).time().seconds_at(Tick::new(2_500)),
        Seconds::new(2.5)
    );
}

/// -29 is 29.97 frames a second, exactly 30000/1001: 30000 frames last 1001
/// seconds, so at 4 ticks a frame 120000 ticks are 1001 s, where 30 fps would
/// say 1000.
/// Spec: smf/header-chunk#15
#[test]
fn the_drop_frame_rate_is_30000_over_1001() {
    let file = read(&one_note(Division::Smpte {
        fps: -29,
        ticks_per_frame: 4,
    }));
    assert_eq!(
        smpte(&file).time().seconds_at(Tick::new(120_000)),
        Seconds::new(1_001.0)
    );
    assert_eq!(
        smpte(&file).time().seconds_at(Tick::new(240_000)),
        Seconds::new(2_002.0)
    );
}

/// The events of an SMPTE file are at seconds, and a Set Tempo moves none of
/// them: the file has no quarter note to apply a tempo to.
/// Spec: smf/header-chunk#14
#[test]
fn an_smpte_files_events_are_at_seconds_and_no_tempo_applies() {
    let bytes = smf_bytes(
        0,
        Division::Smpte {
            fps: -25,
            ticks_per_frame: 40,
        },
        &[vec![
            RawEvent::tempo(0, 1_000_000),
            RawEvent::time_signature(0, 4, 2),
            RawEvent::note_on(1_000, 0, 60, 100),
            RawEvent::note_off(1_500, 0, 60, 0),
        ]],
    );
    let file = read(&bytes);
    let smpte = smpte(&file);
    let at: Vec<Seconds> = smpte.events_in_seconds().map(|(time, _)| time).collect();
    // The tempo, the Time Signature and the two notes.
    assert_eq!(
        at,
        [
            Seconds::ZERO,
            Seconds::ZERO,
            Seconds::new(1.0),
            Seconds::new(2.5)
        ]
    );
    assert_eq!(
        smpte.division(),
        smf::header::Division::Smpte {
            frames_per_second: FrameRate::Fps25,
            ticks_per_frame: TicksPerFrame::new(40).unwrap()
        }
    );
    assert_eq!(
        smpte.time().seconds_at(smpte.end_of_track()),
        Seconds::new(2.5)
    );
    // A quarter-note grid does not exist: the time holds the rate and ticks
    // per frame and no tempo map, and there is no clip.
    let Time::Smpte(smpte_time) = smpte.time() else {
        panic!("SMPTE time");
    };
    assert_eq!(smpte_time.frames_per_second(), SmpteFrameRate::Fps25);
    assert_eq!(
        smpte_time.ticks_per_frame(),
        TicksPerFrame::new(40).unwrap()
    );
    assert_eq!(file.to_clip().map(drop), Err(to_clip::Error::Smpte));
    // The Set Tempo is still an event and is written back.
    assert!(matches!(
        file.tracks()[0].events()[0].1,
        Event::Meta(meta::Event::SetTempo(smf::meta::SetTempo {
            microseconds_per_quarter_note,
            ..
        })) if microseconds_per_quarter_note == MicrosecondsPerQuarterNote::new(1_000_000).unwrap()
    ));
    assert_eq!(encoded(&file), bytes);
}

/// A format 2 file in SMPTE time keeps its sequences apart as a metrical one's
/// are: it has sequences, each read in seconds on its own, and no
/// one-timeline view.
/// Spec: smf/header-chunk#8
#[test]
fn a_format_2_file_in_smpte_time_has_sequences() {
    let bytes = smf_bytes(
        2,
        Division::Smpte {
            fps: -25,
            ticks_per_frame: 40,
        },
        &[
            vec![RawEvent::note_on(1_000, 0, 60, 100)],
            vec![RawEvent::note_on(500, 0, 62, 100)],
        ],
    );
    let file = read(&bytes);
    let smpte = sequences(&file);
    assert!(smpte.iter().all(|s| s.division()
        == smf::header::Division::Smpte {
            frames_per_second: FrameRate::Fps25,
            ticks_per_frame: TicksPerFrame::new(40).unwrap()
        }));
    let at: Vec<Vec<Seconds>> = smpte
        .iter()
        .map(|s| s.events_in_seconds().map(|(time, _)| time).collect())
        .collect();
    // Each sequence starts with the tempo and Time Signature it is given.
    assert_eq!(
        at,
        [
            [Seconds::ZERO, Seconds::ZERO, Seconds::new(1.0)],
            [Seconds::ZERO, Seconds::ZERO, Seconds::new(0.5)]
        ]
    );
}

/// SMF 1.0 section 2.1 lets a program that does not know a file's format still
/// read its track chunks. A format 3 file is read as its tracks,
/// keeps its format word and is written back byte for byte.
/// Spec: smf/formats#17
#[test]
fn a_format_3_file_reads_as_its_tracks_and_writes_back_exactly() {
    let bytes = smf_bytes(
        3,
        Division::Metrical(96),
        &[
            vec![
                RawEvent::tempo(0, 500_000),
                RawEvent::time_signature(0, 4, 2),
                RawEvent::note_on(0, 0, 60, 100),
            ],
            vec![
                RawEvent::tempo(0, 500_000),
                RawEvent::time_signature(0, 4, 2),
                RawEvent::note_on(48, 1, 62, 90),
            ],
        ],
    );
    assert_eq!(&bytes[8..10], [0x00, 0x03]);
    let file = read(&bytes);
    assert!(matches!(
        file.format(),
        Format::Format2 { unknown, .. } if unknown == UnknownFormat::new(3)
    ));
    assert_eq!(file.tracks().len(), 2);
    assert_eq!(file.tracks()[1].events()[2].0, Tick::new(48));
    assert_eq!(encoded(&file), bytes);
    // Nothing says the tracks share a timeline, so they are kept apart as a
    // format 2 file's are: one sequence a track, no one-timeline view.
    assert_eq!(sequences(&file).len(), 2);
}

/// Every format word reads and writes back as it is, to the largest.
#[test]
fn a_format_word_is_kept_whatever_it_is() {
    for word in [0u16, 1, 2, 3, 4, 0x0100, u16::MAX] {
        let bytes = smf_bytes(word, Division::Metrical(96), &[vec![]]);
        let file = read(&bytes);
        assert_eq!(encoded(&file)[8..10], word.to_be_bytes());
        assert_eq!(
            matches!(
                file.format(),
                Format::Format2 {
                    unknown: Some(_),
                    ..
                }
            ),
            word > 2,
            "{word}"
        );
    }
}

/// An SMPTE file cannot be a Clip File, whose clockstamps are quarter-note
/// ticks: it refuses the conversion. The same events at a metrical division
/// convert.
#[test]
fn a_file_in_smpte_time_has_no_clip() {
    let smpte = read(&one_note(Division::Smpte {
        fps: -25,
        ticks_per_frame: 40,
    }));
    assert_eq!(smpte.to_clip().map(drop), Err(to_clip::Error::Smpte));
    let file = read(&one_note(Division::Metrical(96)));
    assert!(file.to_clip().is_ok());
}

/// SMF 1.0 section 2.1: at -25 frames a second and 40 ticks a frame a tick is a
/// millisecond, so tick 1000 is 1.0 s: beat 2.0 over a 120 BPM map, and beat
/// 1.0 over 60 BPM, whatever Set Tempo the file carries. Each track of a
/// format 1 file and each sequence of a format 2 file is placed so.
#[test]
fn an_smpte_files_tracks_are_placed_in_beats_over_the_given_tempo_map() {
    let division = Division::Smpte {
        fps: -25,
        ticks_per_frame: 40,
    };
    let track = || {
        vec![
            RawEvent::tempo(0, 1_000_000),
            RawEvent::note_on(1000, 0, 60, 100),
        ]
    };
    let constant_tempo = |tempo: f64| TempoMap::constant(Bpm::new(tempo).unwrap());
    let note_beats = |timelines: Vec<tutti_midi_file::smf::timeline::Timeline>| -> Vec<Beat> {
        timelines
            .iter()
            .map(|timeline| timeline.packets.last().expect("the note").0)
            .collect()
    };

    let format_1 = read(&smf_bytes(1, division, &[track(), track()]));
    let view = smpte(&format_1);
    let (at_120, at_60) = (constant_tempo(120.0), constant_tempo(60.0));
    let timelines = view.timelines(&at_120);
    assert_eq!(timelines.len(), 2);
    assert_eq!(note_beats(timelines.collect()), [Beat::new(2.0); 2]);
    assert_eq!(
        note_beats(view.timelines(&at_60).collect()),
        [Beat::new(1.0); 2]
    );

    let format_2 = read(&smf_bytes(2, division, &[track(), track()]));
    let beats: Vec<_> = sequences(&format_2)
        .into_iter()
        .flat_map(|s| s.timelines(&at_120).collect::<Vec<_>>())
        .collect();
    assert_eq!(note_beats(beats), [Beat::new(2.0); 2]);
}

/// SMF 1.0 section 2.1: 15 bits of ticks per quarter note, zero is none.
/// Spec: smf/header-chunk#13
#[test]
fn an_smf_ticks_per_quarter_is_1_to_32767() {
    check_range_contract(&RangeContract {
        new: TicksPerQuarterNote::new,
        get: TicksPerQuarterNote::get,
        valid: &[1, 96, 480, 0x7FFF],
        invalid: &[0, 0x8000, 0xFFFF],
    });
}

/// The low byte of an SMPTE division: 1 to 255, zero is none.
#[test]
fn an_smf_ticks_per_frame_is_1_to_255() {
    check_range_contract(&RangeContract {
        new: TicksPerFrame::new,
        get: TicksPerFrame::get,
        valid: &[1, 4, 40, 80, 255],
        invalid: &[0],
    });
}

/// The words 0, 1 and 2 are the named formats, so the others are 3 and up.
#[test]
fn an_other_smf_format_is_3_and_up() {
    check_range_contract(&RangeContract {
        new: UnknownFormat::new,
        get: UnknownFormat::get,
        valid: &[3, 4, 0x1234, u16::MAX],
        invalid: &[0, 1, 2],
    });
}

/// SMF 1.0 section 2.1: the four frame rates are the high bytes of -24, -25,
/// -29 and -30 in two's complement, and no other byte names one.
/// Spec: smf/header-chunk#14
#[test]
fn a_frame_rate_is_the_twos_complement_of_its_negated_rate() {
    for (rate, negated) in [
        (FrameRate::Fps24, -24i8),
        (FrameRate::Fps25, -25),
        (FrameRate::Fps2997Df, -29),
        (FrameRate::Fps30, -30),
    ] {
        assert_eq!(rate.get(), negated.to_be_bytes()[0]);
        assert_eq!(FrameRate::new(rate.get()), Some(rate));
    }
    assert_eq!(FrameRate::new(0xE4), None);
}

/// The meta events of a tempo of 90 and of 3/4, on tick 0.
fn tempo_90_in_three_four() -> Vec<RawEvent> {
    vec![
        RawEvent::tempo(0, 666_667),
        RawEvent::time_signature(0, 3, 2),
        RawEvent::note_on(0, 0, 60, 100),
    ]
}

/// SMF 1.0 section 2.2: 120 beats a minute in 4/4 is what a reader assumes of a file that says
/// nothing; a file in frame time has no beat grid for its events to say more about.
#[test]
fn frame_time_is_placed_on_beats_at_120_in_four_four() {
    let division = Division::Smpte {
        fps: -25,
        ticks_per_frame: 40,
    };
    let file = read(&smf_bytes(0, division, &[tempo_90_in_three_four()]));
    let sequence = smpte(&file);
    let tempo = sequence.tempo_map();
    assert_eq!(tempo.tempo_at(Beat::ZERO).get(), 120.0);
    assert_eq!(tempo.tempo_at(Beat::new(1_000.0)).get(), 120.0);
    let signature = sequence.meter_map().signature_at(Beat::ZERO);
    assert_eq!(signature.beats_per_bar().get(), 4);
    // A tick is a millisecond: 1500 of them are 3 beats at 120, and 1.5 at 60.
    assert_eq!(sequence.beat_at(Tick::new(1_500), &tempo), Beat::new(3.0));
    let slow = TempoMap::constant(Bpm::new(60.0).unwrap());
    assert_eq!(sequence.beat_at(Tick::new(1_500), &slow), Beat::new(1.5));
}

#[test]
fn beat_time_gives_the_tempo_and_meter_of_the_file() {
    let division = Division::Metrical(480);
    let file = read(&smf_bytes(0, division, &[tempo_90_in_three_four()]));
    let sequence = sequence(&file);
    let tempo = sequence.tempo_map();
    // 666 667 microseconds a quarter note.
    assert!((tempo.tempo_at(Beat::ZERO).get() - 90.0).abs() < 1e-3);
    let signature = sequence.meter_map().signature_at(Beat::ZERO);
    assert_eq!(signature.beats_per_bar().get(), 3);
    // Ticks alone say the beat, whatever tempo map is given.
    let slow = TempoMap::constant(Bpm::new(60.0).unwrap());
    assert_eq!(sequence.beat_at(Tick::new(720), &slow), Beat::new(1.5));
}
