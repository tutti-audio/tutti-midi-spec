//! [`Kind`]: which kind of MIDI file some bytes are.
//!
//! The file name is no guide: `.mid` and `.midi` turn up on both kinds, and M2-116 section 5 adds
//! `.midi2` without retiring them. Both kinds begin with fixed bytes, so [`Kind::from_bytes`] looks
//! there.

use crate::clip::wire::CLIP_FILE_MAGIC;

/// The 4-byte Standard MIDI File header chunk id (SMF spec §2.1). A clip file's
/// magic is `"SMF2CLIP"`, so the two never collide on their first four bytes.
const SMF_MAGIC: [u8; 4] = *b"MThd";

/// The two kinds of MIDI file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Kind {
    /// A Standard MIDI File (`.mid`). Read it with [`crate::Smf::from_bytes`].
    Smf,
    /// A MIDI 2.0 Clip File (`.midi2`). Read it with [`crate::Clip::from_bytes`].
    Clip,
}

impl Kind {
    /// Tells the kind of a file from its first bytes.
    ///
    /// A Standard MIDI File begins with `MThd` and a Clip File with `SMF2CLIP`. Returns `None` for
    /// anything else, or too few bytes to tell.
    ///
    /// The rest is not checked, so `Some` does not mean the file can be read.
    ///
    /// # Examples
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::midi_file;
    ///
    /// assert_eq!(midi_file::Kind::from_bytes(b"MThd\0\0\0\x06"), Some(midi_file::Kind::Smf));
    /// assert_eq!(midi_file::Kind::from_bytes(b"SMF2CLIP"), Some(midi_file::Kind::Clip));
    /// assert_eq!(midi_file::Kind::from_bytes(b"RIFF"), None);
    /// ```
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() >= 8 && bytes[..8] == CLIP_FILE_MAGIC {
            Some(Self::Clip)
        } else if bytes.len() >= 4 && bytes[..4] == SMF_MAGIC {
            Some(Self::Smf)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests;
