//! Which Member Channel a new note takes (M1-100 Appendix A.3, "Allocation of Notes to Member
//! Channels").

use core::cmp::Reverse;

use tutti_midi1::MidiChannel;

/// What a [`MemberChoice`] knows about one Member Channel when it picks one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Candidate {
    pub(super) channel: MidiChannel,
    pub(super) notes: u16,
    pub(super) plays_key: bool,
    pub(super) since_note_off: u32,
    pub(super) since_note_on: u32,
}

impl Candidate {
    /// A place not yet filled.
    pub(super) const NONE: Self = Self {
        channel: MidiChannel::MIN,
        notes: 0,
        plays_key: false,
        since_note_off: 0,
        since_note_on: 0,
    };

    /// Returns the Member Channel.
    #[must_use]
    pub const fn channel(&self) -> MidiChannel {
        self.channel
    }

    /// Returns how many notes it is playing (the spec's Active Notes).
    #[must_use]
    pub const fn notes(&self) -> u16 {
        self.notes
    }

    /// Returns whether one of its notes is on the same key as the new one.
    #[must_use]
    pub const fn plays_key(&self) -> bool {
        self.plays_key
    }

    /// Returns how many notes have been started since this channel last had a Note Off.
    ///
    /// A larger number means longer ago. A channel that never had one reads the count of all notes
    /// started. The count covers all zones.
    #[must_use]
    pub const fn since_note_off(&self) -> u32 {
        self.since_note_off
    }

    /// Returns how many notes have been started since this channel was last given one.
    #[must_use]
    pub const fn since_note_on(&self) -> u32 {
        self.since_note_on
    }
}

/// Decides which Member Channel a new note goes to.
///
/// Each note wants a channel to itself, but there may be more notes than channels. Implement this
/// to choose your own way, and pass it to
/// [`Sender::with_choice`](super::Sender::with_choice). [`LeastActive`] and [`IdleLongest`] are
/// ready made.
///
/// # Examples
///
/// A choice that always uses the lowest channel:
///
/// ```
/// use tutti_mpe::sender::{Candidate, MemberChoice, Sender};
/// use tutti_mpe::Zones;
///
/// struct Lowest;
///
/// impl MemberChoice for Lowest {
///     fn pick<'m>(&mut self, members: &'m [Candidate]) -> &'m Candidate {
///         &members[0]
///     }
/// }
///
/// let sender = Sender::<Zones, _>::with_choice(Lowest);
/// ```
pub trait MemberChoice {
    /// Returns the channel the new note takes.
    ///
    /// `members` are a zone's Member Channels, lowest first. It is never empty.
    fn pick<'m>(&mut self, members: &'m [Candidate]) -> &'m Candidate;
}

/// Picks the channel playing the fewest notes, and of those the one free the longest.
///
/// This is the default. It is what M1-100 Appendix A.3 (page 17) gives as the simplest workable
/// way: the lowest count of Active Notes, then the oldest last Note Off.
///
/// A released note goes on sounding on the channel it left. So the channel that was freed longest
/// ago is the safest to reuse. A.3 also allows preferring the channel that last played the same
/// note; this choice does not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LeastActive;

impl MemberChoice for LeastActive {
    fn pick<'m>(&mut self, members: &'m [Candidate]) -> &'m Candidate {
        members
            .iter()
            .min_by_key(|m| (m.notes, Reverse(m.since_note_off)))
            .unwrap_or(&members[0])
    }
}

/// Like [`LeastActive`], but avoids putting a key on a channel that is already playing it.
///
/// The note takes the unused channel that was released longest ago. When every channel is in use,
/// it shares one that does not play its key, if there is one. Among those it takes the one with the
/// fewest notes, then the one given a note longest ago. Of equal channels, the lowest wins.
///
/// # Why
///
/// Neither specification names a policy: the Sender determines the allocation (M1-100 Appendix
/// A.3, page 17; M2-120 Appendix B, page 27).
///
/// - Both require a controller to use an unused channel before sharing one (M1-100 section 2.2.4.1,
///   page 13; M2-120 section 3.6.1, page 26). The oldest last Note Off among unused ones is A.3's
///   and Appendix B's simplest way, as in [`LeastActive`].
/// - A.3 aims to keep identical notes apart, because stacked identical notes sound bad. Both
///   documents also say two channels may rightly play one note, and this choice allows it.
/// - Preferring the oldest Note On between shared channels is this crate's own rule.
///
/// A.3 and Appendix B also permit preferring the channel that last played a note number. This
/// choice does not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct IdleLongest;

impl MemberChoice for IdleLongest {
    fn pick<'m>(&mut self, members: &'m [Candidate]) -> &'m Candidate {
        members
            .iter()
            .min_by_key(|m| match m.notes {
                0 => (false, 0, Reverse(m.since_note_off)),
                notes => (m.plays_key, notes, Reverse(m.since_note_on)),
            })
            .unwrap_or(&members[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(channel: u8, notes: u16, since_note_off: u32) -> Candidate {
        Candidate {
            channel: MidiChannel::new(channel).unwrap(),
            notes,
            plays_key: false,
            since_note_off,
            since_note_on: 0,
        }
    }

    /// M1-100 Appendix A.3: the Channel with the lowest count of Active Notes, then the one
    /// with the oldest last Note Off.
    ///
    /// Spec: m1-100/tx/least-active-member
    #[test]
    fn the_fewest_notes_then_the_oldest_note_off_takes_the_note() {
        let picked = |members: &[Candidate]| LeastActive.pick(members).channel().get();
        let members = [member(1, 2, 90), member(2, 1, 3), member(3, 1, 8)];
        assert_eq!(picked(&members), 3);
        let idle = [member(1, 0, 4), member(2, 0, 9), member(3, 1, 20)];
        assert_eq!(picked(&idle), 2);
    }
}
