//! The Auto Follow clock of a cue list, and whether a cue has passed its Go Time on it.

use core::time::Duration;

use tutti_universal_sysex::show_control::CueField;
use tutti_universal_sysex::tutti_ump::Instant;

/// Where an Auto Follow cue stands against the clock of its list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arm {
    /// The clock has yet to reach its Go Time.
    Ahead,
    /// The clock has reached it, and the cue is yet to be started.
    Due,
    /// The clock is past it: it is not started again until the clock is moved back.
    Passed,
}

/// The Go Time of an Auto Follow cue, and where the cue stands.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Follow {
    pub(crate) go: Duration,
    pub(crate) arm: Arm,
}

impl Follow {
    /// The clock was put at `to` from `from`, by a command or a jump of the time code: a cue
    /// skipped over is passed, and one ahead again after a move back is armed again.
    pub(crate) fn moved(&mut self, from: Duration, to: Duration) {
        if to > from && self.go < to && self.arm == Arm::Ahead {
            self.arm = Arm::Passed;
        } else if to < from && self.go >= to {
            self.arm = Arm::Ahead;
        }
    }
}

/// MIDI Time Code chase, from MTC_CHASE_ON to MTC_CHASE_OFF.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Chase {
    /// Whether the clock was counting when the chase began.
    pub(crate) was_counting: bool,
    /// Whether the clock holds a time of the time code, so that the next reading of a running
    /// source goes on from it.
    pub(crate) following: bool,
}

/// The clock of one cue list.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock {
    pub(crate) list: Option<CueField>,
    /// The time at `at`.
    time: Duration,
    at: Instant,
    pub(crate) counting: bool,
    pub(crate) chase: Option<Chase>,
}

impl Clock {
    /// A clock at zero, not counting.
    pub(crate) const fn new(list: Option<CueField>, at: Instant) -> Self {
        Self {
            list,
            time: Duration::ZERO,
            at,
            counting: false,
            chase: None,
        }
    }

    /// Whether the clock counts by itself now: it is started, and no time code holds it.
    pub(crate) fn is_running(&self) -> bool {
        self.counting && !self.chase.is_some_and(|chase| chase.following)
    }

    /// The time at `now`.
    pub(crate) fn time_at(&self, now: Instant) -> Duration {
        if self.is_running() {
            self.time.saturating_add(now.duration_since(self.at))
        } else {
            self.time
        }
    }

    /// Takes the time on to `now`, so that what changes next changes from there.
    pub(crate) fn tick(&mut self, now: Instant) {
        self.time = self.time_at(now);
        self.at = self.at.max(now);
    }

    /// Puts the clock at `time`, and returns what it showed before.
    pub(crate) fn set(&mut self, time: Duration) -> Duration {
        core::mem::replace(&mut self.time, time)
    }

    /// The instant a running clock reaches `go`.
    pub(crate) fn instant_of(&self, go: Duration) -> Option<Instant> {
        self.at.checked_add(go.saturating_sub(self.time))
    }
}
