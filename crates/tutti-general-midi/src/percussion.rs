//! What the GM2 Percussion Sound Set's Drum Sets (Appendix B) change of how a Rhythm Channel
//! plays a note: whether a Note Off ends it, and which other notes it mutes (section 2.8.1).
//! Program numbers are the MIDI ones, one less than the specification's "PC#".

use tutti_midi1::U7;
use tutti_midi1::channel_voice::NoteNumber;

/// The Orchestra Set, PC#49.
pub const ORCHESTRA_SET: U7 = U7::new(48).unwrap();

/// The SFX Set, PC#57.
pub const SFX_SET: U7 = U7::new(56).unwrap();

/// The Pan Appendix B presets for `key` of the Drum Set `program`, which a new Drum Set
/// adopts (section 4.8), or `None` for a key that sounds nothing in the Set. A program that is
/// no Drum Set is played as the Standard Set (section 2.6).
#[must_use]
pub const fn preset_pan(program: U7, key: NoteNumber) -> Option<U7> {
    let pan = match (program.get(), key.get()) {
        // The SFX Set's own keys.
        (56, 39 | 40) => 49,
        (56, 41 | 42 | 44) => 54,
        (56, 43 | 45..=84) => 64,
        (56, _) => return None,
        // The Orchestra Set's own instruments.
        (48, 27..=29) => 84,
        (48, 30 | 38 | 40) => 44,
        (48, 35 | 36) => 24,
        (48, 39 | 41..=53 | 57 | 59) => 34,
        (48, 88) => 64,
        // Brush Slap, and the Analog Set's two congas that sit apart.
        (40, 39) => 64,
        (25, 63) => 44,
        (25, 64) => 49,
        // The Standard Set, which every other instrument pans with.
        (_, key) => match key {
            27 | 28 => 49,
            29 | 30 | 32 | 39 | 55 => 54,
            31 | 33..=38 | 40 => 64,
            41 | 85 => 34,
            42 | 44 | 46 | 49 | 56 | 65 | 66 | 75 => 84,
            43 => 46,
            45 => 58,
            47 => 70,
            48 => 82,
            50 | 73 | 74 => 94,
            51..=53 | 57 | 59 | 64 | 78 | 79 | 86 | 87 => 44,
            54 => 74,
            58 | 67..=69 => 29,
            60 | 61 | 71 | 72 | 76 | 77 | 83 => 99,
            62 | 63 => 39,
            70 | 80 | 81 => 24,
            82 => 94,
            84 => 104,
            _ => return None,
        },
    };
    U7::new(pan)
}

/// Whether a Note Off ends `key` of the Drum Set `program` on a Rhythm Channel. "Note Off
/// messages are ignored on Rhythm Channels" but for note 88 of the Orchestra Set and notes 47
/// to 84 of the SFX Set (section 2.8.1). A program that is no Drum Set is played as the
/// Standard Set (section 2.6), which takes none.
#[must_use]
pub const fn takes_note_off(program: U7, key: NoteNumber) -> bool {
    match program.get() {
        48 => key.get() == 88,
        56 => key.get() >= 47 && key.get() <= 84,
        _ => false,
    }
}

/// The keys of one group of timbres with mutually exclusive assignment: a Note On of one
/// mutes what sounds of the group (section 2.8.1).
pub type ExclusiveGroup = &'static [NoteNumber];

const fn key(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

const HI_HATS: ExclusiveGroup = &[key(42), key(44), key(46)];
const WHISTLES: ExclusiveGroup = &[key(71), key(72)];
const GUIROS: ExclusiveGroup = &[key(73), key(74)];
const CUICAS: ExclusiveGroup = &[key(78), key(79)];
const TRIANGLES: ExclusiveGroup = &[key(80), key(81)];
const SURDOS: ExclusiveGroup = &[key(86), key(87)];

/// The groups of the Standard Set, which are those of the Room, Power, Electronic, Analog,
/// Jazz and Brush Sets too: Scratch, Hi-hat, Whistle, Guiro, Cuica, Triangle and Surdo. The
/// Analog Set's three hi-hats of its own are on the Standard Set's keys (section 2.8.1), and
/// Appendix B gives every other key of a group in those Sets the Standard Set's instrument.
pub const STANDARD_GROUPS: &[ExclusiveGroup] = &[
    &[key(29), key(30)],
    HI_HATS,
    WHISTLES,
    GUIROS,
    CUICAS,
    TRIANGLES,
    SURDOS,
];

/// The groups of the Orchestra Set: its hi-hats on 27 to 29 (section 2.8.1), and the Standard
/// Set's instruments that Appendix B gives it from 71 to 87.
pub const ORCHESTRA_GROUPS: &[ExclusiveGroup] = &[
    &[key(27), key(28), key(29)],
    WHISTLES,
    GUIROS,
    CUICAS,
    TRIANGLES,
    SURDOS,
];

/// The one group of the SFX Set: Scratch Push and Pull (section 2.8.1).
pub const SFX_GROUPS: &[ExclusiveGroup] = &[&[key(41), key(42)]];

/// The exclusive groups of the Drum Set `program`. A program that is no Drum Set is played as
/// the Standard Set (section 2.6).
#[must_use]
pub const fn exclusive_groups(program: U7) -> &'static [ExclusiveGroup] {
    match program.get() {
        48 => ORCHESTRA_GROUPS,
        56 => SFX_GROUPS,
        _ => STANDARD_GROUPS,
    }
}

/// The group of `key` in the Drum Set `program`, or `None` for a key that mutes nothing.
#[must_use]
pub fn exclusive_group(program: U7, key: NoteNumber) -> Option<ExclusiveGroup> {
    exclusive_groups(program)
        .iter()
        .copied()
        .find(|group| group.contains(&key))
}

#[cfg(test)]
mod tests;
