//! What the GM2 Percussion Sound Set's Drum Sets (Appendix B) change of how a Rhythm Channel
//! plays a note: whether a Note Off ends it (section 2.8.1). Program numbers are the MIDI
//! ones, one less than the specification's "PC#".

use tutti_midi1::U7;
use tutti_midi1::channel_voice::NoteNumber;

/// The Orchestra Set, PC#49.
pub const ORCHESTRA_SET: U7 = U7::new(48).unwrap();

/// The SFX Set, PC#57.
pub const SFX_SET: U7 = U7::new(56).unwrap();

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

#[cfg(test)]
mod tests;
