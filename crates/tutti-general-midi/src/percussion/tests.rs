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
