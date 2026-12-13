//! [`MidiFileKind`]: which of the two containers a byte stream holds, decided
//! by magic rather than by name.
//!
//! Extension is not a reliable discriminator: `.mid` and `.midi` are used for
//! both formats in the wild, and M2-116 section 5 registers `.midi2` without
//! retiring them. Both formats are self-identifying by magic, so
//! [`MidiFileKind::from_bytes`] reads the leading bytes and answers from the
//! content.

use crate::clip::wire::CLIP_FILE_MAGIC;

/// The 4-byte Standard MIDI File header chunk id (SMF spec §2.1). A clip file's
/// magic is `"SMF2CLIP"`, so the two never collide on their first four bytes.
const SMF_MAGIC: [u8; 4] = *b"MThd";

/// Which MIDI file format a byte stream holds, decided by magic rather than by
/// file extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MidiFileKind {
    /// A Standard MIDI File — leading `MThd`. Read with [`StandardMidiFile::from_bytes`](crate::StandardMidiFile::from_bytes).
    StandardMidiFile,
    /// A MIDI 2.0 Clip File — leading `SMF2CLIP`. Read with [`ClipFile::from_bytes`](crate::ClipFile::from_bytes).
    ClipFile,
}

impl MidiFileKind {
    /// Identifies a byte stream by its magic: at most the leading 8 bytes,
    /// never the body. `None` if it is neither format (including a stream too
    /// short to tell).
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() >= 8 && bytes[..8] == CLIP_FILE_MAGIC {
            Some(Self::ClipFile)
        } else if bytes.len() >= 4 && bytes[..4] == SMF_MAGIC {
            Some(Self::StandardMidiFile)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests;
