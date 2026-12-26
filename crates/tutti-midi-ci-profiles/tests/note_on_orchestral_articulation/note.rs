//! The Note On Orchestral Articulation Profile (M2-123) against its tables and
//! against words derived by hand from Figures 1 and 2. Nothing here asks the
//! code for an expected value.

use tutti_midi_ci_profiles::note_on_orchestral_articulation::{
    self, Articulation, Classification, CustomClassification, Direction, NoteOff, NoteOffSubclass,
    NoteOn, StringAssignment, subclass,
};
use tutti_midi1::MidiChannel;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::data_types::U4;
use tutti_ump::midi2;
use tutti_ump::midi2::Velocity;
use tutti_ump::midi2::{Attribute, Pitch};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::{Address, Group, Message, Ump};

fn u4(raw: u8) -> U4 {
    U4::new(raw).unwrap()
}

/// Every Subclass `0x0..=0xF` against a literal table: the rows the spec names,
/// and `None` for the rest.
fn pin_table<T: Copy + PartialEq + std::fmt::Debug>(
    rows: &[(u8, T)],
    from: fn(u8) -> Option<T>,
    to: fn(T) -> u8,
) {
    for raw in 0..16 {
        let expected = rows.iter().find(|(n, _)| *n == raw).map(|(_, row)| *row);
        assert_eq!(from(raw), expected, "subclass {raw:#x}");
    }
    for (n, row) in rows {
        assert_eq!(to(*row), *n, "{row:?}");
    }
}

/// A Subclass is 4 bits: each table lists at most 16 sounds, and a sound's Subclass reads back as
/// the sound (the wire values are pinned by the tables below).
fn pin_all<const N: usize, T: Copy + PartialEq + std::fmt::Debug>(
    all: [T; N],
    from: fn(u8) -> Option<T>,
    to: fn(T) -> u8,
) {
    assert!(N <= 16);
    for (index, sound) in all.into_iter().enumerate() {
        assert_eq!(usize::from(to(sound)), index, "{sound:?}");
        assert_eq!(from(to(sound)), Some(sound), "{sound:?}");
    }
}

/// M2-123 5.2: Tables 8 to 15 hold subclasses `0x0..` in order.
/// Spec: m2-123/5.2#1
#[test]
fn every_subclass_table_fits_4_bits_and_round_trips() {
    pin_all(
        subclass::Core::ALL,
        subclass::Core::new,
        subclass::Core::get,
    );
    pin_all(
        subclass::Shorts::ALL,
        subclass::Shorts::new,
        subclass::Shorts::get,
    );
    pin_all(
        subclass::SameNote::ALL,
        subclass::SameNote::new,
        subclass::SameNote::get,
    );
    pin_all(
        subclass::IntervallicTrills::ALL,
        subclass::IntervallicTrills::new,
        subclass::IntervallicTrills::get,
    );
    pin_all(
        subclass::AdditionalColors::ALL,
        subclass::AdditionalColors::new,
        subclass::AdditionalColors::get,
    );
    pin_all(
        subclass::Gestures::ALL,
        subclass::Gestures::new,
        subclass::Gestures::get,
    );
    pin_all(
        subclass::Runs::ALL,
        subclass::Runs::new,
        subclass::Runs::get,
    );
    pin_all(
        subclass::Effects::ALL,
        subclass::Effects::new,
        subclass::Effects::get,
    );
}

/// M2-123 5.2.1/table-8.
/// Spec: m2-123/5.2.1#1
#[test]
fn core_subclasses_follow_table_8() {
    use subclass::Core::*;
    pin_table(
        &[
            (0x0, NormalPart1),
            (0x1, NormalPart2),
            (0x2, Legato),
            (0x3, MoltoLegato),
            (0x4, Glissando),
            (0x5, Detache),
            (0x6, Marcato),
            (0x7, Martele),
            (0x8, SenzaVibrato),
            (0x9, ConVibrato),
            (0xA, SynchronizedVibrato),
        ],
        subclass::Core::new,
        subclass::Core::get,
    );
}

