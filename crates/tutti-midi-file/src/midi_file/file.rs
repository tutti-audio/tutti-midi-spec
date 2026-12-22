//! [`MidiFile`]: a file whose kind the caller does not know, read from its
//! bytes.

use super::{Kind, ReadError};
use crate::Clip;
use crate::Smf;
use alloc::vec::Vec;

/// A MIDI file that is either a Standard MIDI File or a MIDI 2.0 Clip File.
///
/// Use it when you do not know which one you have.
/// [`from_bytes`](Self::from_bytes) looks at the first bytes of the data, not
/// the file name, because both kinds are found under `.mid`. Match on the
/// result to get an [`Smf`] or a [`Clip`]. If you know the kind, read it as
/// that type with [`Smf::from_bytes`] or [`Clip::from_bytes`].
///
/// ```
/// use tutti_midi_file::MidiFile;
/// use tutti_midi_file::Smf;
/// use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
/// use tutti_midi_file::smf::track::Track;
///
/// let file = Smf::new(
///     Division::per_quarter_note(480),
///     Format::Format0(FirstTrack::new(Track::new())),
/// )?;
/// match MidiFile::from_bytes(&file.to_bytes())? {
///     MidiFile::Smf(read) => assert_eq!(read, file),
///     MidiFile::Clip(_) => unreachable!("the bytes begin with MThd"),
/// }
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// The enum is not `#[non_exhaustive]`, so a `match` over the two variants
/// needs no wildcard arm; adding a third kind would be a breaking change.
#[derive(Clone, Debug, PartialEq)]
pub enum MidiFile {
    /// A Standard MIDI File, whose bytes begin with the header chunk id.
    Smf(Smf),
    /// A MIDI 2.0 Clip File, whose bytes begin with `SMF2CLIP`.
    Clip(Clip),
}

impl From<Smf> for MidiFile {
    fn from(file: Smf) -> Self {
        Self::Smf(file)
    }
}

impl From<Clip> for MidiFile {
    fn from(file: Clip) -> Self {
        Self::Clip(file)
    }
}

impl MidiFile {
    /// The file extensions MIDI files use: `mid` and `midi` for Standard MIDI
    /// Files and `midi2` for Clip Files (M2-116 section 4.1).
    ///
    /// [`from_bytes`](Self::from_bytes) ignores the name, since files do not
    /// always use the extension for their kind.
    pub const EXTENSIONS: &'static [&'static str] = &["mid", "midi", "midi2"];

    /// Reads a MIDI file from `bytes`, detecting the kind from its first
    /// bytes: `MThd` for a Standard MIDI File, `SMF2CLIP` for a Clip File.
    ///
    /// # Errors
    ///
    /// - [`ReadError::Unrecognized`] when the magic matches neither kind (no
    ///   decoder ran).
    /// - [`ReadError::Smf`] for a Standard MIDI File that does not read, the
    ///   [`crate::smf::read::ReadError`] naming why.
    /// - [`ReadError::Clip`] for a Clip File that does not read, the
    ///   [`crate::clip::ReadError`] naming why.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ReadError> {
        match Kind::from_bytes(bytes) {
            Some(Kind::Smf) => Smf::from_bytes(bytes)
                .map(Self::Smf)
                .map_err(ReadError::Smf),
            Some(Kind::Clip) => Clip::from_bytes(bytes)
                .map(Self::Clip)
                .map_err(ReadError::Clip),
            None => Err(ReadError::Unrecognized),
        }
    }

    /// Returns the file as the bytes to store; see [`Smf::to_bytes`] and
    /// [`Clip::to_bytes`].
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::Smf(file) => file.to_bytes(),
            Self::Clip(file) => file.to_bytes(),
        }
    }

    /// Returns whether this is a Standard MIDI File or a Clip File.
    #[must_use]
    pub fn kind(&self) -> Kind {
        match self {
            Self::Smf(_) => Kind::Smf,
            Self::Clip(_) => Kind::Clip,
        }
    }
}
