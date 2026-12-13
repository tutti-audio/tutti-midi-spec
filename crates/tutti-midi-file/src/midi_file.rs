//! [`MidiFile`]: a file whose kind the caller does not know, read from its
//! bytes.

use crate::{ClipFile, MidiFileKind, ReadError, StandardMidiFile};

/// A MIDI file of the kind its bytes say: a [`StandardMidiFile`] or a
/// [`ClipFile`].
///
/// `.mid` is worn by both kinds alike, so the kind is decided by the leading
/// bytes ([`MidiFileKind::from_bytes`]), never by the name. This is the one place
/// that does not know the kind; the app matches it and holds the kind's own
/// type from there. A caller who knows the kind reads it as that type
/// ([`StandardMidiFile::from_bytes`], [`ClipFile::from_bytes`]).
///
/// ```
/// use tutti_midi_file::{Layout, LeadTrack, MidiFile, SmfDivision, StandardMidiFile, Track};
///
/// let file = StandardMidiFile::new(
///     SmfDivision::per_quarter(480),
///     Layout::Format0(LeadTrack::new(Track::new())),
/// )?;
/// match MidiFile::from_bytes(&file.to_bytes())? {
///     MidiFile::Standard(read) => assert_eq!(read, file),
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
    Standard(StandardMidiFile),
    /// A MIDI 2.0 Clip File, whose bytes begin with `SMF2CLIP`.
    Clip(ClipFile),
}

impl From<StandardMidiFile> for MidiFile {
    fn from(file: StandardMidiFile) -> Self {
        Self::Standard(file)
    }
}

impl From<ClipFile> for MidiFile {
    fn from(file: ClipFile) -> Self {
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
    ///   [`SmfReadError`](crate::SmfReadError) naming why.
    /// - [`ReadError::Clip`] for a Clip File that does not read, the
    ///   [`ClipReadError`](crate::ClipReadError) naming why.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ReadError> {
        match MidiFileKind::from_bytes(bytes) {
            Some(MidiFileKind::StandardMidiFile) => StandardMidiFile::from_bytes(bytes)
                .map(Self::Standard)
                .map_err(ReadError::Smf),
            Some(MidiFileKind::ClipFile) => ClipFile::from_bytes(bytes)
                .map(Self::Clip)
                .map_err(ReadError::Clip),
            None => Err(ReadError::UnknownFormat),
        }
    }

    /// The file as bytes, as its kind writes them.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::Standard(file) => file.to_bytes(),
            Self::Clip(file) => file.to_bytes(),
        }
    }

    /// Which kind of file this is.
    #[must_use]
    pub fn kind(&self) -> MidiFileKind {
        match self {
            Self::Standard(_) => MidiFileKind::StandardMidiFile,
            Self::Clip(_) => MidiFileKind::ClipFile,
        }
    }
}