/// M2-123 5.2.2/table-9.
/// Spec: m2-123/5.2.2#1
#[test]
fn staccato_and_short_subclasses_follow_table_9() {
    use subclass::Shorts::*;
    pin_table(
        &[
            (0x0, NormalStaccatoOffString),
            (0x1, NormalStaccatoOnString),
            (0x2, SlurredStaccato),
            (0x3, AccentedStaccato),
            (0x4, Staccatissimo),
            (0x5, Spiccato),
            (0x6, Sautille),
            (0x7, Martellato),
            (0x8, LongStaccato),
            (0x9, Portato),
            (0xA, Pizzicato),
            (0xB, BartokPizzicato),
            (0xC, ColLegnoBattuto),
            (0xD, ColLegnoGestrichen),
            (0xE, StringHandTap),
            (0xF, Jete),
        ],
        subclass::Shorts::new,
        subclass::Shorts::get,
    );
}

/// M2-123 5.2.3/table-10.
/// Spec: m2-123/5.2.3#1
#[test]
fn same_note_trill_and_repeat_subclasses_follow_table_10() {
    use subclass::SameNote::*;
    pin_table(
        &[
            (0x0, TremoloFlutterTongue),
            (0x1, GrowlRazz),
            (0x2, OtherColoristicTremolo),
            (0x3, OneNoteTrill),
            (0x4, Repeats2),
            (0x5, Repeats3),
            (0x6, Repeats4),
            (0x7, Repeats5),
            (0x8, Repeats6),
            (0x9, FasterRepeats),
        ],
        subclass::SameNote::new,
        subclass::SameNote::get,
    );
}

/// M2-123 5.2.4/table-11.
#[test]
fn intervallic_trill_subclasses_follow_table_11() {
    use subclass::IntervallicTrills::*;
    pin_table(
        &[
            (0x0, HalfStepClassical),
            (0x1, HalfStepBaroque),
            (0x2, WholeStepClassical),
            (0x3, WholeStepBaroque),
            (0x4, MinorThird),
            (0x5, MajorThird),
            (0x6, PerfectFourth),
            (0x7, Tritone),
            (0x8, PerfectFifth),
            (0x9, MinorSixth),
            (0xA, MajorSixth),
            (0xB, MinorSeventh),
            (0xC, MajorSeventh),
            (0xD, Octave),
        ],
        subclass::IntervallicTrills::new,
        subclass::IntervallicTrills::get,
    );
}

/// M2-123 5.2.5/table-12.
/// Spec: m2-123/5.2.5#1
#[test]
fn additional_color_subclasses_follow_table_12() {
    use subclass::AdditionalColors::*;
    pin_table(
        &[
            (0x0, HarmonicsNatural),
            (0x1, HarmonicsArtificial),
            (0x2, ColLegnoTratto),
            (0x3, Flautando),
            (0x4, PolyphonyMultiple),
            (0x5, PolyphonyIntervals),
            (0x6, Cuivre),
            (0x7, Lontano),
            (0x8, SingingIntoInstrument),
        ],
        subclass::AdditionalColors::new,
        subclass::AdditionalColors::get,
    );
}

/// M2-123 5.2.6/table-13.
/// Spec: m2-123/5.2.6#1
#[test]
fn pitch_and_dynamic_gesture_subclasses_follow_table_13() {
    use subclass::Gestures::*;
    pin_table(
        &[
            (0x0, PitchFallEnd),
            (0x1, PitchFallStart),
            (0x2, PitchRiseEnd),
            (0x3, PitchRiseStart),
            (0x4, BlueNoteDown),
            (0x5, BlueNoteUp),
            (0x6, GraceNotesClassical),
            (0x7, GraceNotesBaroque),
            (0x8, Shakes),
            (0x9, Crescendo),
            (0xA, Decrescendo),
            (0xB, CrescendoDecrescendo),
            (0xC, DecrescendoCrescendo),
            (0xD, SfzCrescendo),
        ],
        subclass::Gestures::new,
        subclass::Gestures::get,
    );
}

