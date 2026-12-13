use tutti_units::Unit;

/// The format word of an SMF header whose format the specification does not
/// define: `3..=65535`. The words 0, 1 and 2 are [`Format`](super::Format)'s
/// named formats, so one format is never spelled two ways.
///
/// SMF 1.0 section 2.1: "A program encountering an unknown format ID may
/// still read other MTrk chunks it finds from the file, as format 1 or 2".
/// This crate reads one as format 2, each track its own pattern, since
/// nothing says the tracks share a timeline, and keeps the word to write it
/// back as it was read ([`Format::Format2`](super::Format::Format2)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "within 3..=65535", valid = |raw| raw >= 3))]
pub struct UndefinedFormat(u16);

/// The format of a file as the codec decides on it: which header word it
/// writes and whether its tracks share one timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Format 0.
    Format0,
    /// Format 1.
    Format1,
    /// Format 2, or an undefined word read as it.
    Format2(Option<UndefinedFormat>),
}

impl Kind {
    /// The format word of the header.
    pub(crate) fn word(self) -> u16 {
        match self {
            Self::Format0 => 0,
            Self::Format1 => 1,
            Self::Format2(None) => 2,
            Self::Format2(Some(undefined)) => undefined.get(),
        }
    }

    /// The format a header's `word` names.
    pub(crate) fn from_word(word: u16) -> Self {
        UndefinedFormat::new(word).map_or_else(
            || match word {
                0 => Self::Format0,
                1 => Self::Format1,
                _ => Self::Format2(None),
            },
            |undefined| Self::Format2(Some(undefined)),
        )
    }

    /// Whether the tracks are simultaneous parts of one timeline (formats 0
    /// and 1) and not independent sequences.
    pub(crate) fn shares_timeline(self) -> bool {
        matches!(self, Self::Format0 | Self::Format1)
    }
}

#[cfg(test)]
mod tests;
