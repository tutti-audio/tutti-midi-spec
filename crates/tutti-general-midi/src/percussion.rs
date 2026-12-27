//! How the drum kits change what a drum channel does with a note (General MIDI 2 section 2.8.1 and
//! Appendix B).
//!
//! A *drum kit*, which the specification calls a Drum Set, is chosen by a program number. Some
//! drums stop when the key is let go, and some cut each other off, as a closed hi-hat cuts off an
//! open one. Program numbers here count from 0, one less than the specification's "PC#".

mod sound;

pub use sound::Sound;

use tutti_midi1::U7;
use tutti_midi1::channel_voice::NoteNumber;

/// The program number of the Orchestra Set (PC#49 in the specification).
pub const ORCHESTRA_SET: U7 = U7::new(48).unwrap();

/// The program number of the SFX (sound effects) Set (PC#57 in the specification).
pub const SFX_SET: U7 = U7::new(56).unwrap();

/// Returns where drum `key` of the kit `program` sits between left and right, or `None`.
///
/// This is the pan that a newly chosen kit gives each drum (section 4.8 and Appendix B), with 64
/// as the middle. `None` means the key makes no sound in the kit. A program that is no kit plays as
/// the Standard Set (section 2.6).
///
/// # Examples
///
/// ```
/// use tutti_general_midi::percussion::preset_pan;
/// use tutti_midi1::U7;
/// use tutti_midi1::channel_voice::NoteNumber;
///
/// let hi_hat = NoteNumber::new(42).unwrap();
/// assert_eq!(preset_pan(U7::MIN, hi_hat).map(U7::get), Some(84));
/// assert_eq!(preset_pan(U7::MIN, NoteNumber::new(0).unwrap()), None);
/// ```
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

/// Returns whether letting go of `key` stops the sound, for kit `program`.
///
/// Drum channels ignore Note Off, the message for letting go of a key. The exceptions are note 88
/// of the Orchestra Set and notes 47 to 84 of the SFX Set (section 2.8.1). A program that is no kit
/// plays as the Standard Set (section 2.6), which has no exception.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::percussion::{SFX_SET, takes_note_off};
/// use tutti_midi1::U7;
/// use tutti_midi1::channel_voice::NoteNumber;
///
/// let key = NoteNumber::new(60).unwrap();
/// assert!(takes_note_off(SFX_SET, key));
/// assert!(!takes_note_off(U7::MIN, key));
/// ```
#[must_use]
pub const fn takes_note_off(program: U7, key: NoteNumber) -> bool {
    match program.get() {
        48 => key.get() == 88,
        56 => key.get() >= 47 && key.get() <= 84,
        _ => false,
    }
}

/// Keys that cut each other off: playing one mutes the others that are sounding (section 2.8.1).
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

/// The groups of the Standard Set, which the Room, Power, Electronic, Analog, Jazz and Brush kits
/// share.
///
/// The groups are scratch, hi-hat, whistle, guiro, cuica, triangle and surdo. The Analog kit's own
/// hi-hats sit on the Standard Set's keys (section 2.8.1). Appendix B gives every other key of a
/// group in those kits the Standard Set's instrument.
pub const STANDARD_GROUPS: &[ExclusiveGroup] = &[
    &[key(29), key(30)],
    HI_HATS,
    WHISTLES,
    GUIROS,
    CUICAS,
    TRIANGLES,
    SURDOS,
];

/// The groups of the Orchestra Set.
///
/// Its hi-hats are on keys 27 to 29 (section 2.8.1). Keys 71 to 87 are the Standard Set's
/// instruments, as Appendix B says.
pub const ORCHESTRA_GROUPS: &[ExclusiveGroup] = &[
    &[key(27), key(28), key(29)],
    WHISTLES,
    GUIROS,
    CUICAS,
    TRIANGLES,
    SURDOS,
];

/// The one group of the SFX Set: scratch push and pull (section 2.8.1).
pub const SFX_GROUPS: &[ExclusiveGroup] = &[&[key(41), key(42)]];

/// Returns the groups of keys that cut each other off in kit `program`.
///
/// A program that is no kit plays as the Standard Set (section 2.6).
///
/// # Examples
///
/// ```
/// use tutti_general_midi::percussion::{SFX_SET, exclusive_groups};
///
/// assert_eq!(exclusive_groups(SFX_SET).len(), 1);
/// ```
#[must_use]
pub const fn exclusive_groups(program: U7) -> &'static [ExclusiveGroup] {
    match program.get() {
        48 => ORCHESTRA_GROUPS,
        56 => SFX_GROUPS,
        _ => STANDARD_GROUPS,
    }
}

/// Returns the group that `key` belongs to in kit `program`, or `None` if it cuts nothing off.
///
/// # Examples
///
/// Playing a closed hi-hat (key 42) also stops an open one (key 46):
///
/// ```
/// use tutti_general_midi::percussion::exclusive_group;
/// use tutti_midi1::U7;
/// use tutti_midi1::channel_voice::NoteNumber;
///
/// let group = exclusive_group(U7::MIN, NoteNumber::new(42).unwrap()).unwrap();
/// assert!(group.contains(&NoteNumber::new(46).unwrap()));
/// ```
#[must_use]
pub fn exclusive_group(program: U7, key: NoteNumber) -> Option<ExclusiveGroup> {
    exclusive_groups(program)
        .iter()
        .copied()
        .find(|group| group.contains(&key))
}

#[cfg(test)]
mod tests;
