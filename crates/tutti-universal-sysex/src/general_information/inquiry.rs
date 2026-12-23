//! The Device Inquiry of a MIDI 1.0 port (M1 p.40): the initiator's side of Identity Request
//! and Reply.
//!
//! A MIDI 1.0 port with no Function Blocks has no UMP Stream to ask what it is (M2-104
//! Appendix I), so the Endpoint Discovery of a [`tutti_ump::discovery::Initiator`] has
//! nobody to answer it. What a device of that kind can say about itself is its Identity
//! Reply: [`Message::IdentityRequest`] is written by [`Addressed::payload`] and
//! [`Message::IdentityReply`] is read by [`read`](crate::read()).
//!
//! An [`Inquiry`] asks a MIDI 1.0 device to identify itself, sending an Identity Request again
//! if no reply comes. It does not send anything or read the time itself. Each method adds
//! [`Action`]s to a collection you pass in, and you carry them out: send a packet, or record the
//! device's identity. Methods that depend on time take the current [`Instant`] as an argument.
//!
//! The MIDI 1.0 specification sets no timeout or retry count, so you choose both: a request that
//! gets no reply within the timeout is sent again, up to the number of attempts, and then the device is one
//! that does not answer, which is an ordinary MIDI 1.0 device and not an error (a device
//! that does not implement Device Inquiry simply never replies).

use core::num::NonZeroU8;
use core::time::Duration;

use tutti_midi1::device_inquiry::IdentityReply;
use tutti_ump::retry::Schedule;
use tutti_ump::{Form, Group, Instant, Ump, sysex7};

use super::Message;
use crate::universal::{NonRealTime, Universal};
use crate::{Addressed, Recipient};

/// Something the caller must do after calling an [`Inquiry`] method.
///
/// Specification: M1 p.40, "Device Inquiry"; the state machine is this crate's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    /// Send this packet to the device: the whole Identity Request, one SysEx7
    /// packet.
    Send(Ump),
    /// The device sent its Identity Reply (M1 p.40); its identity is the one given.
    Reply(IdentityReply),
    /// The device never replied; it is a MIDI 1.0 device with no known
    /// identity.
    GaveUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// The request was sent, the last time as the retry says.
    Asking(Schedule),
    Done,
}

/// The initiator of one Identity Request on one MIDI 1.0 port.
///
/// Specification: M1 p.40, "Device Inquiry"; the state machine is this crate's.
#[derive(Clone, Debug)]
pub struct Inquiry {
    /// The Identity Request to every device, one SysEx7 packet on the port's Group.
    request: Ump,
    phase: Phase,
}

impl Inquiry {
    /// An inquiry on `group`, started at `now`; the request to send first is in `out`. A
    /// request that gets no reply within `timeout` is sent again, up to `attempts` sends in
    /// all, the first included.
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

    /// When the inquiry next needs [`on_timeout`](Self::on_timeout), or `None`
    /// once it is over.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        match self.phase {
            Phase::Asking(retry) => retry.deadline(),
            Phase::Done => None,
        }
    }

    /// Whether the inquiry has ended, with a reply or without.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.phase == Phase::Done
    }

    /// Tells the inquiry that the device sent an Identity Reply. Only the first reply counts: a
    /// second reply, or one after the inquiry gave up, adds nothing to `out`.
    pub fn on_reply(&mut self, identity: IdentityReply, out: &mut impl Extend<Action>) {
        if matches!(self.phase, Phase::Asking(_)) {
            self.phase = Phase::Done;
            out.extend([Action::Reply(identity)]);
        }
    }

    /// Tells the inquiry that time `now` has been reached. If the timeout since the last request
    /// has passed, adds a new request to `out`, or [`Action::GaveUp`] after the last attempt.
    /// Calling it early does nothing.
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
