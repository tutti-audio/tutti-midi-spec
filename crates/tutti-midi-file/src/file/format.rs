use tutti_units::Unit;

/// The format word of an SMF header (SMF 1.0 section 2.1).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SmfFormat {
    /// Format 0: one track holding everything.
    SingleTrack,
    /// Format 1: simultaneous tracks of one timeline, the first usually
    /// carrying the tempo map.
    Parallel,
    /// Format 2: independent sequences, each with its own timeline. Their
    /// tracks are not merged and share no tempo map.
    Sequential,
    /// A format the specification does not define (3 and up): "A program
    /// encountering an unknown format ID may still read other MTrk chunks it
    /// finds from the file" (SMF 1.0 section 2.1). Its tracks are kept apart
    /// as a format 2 file's are, since nothing says they share a timeline,
    /// and the word is written back as it was read.
    Other(OtherSmfFormat),
}

/// The format word of an SMF whose format the specification does not
/// define: `3..=65535`. The words 0, 1 and 2 are [`SmfFormat`]'s named
/// formats, so one format is never spelled two ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "within 3..=65535", valid = |raw| raw >= 3))]
pub struct OtherSmfFormat(u16);

impl SmfFormat {
    /// The format word of the header.
    pub(crate) fn word(self) -> u16 {
        match self {
            Self::SingleTrack => 0,
            Self::Parallel => 1,
            Self::Sequential => 2,
            Self::Other(other) => other.get(),
        }
    }

    /// The format a header's `word` names.
    pub(crate) fn from_word(word: u16) -> Self {
        OtherSmfFormat::new(word).map_or_else(
            || match word {
                0 => Self::SingleTrack,
                1 => Self::Parallel,
                _ => Self::Sequential,
            },
            Self::Other,
        )
    }

    /// Whether the tracks are simultaneous parts of one timeline (formats 0
    /// and 1) and not independent sequences.
    pub(crate) fn shares_timeline(self) -> bool {
        matches!(self, Self::SingleTrack | Self::Parallel)
    }
}

#[cfg(test)]
mod tests;
