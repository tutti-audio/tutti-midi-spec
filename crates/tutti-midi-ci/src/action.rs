//! [`Action`]: what a MIDI-CI machine asks its driver to do, and [`Event`], what the Management core
//! tells it.

use {
    super::{DataControl, Muid, ProfileId, ReportScope},
    crate::{message, profile},
};

/// What a machine asks its driver to do next: send a message, or take note of an
/// event `E` of the machine (a [`Event`], a [`profile_initiator::Event`](crate::profile_initiator::Event), a
/// [`ProcessEvent`](crate::ProcessEvent) or a Property Exchange event).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Action<E> {
    /// Send this message to the peer(s) on the connection.
    Send(message::Message),
    /// A fact the machine reports.
    Event(E),
}

impl<E> Action<E> {
    /// The message to send, or `None` for an event.
    #[must_use]
    pub fn message(&self) -> Option<&message::Message> {
        match self {
            Self::Send(message) => Some(message),
            Self::Event(_) => None,
        }
    }
}

/// What the Management core ([`Device`](crate::device::Device)) reports to its driver.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Event {
    /// A peer answered the Discovery: [`Device::peer`](crate::device::Device::peer) has it.
    Found(Muid),
    /// What a peer's entry holds changed (its Product Instance Id arrived).
    Updated(Muid),
    /// A peer is gone: invalidated, in collision, or dropped with the device's
    /// own MUID. Whatever the caller keyed to it ends.
    Lost(Muid),
    /// The device's MUID changed (§5.9, §3.3.1): every Transaction under the old
    /// one has ended and a new round is on its way.
    MuidChanged {
        /// The MUID that is no longer the device's.
        old: Muid,
        /// The device's MUID now.
        new: Muid,
    },
    /// The Discovery round's window ([`DISCOVERY_WINDOW`](super::DISCOVERY_WINDOW)) has ended.
    WindowClosed,
    /// A peer's Set Profile On or Off changed a Profile the device offers
    /// ([`Device::offer_profiles`](crate::device::Device::offer_profiles)); the Report was sent with it.
    ProfileSwitched {
        /// The peer that asked.
        peer: Muid,
        /// The Profile.
        profile: ProfileId,
        /// Where, and the Channels it uses there.
        target: profile::Target,
        /// What the Profile is now.
        state: profile::State,
    },
    /// A peer asked for a MIDI Message Report (M2-101 §9.5) of a device that
    /// declares Process Inquiry. The device answers none of it: the caller owns the
    /// state to report, and sends the Reply to MIDI Message Report, the messages
    /// and the End of MIDI Message Report, in that order (§9.6 to §9.8), on the
    /// scope's Device ID.
    ReportAsked {
        /// The peer that asked, the one the report goes to.
        peer: Muid,
        /// How much to report.
        control: DataControl,
        /// Where, and which kinds of message.
        scope: ReportScope,
    },
}