/// M2-123 5.2.7/table-14.
/// Spec: m2-123/5.2.7#1
#[test]
fn scale_run_and_arpeggio_subclasses_follow_table_14() {
    use subclass::Runs::*;
    pin_table(
        &[
            (0x0, PlayableRuns),
            (0x1, PlayableTremolos),
            (0x2, PlayableGlissando),
            (0x3, Major),
            (0x4, Minor),
            (0x5, Dominant7th),
            (0x6, DiminishedWholeHalf),
            (0x7, DiminishedHalfWhole),
            (0x8, WholeToneScale1),
            (0x9, WholeToneScale2),
            (0xA, PentatonicMajor),
            (0xB, PentatonicMinor),
            (0xC, Lydian),
            (0xD, LydianFlat7),
            (0xE, Chromatic),
            (0xF, Other),
        ],
        subclass::Runs::new,
        subclass::Runs::get,
    );
}

/// M2-123 5.2.8/table-15.
/// Spec: m2-123/5.2.8#1
#[test]
fn effect_and_noise_subclasses_follow_table_15() {
    use subclass::Effects::*;
    pin_table(
        &[
            (0x0, AssortedNoisesSustained),
            (0x1, BehindTheBridge),
            (0x2, RandomPizzSustained),
            (0x3, HarmonicGlissando),
            (0x4, RandomGlissando),
            (0x5, AirSoundShort),
            (0x6, MechanicalSoundsSustained),
            (0x7, MechanicalSoundsShort),
            (0x8, FingerGlide),
            (0x9, FretBuzz),
            (0xA, Thump),
            (0xB, Knock),
            (0xC, Slap),
            (0xD, Pop),
            (0xE, Tap),
            (0xF, Click),
        ],
        subclass::Effects::new,
        subclass::Effects::get,
    );
}

/// M2-123 5.1/table-7.
#[test]
fn classifications_follow_table_7_by_attribute_type() {
    use Classification::*;
    let rows = [
        (0x10, Core),
        (0x11, Shorts),
        (0x12, SameNote),
        (0x13, IntervallicTrills),
        (0x14, AdditionalColors),
        (0x15, Gestures),
        (0x16, Runs),
        (0x17, Effects),
        (0x1A, Custom(CustomClassification::Number11)),
        (0x1B, Custom(CustomClassification::Number12)),
        (0x1C, Custom(CustomClassification::Number13)),
        (0x1D, Custom(CustomClassification::Number14)),
        (0x1E, Custom(CustomClassification::Number15)),
        (0x1F, Custom(CustomClassification::Number16)),
    ];
    for kind in 0..=255u8 {
        let expected = rows.iter().find(|(k, _)| *k == kind).map(|(_, c)| *c);
        match (Classification::try_from(kind), expected) {
            (Ok(got), Some(want)) => assert_eq!(got, want, "{kind:#x}"),
            (Err(note_on_orchestral_articulation::Error::ReservedClassification(k)), None) => {
                assert!(matches!(kind, 0x18 | 0x19) && k == kind, "{kind:#x}");
            }
            (Err(note_on_orchestral_articulation::Error::NotAnArticulation(k)), None) => {
                assert!(!matches!(kind, 0x10..=0x1F) && k == kind, "{kind:#x}");
            }
            (got, want) => panic!("{kind:#x}: {got:?} against {want:?}"),
        }
    }
    for (kind, class) in rows {
        assert_eq!(class.attribute_type(), kind);
    }
}

/// M2-123 4.1/table-5.
/// Spec: m2-123/4.1#1, m2-123/4.1#4
#[test]
fn stroke_direction_follows_table_5() {
    for (bits, stroke) in [
        (0u16, Direction::Automatic),
        (1, Direction::Down),
        (2, Direction::Up),
    ] {
        let attribute = attribute(0x10, bits << 6);
        assert_eq!(
            NoteOn::try_from(attribute).unwrap().direction,
            MaybeReserved::Value(stroke)
        );
    }
    // The reserved direction is kept as read and written back as it was.
    let reserved = attribute(0x10, 3 << 6);
    let read = NoteOn::try_from(reserved).unwrap();
    assert!(matches!(read.direction, MaybeReserved::Reserved(raw) if raw.get() == 3));
    assert_eq!(read.to_attribute(), reserved);
}

