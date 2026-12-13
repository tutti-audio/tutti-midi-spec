#[cfg(doc)]
use super::StandardMidiFile;
use super::{Sequence, Shared};
#[cfg(doc)]
use crate::SmfDivision;

/// A file's time ([`StandardMidiFile::timebase`]): whether its tracks share
/// one timeline. What a tick counts is the [`Sequence::division`].
#[derive(Clone, Debug)]
pub enum Timebase<'a> {
    /// The tracks share one timeline: an SMF of format 0 or 1. It merges its
    /// tracks' events, and a metrical one has a clip.
    Shared(Shared<'a>),
    /// Each track is an independent sequence with its own tempo map: an SMF of
    /// format 2, or above 2. It has no one timeline, so no merged events and no
    /// clip.
    Sequences(Vec<Sequence<'a>>),
}
