//! Which Member Channel a new note takes: the sender's to choose (M1-100 Appendix A.3,
//! "Allocation of Notes to Member Channels").

use core::cmp::Reverse;

use tutti_midi1::MidiChannel;

/// One Member Channel as a [`MemberChoice`] sees it.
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

    /// The Member Channel.
    #[must_use]
    pub const fn channel(&self) -> MidiChannel {
        self.channel
    }

    /// How many notes it plays: its Active Notes.
    #[must_use]
    pub const fn notes(&self) -> u16 {
        self.notes
    }

    /// Whether one of them is the new note's key.
    #[must_use]
    pub const fn plays_key(&self) -> bool {
        self.plays_key
    }

    /// How many notes have been struck in the zones since its last Note Off. The more, the
    /// longer ago; a channel that has had none reads all of them.
    #[must_use]
    pub const fn since_note_off(&self) -> u32 {
        self.since_note_off
    }

    /// How many notes have been struck in the zones since it was last given one.
    #[must_use]
    pub const fn since_note_on(&self) -> u32 {
        self.since_note_on
    }
}

/// How a [`Sender`](super::Sender) allocates a new note to a Member Channel.
pub trait MemberChoice {
    /// The one of `members`, a zone's Member Channels (never empty, lowest first), the note
    /// takes.
    fn pick<'m>(&mut self, members: &'m [Candidate]) -> &'m Candidate;
}

/// The choice M1-100 Appendix A.3 (page 17) gives as the simplest workable implementation: the
/// Member Channel with the lowest count of Active Notes, and of those the one with the oldest
/// last Note Off.
///
/// A.3 also allows a controller to prefer the Member that last played the same Note Number.
/// That is left out: a note's release still sounds on the channel it was freed from, and this
/// choice keeps the channel freed longest ago for the next note whatever its key.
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

/// The choice that keeps a key off a Member Channel that already plays it: the note takes the
/// unoccupied Member Channel with the oldest last Note Off; with none unoccupied, it shares a
/// Member Channel that does not play its key, if there is one, and of those the one with the
/// fewest Active Notes, then the one given a note longest ago. The lowest Channel takes a tie.
///
/// Neither specification names a policy: the Sender determines the allocation (M1-100 Appendix
/// A.3, page 17; M2-120 Appendix B, page 27).
///
/// - **An unoccupied Channel first**, and a shared one only when there is none, is what both
///   require of a controller (M1-100 section 2.2.4.1, page 13; M2-120 section 3.6.1, page 26).
///   Which of them, by the oldest last Note Off, is A.3's and Appendix B's simplest
///   implementation, as [`LeastActive`] has it.
/// - **Keeping identical Note Numbers apart** is A.3's aim when it prefers the Channel that
///   last played a Note Number for that number again: stacked identical notes sound bad. Both
///   also say two Channels may rightly play one number, which this choice leaves to happen.
/// - **The oldest Note On** as the last rule between shared Channels is this choice's own.
///
/// A.3 and Appendix B also permit preferring, for a Note Number, the Channel that last played
/// it. That is not done here.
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