/// M2-123 4.1/table-6: the Note On string field leaves the round-robin reset
/// bit beside it alone.
/// Spec: m2-123/4.1#1, m2-123/4.1#6, m2-123/4.1#7
#[test]
fn a_note_on_string_assignment_follows_table_6() {
    use StringAssignment::*;
    let rows = [
        (0, NoStringAssignment),
        (1, First),
        (2, Second),
        (3, Third),
        (4, Fourth),
        (5, Fifth),
        (6, Sixth),
        (7, Other),
    ];
    for (bits, string) in rows {
        // Bit 3 is the reset flag, set here.
        let attribute = attribute(0x10, bits | 0x0008);
        let read = NoteOn::try_from(attribute).unwrap();
        assert_eq!(
            (read.string_assignment, read.reset_round_robin),
            (string, true)
        );
    }
}

/// M2-123 7.1/table-18: the Note Off string field leaves the Subclass above it
/// alone.
/// Spec: m2-123/7.1#1, m2-123/7.1#5
#[test]
fn a_note_off_string_assignment_follows_table_18() {
    use StringAssignment::*;
    let rows = [
        (0, NoStringAssignment),
        (1, First),
        (2, Second),
        (3, Third),
        (4, Fourth),
        (5, Fifth),
        (6, Sixth),
        (7, Other),
    ];
    for (bits, string) in rows {
        // Subclass 1 (Soft Ending) in bits 15-12.
        let attribute = attribute(0x10, bits | 0x1000);
        let read = NoteOff::try_from(attribute).unwrap();
        assert_eq!(
            (read.string_assignment, read.subclass),
            (string, NoteOffSubclass::SoftEnding)
        );
    }
}

/// M2-123 7.1/table-17.
/// Spec: m2-123/7.1#1
#[test]
fn note_off_subclasses_follow_table_17() {
    use NoteOffSubclass::*;
    let rows = [
        (0x0, NoNoteOffSample),
        (0x1, SoftEnding),
        (0x2, HardEnding),
        (0x3, PitchRise),
        (0x4, PitchFall),
    ];
    for raw in 0..16u8 {
        let expected = rows.iter().find(|(n, _)| *n == raw).map(|(_, e)| *e);
        assert_eq!(NoteOffSubclass::new(raw), expected, "{raw:#x}");
        let attribute = attribute(0x10, u16::from(raw) << 12);
        match expected {
            Some(ending) => {
                assert_eq!(NoteOff::try_from(attribute).unwrap().subclass, ending);
            }
            None => assert_eq!(
                NoteOff::try_from(attribute),
                Err(note_on_orchestral_articulation::Error::ReservedEnding(u4(
                    raw
                )))
            ),
        }
    }
}

fn word_of(voice: midi2::ChannelVoice) -> [u32; 4] {
    let address = Address {
        group: Group::new(0).unwrap(),
        channel: MidiChannel::new(0).unwrap(),
    };
    <[u32; 4]>::from(Ump::from(Message::Midi2ChannelVoice(address, voice)))
}

