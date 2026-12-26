//! What a [`NoteSender`](super::NoteSender) did not send as it was given.

use tutti_units::Losses;

/// What a [`NoteSender`](super::NoteSender) refused, dropped or sent late so far. What is lost or
/// late is a [`Losses`]; the rest are plain counts. Each stops at its limit.
///
/// # Examples
///
/// ```
/// use tutti_ump::sender::Counts;
///
/// let one = Counts { collisions: 1, ..Counts::default() };
/// assert_eq!((one + one).collisions, 2);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Counts {
    /// Note Ons not sent: the sender was full, the output refused the packet, or the output
    /// note still had a Note Off to deliver that the output refused again.
    pub refused_notes: Losses,
    /// Note Ons the map gave no output for, such as a note moved out of range. That is what
    /// the map asks for, so it is no loss.
    pub dropped_notes: u64,
    /// Per-note messages and Portamento Controls dropped with their note.
    pub dropped_messages: u64,
    /// Other messages the output refused. They are lost.
    pub refused_messages: Losses,
    /// Note Offs the output refused. Each is kept and sent again, and is counted once.
    pub late_note_offs: Losses,
    /// Note Offs that matched no Note On, and were not sent. Nothing sounded for them, so
    /// nothing is lost.
    pub unmatched_note_offs: u64,
    /// Note Ons sent on an output note that another input note was already sounding.
    pub collisions: u64,
}

impl core::ops::Add for Counts {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        let add = u64::saturating_add;
        Self {
            refused_notes: self.refused_notes + other.refused_notes,
            dropped_notes: add(self.dropped_notes, other.dropped_notes),
            dropped_messages: add(self.dropped_messages, other.dropped_messages),
            refused_messages: self.refused_messages + other.refused_messages,
            late_note_offs: self.late_note_offs + other.late_note_offs,
            unmatched_note_offs: add(self.unmatched_note_offs, other.unmatched_note_offs),
            collisions: add(self.collisions, other.collisions),
        }
    }
}

pub(super) fn count(counter: &mut u64) {
    *counter = counter.saturating_add(1);
}
