//! [`MidiFile`]: a file whose kind the caller does not know, read from its
//! bytes.

use crate::clip::Clip;
use crate::smf::Smf;
use crate::{MidiFileKind, ReadError};

/// A MIDI file of the kind its bytes say: a [`Smf`] or a
/// [`Clip`].
///
/// `.mid` is worn by both kinds alike, so the kind is decided by the leading
/// bytes ([`MidiFileKind::from_bytes`]), never by the name. This is the one place
/// that does not know the kind; the app matches it and holds the kind's own
/// type from there. A caller who knows the kind reads it as that type
/// ([`Smf::from_bytes`], [`Clip::from_bytes`]).
///
/// ```
/// use tutti_midi_file::MidiFile;
/// use tutti_midi_file::smf::{Format, FirstTrack, Division, Smf, Track};
///
/// let file = Smf::new(
///     Division::per_quarter(480),
///     Format::Format0(FirstTrack::new(Track::new())),
/// )?;
/// match MidiFile::from_bytes(&file.to_bytes())? {
///     MidiFile::Smf(read) => assert_eq!(read, file),
///     MidiFile::Clip(_) => unreachable!("the bytes begin with MThd"),
/// }
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// A `match` on it is exhaustive over the two kinds of MIDI file and takes no
/// wildcard arm.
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
    /// The extensions a MIDI file of either kind is found under.
    ///
    /// `.mid` and `.midi` are the Standard MIDI File's; a Clip File "shall use
    /// the file extension .midi2" (M2-116 section 4.1). A reader handles all
    /// three the same way, detecting rather than trusting any of them.
    pub const EXTENSIONS: &'static [&'static str] = &["mid", "midi", "midi2"];

    /// Decodes a complete MIDI file from `bytes`, detecting the kind from its
    /// magic: the header chunk id for a Standard MIDI File, `SMF2CLIP` for a
    /// Clip File.
    ///
    /// # Errors
    ///
    /// - [`ReadError::UnknownFormat`] when the magic matches neither kind (no
    ///   decoder ran).
    /// - [`ReadError::Smf`] for a Standard MIDI File that does not read, the
    ///   [`crate::smf::ReadError`] naming why.
    /// - [`ReadError::Clip`] for a Clip File that does not read, the
    ///   [`crate::clip::ReadError`] naming why.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ReadError> {
        match MidiFileKind::from_bytes(bytes) {
            Some(MidiFileKind::Smf) => Smf::from_bytes(bytes)
                .map(Self::Smf)
                .map_err(ReadError::Smf),
            Some(MidiFileKind::Clip) => Clip::from_bytes(bytes)
                .map(Self::Clip)
                .map_err(ReadError::Clip),
            None => Err(ReadError::UnknownFormat),
        }
    }

    /// The file as bytes, as its kind writes them.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::Smf(file) => file.to_bytes(),
            Self::Clip(file) => file.to_bytes(),
        }
    }

    /// Which kind of file this is.
    #[must_use]
    pub fn kind(&self) -> MidiFileKind {
        match self {
            Self::Smf(_) => MidiFileKind::Smf,
            Self::Clip(_) => MidiFileKind::Clip,
        }
    }
}
