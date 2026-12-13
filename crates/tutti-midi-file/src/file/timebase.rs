#[cfg(doc)]
use super::StandardMidiFile;
use super::{MetricalSequences, MetricalView, SmpteSequences, SmpteView};
#[cfg(doc)]
use crate::SmfDivision;

/// A file's time ([`StandardMidiFile::timebase`]): what its ticks count, and whether
/// its tracks share one timeline. A file is one of the four as a whole, so the
/// choice is made once, here.
#[derive(Clone, Copy, Debug)]
pub enum Timebase<'a> {
    /// Ticks are fractions of a quarter note and the tracks share one
    /// timeline: an SMF of format 0 or 1 with a metrical [`SmfDivision`]. It
    /// has a beat grid, a tempo map and a clip.
    Metrical(MetricalView<'a>),
    /// Ticks are fractions of a second and the tracks share one timeline: an
    /// SMF of format 0 or 1 with an [`SmfDivision::Smpte`] division. It has no
    /// beat grid, so its beats come from a tempo map the caller gives
    /// ([`SmpteView::timelines`]).
    Smpte(SmpteView<'a>),
    /// Ticks are fractions of a quarter note and each track is an independent
    /// sequence with its own tempo map: an SMF of format 2, or above 2, with a
    /// metrical division. It has no one timeline, so no merged events and no
    /// clip.
    MetricalSequences(MetricalSequences<'a>),
    /// Ticks are fractions of a second and each track is an independent
    /// sequence: an SMF of format 2, or above 2, with an
    /// [`SmfDivision::Smpte`] division.
    SmpteSequences(SmpteSequences<'a>),
}

impl<'a> Timebase<'a> {
    /// The metrical view of one timeline, `None` for any other kind of file.
    #[must_use]
    pub fn metrical(self) -> Option<MetricalView<'a>> {
        match self {
            Self::Metrical(file) => Some(file),
            _ => None,
        }
    }
}
