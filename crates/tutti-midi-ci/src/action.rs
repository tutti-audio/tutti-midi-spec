//! [`Action`]: what a MIDI-CI device or initiator asks your code to do, and [`Event`],
//! what happened to a [`Device`](crate::device::Device).

use {
    super::{DataControl, Muid, ProfileId, ReportScope},
    crate::{message, profile},
};

/// An effect a [`Device`](crate::device::Device) or an initiator asks your code to carry
/// out: send a message, or note an event `E` (an [`Event`], a
/// [`profile_initiator::Event`](crate::profile_initiator::Event), a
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

/// Something that happened to a [`Device`](crate::device::Device), such as a peer being
/// found or lost.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Event {
    /// A peer answered the Discovery: [`Device::peer`](crate::device::Device::peer) has it.
    Found(Muid),
    /// What a peer's entry holds changed (its Product Instance Id arrived).
    Updated(Muid),
    /// A peer is no longer usable: it invalidated its MUID, it collided with another
    /// device, or the device changed its own MUID. Discard anything you stored for it.
    Lost(Muid),
    /// The device changed its MUID after a collision (M2-101 §5.9, §3.3.1). Pending
    /// requests under the old MUID are cancelled and a new Discovery round has started.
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
    /// A peer asked for a MIDI Message Report of a device that declares Process Inquiry
    /// (M2-101 §9.5). This crate holds no MIDI state to report, so you must send the
    /// Reply to MIDI Message Report, the messages and the End of MIDI Message Report
    /// yourself, in that order, on the scope's Device ID (§9.6 to §9.8).
    ReportAsked {
        /// The peer that asked, the one the report goes to.
        peer: Muid,
        /// How much to report.
        control: DataControl,
        /// Where, and which kinds of message.
        scope: ReportScope,
    },
}
