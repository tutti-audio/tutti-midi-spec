use tutti_midi1::U7;

use super::{InstrumentGroup, Sound};

fn at(number: u8) -> Sound {
    Sound::from(U7::new(number - 1).unwrap())
}

/// Table 2, by the specification's numbers 1 to 128: the first and the last sound of each group,
/// and each sound at its program.
///
/// Spec: rp-003/p.5#1
#[test]
fn a_program_number_names_its_sound() {
    let ends = [
        ("Acoustic Grand Piano", "Clavi"),
        ("Celesta", "Dulcimer"),
        ("Drawbar Organ", "Tango Accordion"),
        ("Acoustic Guitar (nylon)", "Guitar harmonics"),
        ("Acoustic Bass", "Synth Bass 2"),
        ("Violin", "Timpani"),
        ("String Ensemble 1", "Orchestra Hit"),
        ("Trumpet", "SynthBrass 2"),
        ("Soprano Sax", "Clarinet"),
        ("Piccolo", "Ocarina"),
        ("Lead 1 (square)", "Lead 8 (bass + lead)"),
        ("Pad 1 (new age)", "Pad 8 (sweep)"),
        ("FX 1 (rain)", "FX 8 (sci-fi)"),
        ("Sitar", "Shanai"),
        ("Tinkle Bell", "Reverse Cymbal"),
        ("Guitar Fret Noise", "Gunshot"),
    ];
    for (first, (start, end)) in (1..).step_by(8).zip(ends) {
        assert_eq!((at(first).name(), at(first + 7).name()), (start, end));
    }
    for number in 0..128 {
        let program = U7::new(number).unwrap();
        assert_eq!(Sound::from(program).program(), program);
    }
}

/// Table 1: 16 groups of 8 consecutive programs, by name.
///
/// Spec: rp-003/t.1#1
#[test]
fn the_programs_fall_into_16_groups_of_8() {
    let names: Vec<_> = InstrumentGroup::all().map(InstrumentGroup::name).collect();
    assert_eq!(
        names,
        [
            "Piano",
            "Chromatic Percussion",
            "Organ",
            "Guitar",
            "Bass",
            "Strings",
            "Ensemble",
            "Brass",
            "Reed",
            "Pipe",
            "Synth Lead",
            "Synth Pad",
            "Synth Effects",
            "Ethnic",
            "Percussive",
            "Sound Effects",
        ]
    );
    for (first, group) in (1..).step_by(8).zip(InstrumentGroup::all()) {
        for number in first..first + 8 {
            assert_eq!(at(number).instrument_group(), group, "program {number}");
        }
        assert_eq!(group.sounds().next(), Some(at(first)));
        assert_eq!(group.sounds().last(), Some(at(first + 7)));
    }
}
