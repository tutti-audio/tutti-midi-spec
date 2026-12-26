//! Asking a MIDI 1.0 device to identify itself, and asking again if it stays quiet (M1 p.40).
//!
//! A MIDI 1.0 port has no other way to say what it is: MIDI 2.0's discovery
//! ([`tutti_ump::discovery::Initiator`]) needs Function Blocks, which such a port lacks (M2-104
//! Appendix I).
//!
//! [`Inquiry`] sends nothing and reads no clock itself. Each method adds [`Action`]s to a
//! collection you pass in, and you carry them out. Methods that depend on time take the current
//! [`Instant`].
//!
//! The specification sets no timeout or retry count, so you choose both. A request with no reply
//! within the timeout is sent again, up to your number of attempts. A device that never answers is
//! an ordinary MIDI 1.0 device without Device Inquiry, not an error.

use core::num::NonZeroU8;
use core::time::Duration;

use tutti_midi1::device_inquiry::IdentityReply;
use tutti_ump::retry::Schedule;
use tutti_ump::{Form, Group, Instant, Ump, sysex7};

use super::Message;
use crate::universal::{NonRealTime, Universal};
use crate::{Addressed, Recipient};

/// Something you must do after calling an [`Inquiry`] method.
///
/// Specification: M1 p.40, "Device Inquiry"; the state machine is this crate's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// Send this packet to the device. It is the whole Identity Request.
    Send(Ump),
    /// The device answered; this is its identity (M1 p.40).
    Reply(IdentityReply),
    /// The device never answered, so its identity stays unknown.
    GaveUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// The request was sent, the last time as the retry says.
    Asking(Schedule),
    Done,
}

/// One Identity Request to one MIDI 1.0 port, with its retries.
///
/// # Examples
///
/// Two attempts, a second apart, and no answer. Time is whatever you pass in:
///
/// ```
/// use core::num::NonZeroU8;
/// use core::time::Duration;
/// use tutti_ump::{Group, Instant};
/// use tutti_universal_sysex::general_information::{Action, Inquiry};
///
/// let start = Instant::from_micros(0);
/// let timeout = Duration::from_secs(1);
/// let attempts = NonZeroU8::new(2).unwrap();
/// let mut actions = Vec::new();
/// let mut inquiry = Inquiry::new(Group::MIN, timeout, attempts, start, &mut actions);
/// assert!(matches!(actions[..], [Action::Send(_)]));
///
/// actions.clear();
/// inquiry.on_timeout(start + timeout, &mut actions);
/// assert!(matches!(actions[..], [Action::Send(_)])); // the second attempt
///
/// actions.clear();
/// inquiry.on_timeout(start + timeout + timeout, &mut actions);
/// assert_eq!(actions, [Action::GaveUp]);
/// assert!(inquiry.is_done());
/// ```
///
/// Specification: M1 p.40, "Device Inquiry"; the state machine is this crate's.
#[derive(Clone, Debug)]
pub struct Inquiry {
    /// The Identity Request to every device, one SysEx7 packet on the port's Group.
    request: Ump,
    phase: Phase,
}

impl Inquiry {
    /// Starts an inquiry on `group` at `now`, and adds the first request to `out`.
    ///
    /// A request with no reply within `timeout` is sent again, up to `attempts` sends in all, the
    /// first included. See [the type's example](Self#examples).
    #[must_use]
    #[expect(
        clippy::missing_panics_doc,
        reason = "tutti_ump yields the packets of a part through an iterator; the four-byte request is one packet"
    )]
    pub fn new(
        group: Group,
        timeout: Duration,
        attempts: NonZeroU8,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Self {
        let payload = Addressed {
            device_id: Recipient::AllCall,
            message: Universal::NonRealTime(NonRealTime::GeneralInformation(
                Message::IdentityRequest,
            )),
        }
        .payload();
        // A part is at least one packet, and four bytes fit in one (at most six do).
        let request = sysex7::Packets::from_part(group, payload.as_slice(), Form::Complete)
            .next()
            .expect("a SysEx7 part is at least one packet");
        let inquiry = Self {
            request,
            phase: Phase::Asking(Schedule::new(now, timeout, attempts)),
        };
        out.extend([Action::Send(request)]);
        inquiry
    }

    /// Returns when to call [`on_timeout`](Self::on_timeout) next, or `None` once it is over.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        match self.phase {
            Phase::Asking(retry) => retry.deadline(),
            Phase::Done => None,
        }
    }

    /// Returns whether the inquiry has ended, with a reply or without.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.phase == Phase::Done
    }

    /// Tells the inquiry that an Identity Reply arrived.
    ///
    /// Only the first reply counts. A second one, or one after it gave up, adds nothing to `out`.
    ///
    /// # Examples
    ///
    /// ```
    /// use core::num::NonZeroU8;
    /// use core::time::Duration;
    /// use tutti_midi1::{U7, U14};
    /// use tutti_midi1::device_inquiry::IdentityReply;
    /// use tutti_midi1::sysex::ManufacturerId;
    /// use tutti_ump::{Group, Instant};
    /// use tutti_universal_sysex::general_information::{Action, Inquiry};
    ///
    /// let now = Instant::from_micros(0);
    /// let mut actions = Vec::new();
    /// let timeout = Duration::from_secs(1);
    /// let mut inquiry = Inquiry::new(Group::MIN, timeout, NonZeroU8::MIN, now, &mut actions);
    /// let identity = IdentityReply {
    ///     manufacturer: ManufacturerId::NON_COMMERCIAL,
    ///     family_code: U14::MIN,
    ///     family_member_code: U14::MIN,
    ///     software_revision_level: [U7::MIN; 4].into(),
    /// };
    /// actions.clear();
    /// inquiry.on_reply(identity, &mut actions);
    /// assert_eq!(actions, [Action::Reply(identity)]);
    /// assert!(inquiry.is_done());
    /// ```
    pub fn on_reply(&mut self, identity: IdentityReply, out: &mut impl Extend<Action>) {
        if matches!(self.phase, Phase::Asking(_)) {
            self.phase = Phase::Done;
            out.extend([Action::Reply(identity)]);
        }
    }

    /// Tells the inquiry that the time is now `now`.
    ///
    /// If the timeout since the last request has passed, this adds a new request to `out`, or
    /// [`Action::GaveUp`] after the last attempt. Calling it early does nothing.
    ///
    /// See [the type's example](Self#examples).
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action>) {
        let Phase::Asking(mut retry) = self.phase else {
            return;
        };
        if !retry.is_due(now) {
            return;
        }
        if retry.is_exhausted() {
            self.phase = Phase::Done;
            out.extend([Action::GaveUp]);
            return;
        }
        retry.resend(now);
        self.phase = Phase::Asking(retry);
        out.extend([Action::Send(self.request)]);
    }
}