/// Note On words: bits 31-28 type 4, 27-24 group 0, 23-20 status 9, 19-16
/// channel 0, 15-8 note 60, 7-0 attribute type; then velocity in 31-16 and the
/// attribute data in 15-0 (M2-104 Figure 14; M2-123 Figure 1).
///
/// M2-123 4.1/figure-1.
/// Spec: m2-123/4.1#1
#[test]
fn note_on_words_follow_figure_1() {
    let note = NoteNumber::new(60).unwrap();
    let cases = [
        // Type 0x10, everything zero: Normal part 1, Variation 0.
        (
            NoteOn::new(Articulation::NORMAL),
            0xFFFF,
            [0x4090_3C10, 0xFFFF_0000],
        ),
        // Type 0x11, subclass A (Pizzicato) 1010, variation 3 0011, down 01,
        // reserved 00, reset 1, string 010: 1010_0011_0100_1010.
        (
            NoteOn {
                articulation: Articulation::Shorts(subclass::Shorts::Pizzicato),
                variation: u4(3),
                direction: Direction::Down.into(),
                reset_round_robin: true,
                string_assignment: StringAssignment::Second,
            },
            0x8000,
            [0x4090_3C11, 0x8000_A34A],
        ),
        // Type 0x13, subclass D (Octave), variation 0.
        (
            NoteOn::new(Articulation::IntervallicTrills(
                subclass::IntervallicTrills::Octave,
            )),
            0x0001,
            [0x4090_3C13, 0x0001_D000],
        ),
        // Type 0x15, subclass D (Sfz Crescendo), variation 1, string 110:
        // 1101_0001_0000_0110.
        (
            NoteOn {
                articulation: Articulation::Gestures(subclass::Gestures::SfzCrescendo),
                variation: u4(1),
                direction: Direction::Automatic.into(),
                reset_round_robin: false,
                string_assignment: StringAssignment::Sixth,
            },
            0x0000,
            [0x4090_3C15, 0x0000_D106],
        ),
        // Type 0x1F custom, subclass F, variation F, up 10, string 111:
        // 1111_1111_1000_0111.
        (
            NoteOn {
                articulation: Articulation::Custom(CustomClassification::Number16, u4(0xF)),
                variation: u4(0xF),
                direction: Direction::Up.into(),
                reset_round_robin: false,
                string_assignment: StringAssignment::Other,
            },
            0x1234,
            [0x4090_3C1F, 0x1234_FF87],
        ),
    ];
    for (articulation, velocity, [w0, w1]) in cases {
        let voice = articulation.note_on(note, Velocity::new(velocity));
        assert_eq!(word_of(voice), [w0, w1, 0, 0], "{articulation:?}");
        let decoded = Ump::masked([w0, w1, 0, 0]).decode().unwrap();
        let Message::Midi2ChannelVoice(_, voice) = decoded else {
            panic!("{decoded:?}")
        };
        assert_eq!(NoteOn::try_from(&voice), Ok(articulation));
    }
}

/// M2-123 7.1/figure-2.
/// Spec: m2-123/7.1#1
#[test]
fn note_off_words_follow_figure_2() {
    // Type 0x10, subclass 2 (Hard Ending) 0010, variation 5 0101, reserved 0,
    // string 011: 0010_0101_0000_0011; release velocity 0x8000 is the default
    // release time (§7.1).
    let off = NoteOff {
        subclass: NoteOffSubclass::HardEnding,
        variation: u4(5),
        string_assignment: StringAssignment::Third,
    };
    let voice = off.note_off(NoteNumber::new(60).unwrap(), NoteOff::DEFAULT_RELEASE);
    assert_eq!(word_of(voice), [0x4080_3C10, 0x8000_2503, 0, 0]);
    assert_eq!(NoteOff::try_from(attribute(0x10, 0x2503)), Ok(off));
}

/// M2-123 7.1: the release time is the Note Off's 16-bit velocity, with the
/// three anchors the section states.
/// Spec: m2-123/7.1#1
#[test]
fn the_note_off_word_carries_the_release_time_anchors() {
    let off = NoteOff {
        subclass: NoteOffSubclass::SoftEnding,
        variation: u4(0),
        string_assignment: StringAssignment::NoStringAssignment,
    };
    // Type 0x10, subclass 1 (Soft Ending): attribute data 0x1000.
    for (release, word1) in [
        (NoteOff::LONGEST_RELEASE, 0x0000_1000),
        (NoteOff::DEFAULT_RELEASE, 0x8000_1000),
        (NoteOff::SHORTEST_RELEASE, 0xFFFF_1000),
    ] {
        let voice = off.note_off(NoteNumber::new(60).unwrap(), release);
        assert_eq!(word_of(voice), [0x4080_3C10, word1, 0, 0]);
    }
}

