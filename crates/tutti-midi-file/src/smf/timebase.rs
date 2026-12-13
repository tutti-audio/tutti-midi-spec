#[cfg(doc)]
use super::Smf;
use super::{Sequence, Shared};
#[cfg(doc)]
use crate::smf::Division;

/// A file's time ([`Smf::timebase`]): whether its tracks share
/// one timeline. What a tick counts is the [`Sequence::clock`].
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
