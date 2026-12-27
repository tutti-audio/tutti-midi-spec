use super::*;

fn takes(program: U7) -> Vec<u8> {
    (0..128)
        .filter(|&key| takes_note_off(program, NoteNumber::new(key).unwrap()))
        .collect()
}

/// General MIDI 2 section 2.8.1: a Note Off ends note 88 of the Orchestra Set and notes 47 to
/// 84 of the SFX Set, and no key of another Drum Set.
///
/// Spec: gm2/rx/rhythm-note-off
#[test]
fn only_the_orchestra_and_sfx_sets_have_keys_a_note_off_ends() {
    assert_eq!(takes(ORCHESTRA_SET), [88]);
    assert_eq!(takes(SFX_SET), (47..=84).collect::<Vec<_>>());
    // Standard, Room, Power, Electronic, Analog, Jazz and Brush (Appendix B).
    for program in [0, 8, 16, 24, 25, 32, 40] {
        assert!(takes(U7::new(program).unwrap()).is_empty(), "PC {program}");
    }
}

/// Appendix B's PAN columns: the Standard Set's for each key from 27 to 87, and each other
/// Set's where it differs.
///
/// Spec: gm2/rx/key-based-controllers
#[test]
fn each_drum_set_presets_the_appendix_s_pans() {
    // Keys 27 to 87.
    #[rustfmt::skip]
    const STANDARD: [u8; 61] = [
        49, 49, 54, 54, 64, 54, 64, 64, 64, 64, 64, 64, 54, 64, 34, 84, 46, 84, 58, 84,
        70, 82, 84, 94, 44, 44, 44, 74, 54, 84, 44, 29, 44, 99, 99, 39, 39, 44, 84, 84,
        29, 29, 29, 24, 99, 99, 94, 94, 84, 99, 99, 44, 44, 24, 24, 94, 99, 104, 34, 44,
        44,
    ];
    let standard = |key: u8| {
        (27..=87)
            .contains(&key)
            .then(|| STANDARD[usize::from(key - 27)])
    };
    let orchestra = |key: u8| match key {
        27..=29 => Some(84),
        30 => Some(44),
        35 | 36 => Some(24),
        38 => Some(44),
        39 => Some(34),
        40 => Some(44),
        41..=53 => Some(34),
        57 => Some(34),
        59 => Some(34),
        88 => Some(64),
        _ => standard(key),
    };
    let sfx = |key: u8| match key {
        39 | 40 => Some(49),
        41 | 42 => Some(54),
        43 => Some(64),
        44 => Some(54),
        45..=84 => Some(64),
        _ => None,
    };
    for program in [0, 8, 16, 24, 25, 32, 40, 48, 56, 100] {
        for number in 0..128 {
            let expected = match (program, number) {
                (48, _) => orchestra(number),
                (56, _) => sfx(number),
                (40, 39) => Some(64),
                (25, 63) => Some(44),
                (25, 64) => Some(49),
                _ => standard(number),
            };
            let pan = preset_pan(U7::new(program).unwrap(), NoteNumber::new(number).unwrap());
            assert_eq!(
                pan.map(U7::get),
                expected,
                "program {program}, key {number}"
            );
        }
    }
}

/// RP-003 Table 3, keys 35 to 81, each with the sound it names. The names differ from the table's
/// only in spelling ("Hi" for "High", "Vibraslap").
///
/// Spec: rp-003/t.3#1
#[test]
fn each_key_from_35_to_81_names_its_drum_sound() {
    let table = [
        "Acoustic Bass Drum",
        "Bass Drum 1",
        "Side Stick",
        "Acoustic Snare",
        "Hand Clap",
        "Electric Snare",
        "Low Floor Tom",
        "Closed Hi-hat",
        "High Floor Tom",
        "Pedal Hi-hat",
        "Low Tom",
        "Open Hi-hat",
        "Low-Mid Tom",
        "High Mid Tom",
        "Crash Cymbal 1",
        "High Tom",
        "Ride Cymbal 1",
        "Chinese Cymbal",
        "Ride Bell",
        "Tambourine",
        "Splash Cymbal",
        "Cowbell",
        "Crash Cymbal 2",
        "Vibra-slap",
        "Ride Cymbal 2",
        "High Bongo",
        "Low Bongo",
        "Mute High Conga",
        "Open High Conga",
        "Low Conga",
        "High Timbale",
        "Low Timbale",
        "High Agogo",
        "Low Agogo",
        "Cabasa",
        "Maracas",
        "Short Whistle",
        "Long Whistle",
        "Short Guiro",
        "Long Guiro",
        "Claves",
        "High Wood Block",
        "Low Wood Block",
        "Mute Cuica",
        "Open Cuica",
        "Mute Triangle",
        "Open Triangle",
    ];
    let named: Vec<_> = (35..=81)
        .map(|key| {
            let sound = Sound::from_note_number(NoteNumber::new(key).unwrap()).unwrap();
            assert_eq!(sound.note_number().get(), key);
            sound.name()
        })
        .collect();
    assert_eq!(named, table);
}
