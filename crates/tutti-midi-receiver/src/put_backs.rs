//! How often an instrument was put back, by what, and in which order: what a chase compares to
//! know what its target has not had.

use tutti_midi1::MidiChannel;

/// A kind of message that puts values of an instrument back, further than the values it leaves
/// behind tell.
///
/// The layers above count theirs here too, so that the kinds of all of them have one order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PutBack {
    /// A GM System On or Off, or a System Reset.
    System,
    /// A Downloadable Sounds System On.
    DownloadableSounds,
    /// An MPE Configuration Message of the Lower Zone.
    LowerZone,
    /// An MPE Configuration Message of the Upper Zone.
    UpperZone,
    /// A Reset All Controllers of a channel.
    Controllers(MidiChannel),
    /// A Per-Note Management message that reset a note of a channel.
    Notes(MidiChannel),
}

const KINDS: usize = 4 + 2 * 16;

impl PutBack {
    fn index(self) -> usize {
        match self {
            Self::System => 0,
            Self::DownloadableSounds => 1,
            Self::LowerZone => 2,
            Self::UpperZone => 3,
            Self::Controllers(channel) => 4 + channel.index(),
            Self::Notes(channel) => 20 + channel.index(),
        }
    }

    /// Every kind.
    fn all() -> impl Iterator<Item = Self> {
        [
            Self::System,
            Self::DownloadableSounds,
            Self::LowerZone,
            Self::UpperZone,
        ]
        .into_iter()
        .chain(MidiChannel::all().map(Self::Controllers))
        .chain(MidiChannel::all().map(Self::Notes))
    }
}

/// For each [`PutBack`], how many of it a receiver has read, and where the last one came among
/// those of the others.
///
/// A chase to a record of an instrument with an unknown start
/// ([`Checkpoint::for_unknown_instrument`](crate::Checkpoint::for_unknown_instrument)), and no
/// other, sends its target the kinds of which the source has more than the record, in the order their last ones came, and then has the record take the source's counts,
/// lower ones too.
///
/// A receiver reset by its caller starts its counts over, as it reads a song from its start
/// again; a record keeps what its target has had. A receiver given only the packets of a chase
/// has counted only what the chase sent.
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::{PutBack, PutBacks};
///
/// let mut source = PutBacks::default();
/// let mut record = PutBacks::default();
/// source.count_one(PutBack::System);
/// assert_eq!(source.next_due(&record, u32::MAX, |_| true), Some((PutBack::System, 1)));
/// record.set_count(PutBack::System, source.count(PutBack::System));
/// assert_eq!(source.next_due(&record, u32::MAX, |_| true), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PutBacks {
    clock: u32,
    counts: [u32; KINDS],
    /// When each came last, by `clock`, and 0 where none is to be sent again.
    last: [u32; KINDS],
}

impl Default for PutBacks {
    fn default() -> Self {
        Self {
            clock: 0,
            counts: [0; KINDS],
            last: [0; KINDS],
        }
    }
}

impl PutBacks {
    /// Returns how many of `kind` were read.
    #[must_use]
    pub fn count(&self, kind: PutBack) -> u32 {
        self.counts[kind.index()]
    }

    /// Returns when the last one of `kind` came, as a number that grows with each of any kind,
    /// or 0 if none is to be sent again.
    #[must_use]
    pub fn last(&self, kind: PutBack) -> u32 {
        self.last[kind.index()]
    }

    /// Counts one more of `kind`, the last of all.
    pub fn count_one(&mut self, kind: PutBack) {
        self.clock = self.clock.saturating_add(1);
        let index = kind.index();
        self.counts[index] = self.counts[index].saturating_add(1);
        self.last[index] = self.clock;
    }

    /// Returns the kind `record` is to be sent next, with its [`last`](Self::last): of those
    /// `includes` says, the one that came first, before `before`, and of which `record` has
    /// fewer than this.
    #[must_use]
    pub fn next_due(
        &self,
        record: &Self,
        before: u32,
        includes: impl Fn(PutBack) -> bool,
    ) -> Option<(PutBack, u32)> {
        PutBack::all()
            .filter(|&kind| includes(kind) && self.count(kind) > record.count(kind))
            .map(|kind| (kind, self.last(kind)))
            .filter(|&(_, last)| last != 0 && last < before)
            .min_by_key(|&(_, last)| last)
    }

    /// Sets how many of `kind` this record has been sent.
    pub fn set_count(&mut self, kind: PutBack, count: u32) {
        self.counts[kind.index()] = count;
    }

    /// Sets this record's counts to those of `source`, lower ones too.
    pub fn set_counts(&mut self, source: &Self) {
        self.counts = source.counts;
    }
}
