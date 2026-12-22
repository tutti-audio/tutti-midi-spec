use super::read::Change;
use super::{Kind, OpeningFields};
use crate::smf::header::Division;
use crate::smf::track::Track;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// What an SMF holds, read or authored: the header's format and division and the tracks.
pub(crate) struct SmfParts {
    pub(crate) kind: Kind,
    pub(crate) division: Division,
    pub(crate) tracks: Vec<Track>,
    /// Each track's Sequence Number and SMPTE Offset.
    pub(crate) openings: Vec<OpeningFields>,
    /// The notice of the first track.
    pub(crate) copyright: Option<Box<[u8]>>,
    /// Where the parts came from.
    pub(crate) source: Source,
}

/// Where the parts of a file being built came from.
pub(crate) enum Source {
    /// A caller's [`Format`](crate::smf::header::Format): bound by the rules a writer keeps.
    Authored,
    /// A read, with what it changed to make the tracks writable: a read keeps a
    /// file that breaks those rules.
    Read(Vec<Change>),
}
