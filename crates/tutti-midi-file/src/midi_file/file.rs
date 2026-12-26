//! [`MidiFile`]: either kind of file.

use super::{Kind, ReadError};
use crate::Clip;
use crate::Smf;
use alloc::vec::Vec;

/// A MIDI file of either kind: a `.mid` or a `.midi2`.
///
/// Use it when a user can hand you either. [`from_bytes`](Self::from_bytes) looks at the first
/// bytes, not the file name, because both kinds turn up as `.mid`. If you know the kind, use
/// [`Smf`] or [`Clip`] directly.
///
/// # Examples
///
/// Reading a file and matching on what it is:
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
    /// A Standard MIDI File, whose bytes begin with `MThd`.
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
    /// The file name endings MIDI files use: `mid`, `midi` and `midi2`.
    ///
    /// `midi2` is for Clip Files (M2-116 section 4.1). Use this list to filter a file dialog;
    /// [`from_bytes`](Self::from_bytes) ignores the name.
    pub const EXTENSIONS: &'static [&'static str] = &["mid", "midi", "midi2"];

    /// Reads a file of either kind from bytes.
    ///
    /// # Errors
    ///
    /// - [`ReadError::Unrecognized`] if the bytes start like neither kind.
    /// - [`ReadError::Smf`] for a Standard MIDI File that does not read.
    /// - [`ReadError::Clip`] for a Clip File that does not read.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::MidiFile;
    /// use tutti_midi_file::midi_file::ReadError;
    ///
    /// assert!(matches!(MidiFile::from_bytes(b"RIFF"), Err(ReadError::Unrecognized)));
    /// // The right signature, but the file stops there.
    /// assert!(matches!(MidiFile::from_bytes(b"MThd"), Err(ReadError::Smf(_))));
    /// ```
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

    /// Returns the file as bytes, ready to store.
    ///
    /// See [`Smf::to_bytes`] and [`Clip::to_bytes`].
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::MidiFile;
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// let bytes = MidiFile::from(file.clone()).to_bytes();
    /// assert_eq!(bytes, file.to_bytes());
    /// assert!(bytes.starts_with(b"MThd"));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::Smf(file) => file.to_bytes(),
            Self::Clip(file) => file.to_bytes(),
        }
    }

    /// Returns which kind of file this is.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_file::{MidiFile, midi_file::Kind};
    /// # use tutti_midi_file::{Smf, Tick};
    /// # use tutti_midi_file::smf::header::{Division, FirstTrack, Format};
    /// # use tutti_midi_file::smf::track::Track;
    /// # use tutti_midi1::{MidiChannel, U7, channel_voice::NoteNumber};
    /// # // One quarter note of middle C at 480 ticks per quarter note.
    /// # let track = Track::new().note(Tick::new(0), Tick::new(480), MidiChannel::MIN, NoteNumber::new(60).unwrap(), U7::new(100).unwrap());
    /// # let file = Smf::new(Division::per_quarter_note(480), Format::Format0(FirstTrack::new(track)))?;
    /// assert_eq!(MidiFile::from(file).kind(), Kind::Smf);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn kind(&self) -> Kind {
        match self {
            Self::Smf(_) => Kind::Smf,
            Self::Clip(_) => Kind::Clip,
        }
    }
}