/// M2-123 7.1, Figure 2.
/// Spec: m2-123/7.1#1
#[test]
fn a_note_off_reads_back_what_note_off_wrote() {
    for ending in NoteOffSubclass::ALL.iter().copied() {
        for (variation, string, release) in [
            (
                0,
                StringAssignment::NoStringAssignment,
                NoteOff::DEFAULT_RELEASE,
            ),
            (9, StringAssignment::Fourth, NoteOff::LONGEST_RELEASE),
            (15, StringAssignment::Other, NoteOff::SHORTEST_RELEASE),
            (3, StringAssignment::First, Velocity::new(0x1234)),
        ] {
            let off = NoteOff {
                subclass: ending,
                variation: u4(variation),
                string_assignment: string,
            };
            let voice = off.note_off(NoteNumber::new(60).unwrap(), release);
            assert_eq!(NoteOff::from_note_off(&voice), Ok((off, release)));
        }
    }
}

/// M2-123 5.2/tables-8-to-15.
/// Spec: m2-123/5.2#1
#[test]
fn a_reserved_subclass_is_refused_with_its_classification() {
    // The Subclasses each table lists as reserved, typed from the tables.
    let reserved: [(u8, &[u8]); 6] = [
        (0x10, &[0xB, 0xC, 0xD, 0xE, 0xF]),
        (0x12, &[0xA, 0xB, 0xC, 0xD, 0xE, 0xF]),
        (0x13, &[0xE, 0xF]),
        (0x14, &[0x9, 0xA, 0xB, 0xC, 0xD, 0xE, 0xF]),
        (0x15, &[0xE, 0xF]),
        (0x16, &[]),
    ];
    for (kind, subclasses) in reserved {
        for &subclass in subclasses {
            let attribute = attribute(kind, u16::from(subclass) << 12);
            assert_eq!(
                NoteOn::try_from(attribute),
                Err(note_on_orchestral_articulation::Error::ReservedSubclass {
                    classification: Classification::try_from(kind).unwrap(),
                    subclass: u4(subclass),
                }),
                "{kind:#x}/{subclass:#x}"
            );
        }
    }
}

/// M2-123 5.2.9, 5.1.
/// Spec: m2-123/5.1#5, m2-123/5.2.9#1, m2-123/5.1#3
#[test]
fn an_attribute_that_is_not_an_articulation_is_refused() {
    for kind in [0x18, 0x19] {
        assert_eq!(
            NoteOn::try_from(attribute(kind, 0)),
            Err(note_on_orchestral_articulation::Error::ReservedClassification(kind))
        );
    }
    assert_eq!(
        NoteOn::try_from(Attribute::NoAttributeData),
        Err(note_on_orchestral_articulation::Error::NotAnArticulation(
            0x00
        ))
    );
    assert_eq!(
        NoteOn::try_from(Attribute::ManufacturerSpecific(0x1000)),
        Err(note_on_orchestral_articulation::Error::NotAnArticulation(
            0x01
        ))
    );
    assert_eq!(
        NoteOn::try_from(Attribute::Pitch7_9(Pitch::from_q7_9(0))),
        Err(note_on_orchestral_articulation::Error::NotAnArticulation(
            0x03
        ))
    );
    assert_eq!(
        NoteOn::try_from(attribute(0x20, 0)),
        Err(note_on_orchestral_articulation::Error::NotAnArticulation(
            0x20
        ))
    );
    let off = midi2::ChannelVoice::note_off(NoteNumber::new(60).unwrap(), Velocity::new(0));
    assert_eq!(
        NoteOn::try_from(&off),
        Err(note_on_orchestral_articulation::Error::NotANoteOn)
    );
    let on = midi2::ChannelVoice::note_on(NoteNumber::new(60).unwrap(), Velocity::new(0));
    assert_eq!(
        NoteOff::from_note_off(&on),
        Err(note_on_orchestral_articulation::Error::NotANoteOff)
    );
    // A Note Off carries only type 0x10 of the Profile (Table 16).
    assert_eq!(
        NoteOff::try_from(attribute(0x11, 0)),
        Err(note_on_orchestral_articulation::Error::NotAnArticulation(
            0x11
        ))
    );
}

