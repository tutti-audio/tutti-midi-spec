//! [`MidiFileKind`]: the kind of a MIDI file, judged from its first bytes.
//!
//! The file extension is not reliable: `.mid` and `.midi` are used for both
//! formats, and M2-116 section 5 registers `.midi2` without retiring them. Both
//! formats begin with a fixed signature, so [`MidiFileKind::from_bytes`]
//! answers from the content.

use crate::clip::wire::CLIP_FILE_MAGIC;

/// The 4-byte Standard MIDI File header chunk id (SMF spec §2.1). A clip file's
/// magic is `"SMF2CLIP"`, so the two never collide on their first four bytes.
const SMF_MAGIC: [u8; 4] = *b"MThd";

/// The kind of a MIDI file: a Standard MIDI File or a MIDI 2.0 Clip File.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MidiFileKind {
    /// A Standard MIDI File, which begins with `MThd`. Read with [`crate::smf::Smf::from_bytes`].
    Smf,
    /// A MIDI 2.0 Clip File, which begins with `SMF2CLIP`. Read with [`crate::clip::Clip::from_bytes`].
    Clip,
}

impl MidiFileKind {
    /// Returns the kind of file `bytes` hold, judged by the first eight bytes
    /// (a Standard MIDI File begins with `MThd`, a Clip File with `SMF2CLIP`),
    /// or `None` if they are neither or are too few to tell.
    ///
    /// The rest of the file is not checked, so `Some` does not mean the file
    /// can be read.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::MidiFileKind;
    ///
    /// assert_eq!(MidiFileKind::from_bytes(b"MThd\0\0\0\x06"), Some(MidiFileKind::Smf));
    /// assert_eq!(MidiFileKind::from_bytes(b"SMF2CLIP"), Some(MidiFileKind::Clip));
    /// assert_eq!(MidiFileKind::from_bytes(b"RIFF"), None);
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