/// M2-123 4.1/figure-1, 7.1/figure-2.
/// Spec: m2-123/4.1#1
#[test]
fn a_reserved_bit_of_the_data_is_refused() {
    // Note On: bits 5 and 4 (Figure 1).
    for bit in [0x0020, 0x0010] {
        assert_eq!(
            NoteOn::try_from(attribute(0x10, bit)),
            Err(note_on_orchestral_articulation::Error::ReservedBits(bit))
        );
    }
    // Note Off: bits 7 to 3 (Figure 2).
    for bit in [0x0080, 0x0040, 0x0020, 0x0010, 0x0008] {
        assert_eq!(
            NoteOff::try_from(attribute(0x10, bit)),
            Err(note_on_orchestral_articulation::Error::ReservedBits(bit))
        );
    }
}

/// M2-123 4.1/figure-1.
/// Spec: m2-123/4.1#1, m2-123/5.2.10#3
#[test]
fn every_value_the_types_hold_round_trips_through_the_attribute() {
    for class in Classification::STANDARD.iter().copied().chain(
        CustomClassification::ALL
            .iter()
            .copied()
            .map(Classification::Custom),
    ) {
        for subclass in 0..16 {
            let Ok(articulation) = Articulation::from_parts(class, u4(subclass)) else {
                continue;
            };
            for variation in [0, 7, 15] {
                for stroke in [Direction::Automatic, Direction::Down, Direction::Up] {
                    for reset in [false, true] {
                        let value = NoteOn {
                            articulation,
                            variation: u4(variation),
                            direction: stroke.into(),
                            reset_round_robin: reset,
                            string_assignment: StringAssignment::Fifth,
                        };
                        assert_eq!(NoteOn::try_from(value.to_attribute()), Ok(value));
                    }
                }
            }
        }
    }
}

/// An attribute of type `kind` as a receiver reads it from the wire: no sender
/// can name a reserved type, so the test takes it from a Note On packet.
fn attribute(kind: u8, data: u16) -> Attribute {
    let packet = Ump::masked([
        0x4090_3C00 | u32::from(kind),
        0x8000_0000 | u32::from(data),
        0,
        0,
    ]);
    match packet.decode() {
        Ok(Message::Midi2ChannelVoice(_, midi2::ChannelVoice::NoteOn { attribute, .. })) => {
            attribute
        }
        other => panic!("{other:?}"),
    }
}

/// The articulation types `0x10` to `0x1F` (M2-123 Table 15) are an
/// `Attribute::Other` that an articulation writes and the decoder reads, as it
/// reads every type from `0x04` up; the types `0x00` to `0x03` are not one.
/// Spec: m2-104/7.4.14#9
#[test]
fn an_articulation_is_an_other_attribute_of_its_type_range() {
    let written = NoteOn::new(Articulation::NORMAL).to_attribute();
    assert!(matches!(written, Attribute::Other(o) if o.kind() == 0x10));
    for kind in 0..=255u8 {
        let read = attribute(kind, 0x1234);
        match kind {
            0x04..=0xFF => assert!(
                matches!(read, Attribute::Other(o) if o.kind() == kind && o.data() == 0x1234),
                "{kind:#x}: {read:?}"
            ),
            _ => assert!(!matches!(read, Attribute::Other(_)), "{kind:#x}: {read:?}"),
        }
    }
}

/// M2-123 §4.1 p.14: Attribute Types 0x10 to 0x1F are shown to users as Classifications 1 to 16.
///
/// Spec: m2-123/4.1#1
#[test]
fn a_classification_is_shown_as_its_attribute_type_less_0x0f() {
    assert_eq!(Classification::Core.number(), 1);
    assert_eq!(Classification::Effects.number(), 8);
    assert_eq!(
        Classification::Custom(CustomClassification::Number11).number(),
        11
    );
    assert_eq!(
        Classification::Custom(CustomClassification::Number16).number(),
        16
    );
}
