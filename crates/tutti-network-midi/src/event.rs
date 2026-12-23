//! What a session machine reports to its application: the [`Event`]s it queues and the
//! [`Transmit`]s it asks the program to send.

use alloc::vec::Vec;
use core::net::SocketAddr;

use tutti_ump::Ump;
use tutti_ump::reserved::MaybeReserved;
use tutti_units::Losses;

use crate::authentication::{self, CryptoNonceError};
use crate::session::EndedBy;
use crate::udp_payload::{CommandCode, SequenceNumber};
use crate::{EndpointIdentity, bye, nak};

/// Something that happened to a Session, returned by [`Client::next_event`](crate::Client::next_event)
/// and [`Host::next_event`](crate::Host::next_event). Each variant is one of the changes of the
/// Session's life that M2-124 section 6 ("Session Commands") describes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// A Session is Established with a peer (M2-124 section 6.1, "Session States").
    Established {
        /// The peer's address.
        peer: SocketAddr,
        /// Who the peer says it is.
        remote: EndpointIdentity,
    },
    /// An Invitation waits for the application (M2-124 section 6.4, "Invitation", which has the
    /// Host fall back to asking the user): accept it with [`Host::accept`](crate::Host::accept)
    /// or reject it with [`Host::reject`](crate::Host::reject).
    Invitation {
        /// The peer's address.
        peer: SocketAddr,
        /// Who the peer says it is.
        remote: EndpointIdentity,
    },
    /// A UMP arrived, in the order it was sent (M2-124 section 7.1, "UMP Data Command").
    Ump {
        /// The peer's address.
        peer: SocketAddr,
        /// The packet.
        packet: Ump,
    },
    /// UMP Data Commands never arrived and cannot be recovered (M2-124 section 7.2, "Mechanisms
    /// for Protecting Data Stream Integrity", and section 7.2.4, "Retransmit Error Command"): the
    /// application may release notes that were left sounding.
    UmpDataLost {
        /// The peer's address.
        peer: SocketAddr,
        /// The first sequence number that was lost.
        first: SequenceNumber,
        /// How many UMP Data Commands in a row were lost, starting at `first`.
        count: Losses,
    },
    /// Both ends reset the sequence numbers and flushed their buffers (M2-124 section 6.11,
    /// "Session Reset"); the application may release notes that were left sounding.
    SessionReset {
        /// The peer's address.
        peer: SocketAddr,
    },
    /// The Session or the pending Invitation ended (M2-124 section 6.16, "Bye").
    Closed {
        /// The peer's address.
        peer: SocketAddr,
        /// Which end ended it.
        ended_by: EndedBy,
        /// Why the Session ended, as the peer or this endpoint stated it (Table 27).
        reason: MaybeReserved<bye::Reason>,
    },
    /// The Host could not issue a CryptoNonce to an Invitation that needs one (M2-124 section
    /// 6.7, "Invitation Reply: Authentication Required"), and rejected the Invitation.
    CryptoNonceError {
        /// The peer's address.
        peer: SocketAddr,
        /// Why: the CryptoNonce source had no random bytes to give.
        error: CryptoNonceError,
    },
    /// A Host did not accept a Client's authentication (M2-124 sections 6.7 to 6.10).
    AuthenticationFailed {
        /// The peer's address.
        peer: SocketAddr,
        /// The Authentication State of the Invitation Reply that said so (Tables 15 and 17).
        state: authentication::State,
    },
    /// The peer refused a command with a NAK (M2-124 section 6.15, "NAK").
    Nak {
        /// The peer's address.
        peer: SocketAddr,
        /// The reason the peer gave for refusing the command (Table 25).
        reason: MaybeReserved<nak::Reason>,
        /// The Command Code of the NAK'ed Command Header (Table 24).
        command_code: MaybeReserved<CommandCode>,
    },
}

impl Event {
    /// Whether the application may need to stop hanging notes after this event: `true` for
    /// [`SessionReset`](Self::SessionReset) and for every [`UmpDataLost`](Self::UmpDataLost),
    /// whatever its cause, since any `UmpDataLost` loses UMP data; `false` for every other
    /// event.
    ///
    /// M2-124 says so explicitly in two places. Section 6.11, "Session Reset": "Both Devices
    /// might perform other actions to reset their own state such as notifying the application
    /// layer, so it can reset state such as stop hanging notes, for example by issuing an All
    /// Notes Off."
    ///
    /// Section 7.2.4, "Retransmit Error Command": "If a Device receives the Retransmit Error
    /// Command, the requested UMP data is probably lost and cannot be retrieved. The Device may
    /// determine a recovery process appropriate to its own implementation and the unique
    /// circumstances, such as triggering an all-notes off."
    ///
    /// The specification makes the action optional ("might", "may"), and names no other event.
    #[must_use]
    pub const fn may_leave_hanging_notes(&self) -> bool {
        matches!(self, Self::SessionReset { .. } | Self::UmpDataLost { .. })
    }
}

/// An [`Event`] and the time it was queued: what [`Client::next_event`](crate::Client::next_event)
/// and [`Host::next_event`](crate::Host::next_event) return.
///
/// `queued_at` is the `now` of the call that queued the event: the `now` passed to `connect`, `send`,
/// `close`, `on_udp_packet`, `on_timeout` or the other call that made the endpoint raise it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Arrival {
    /// What happened.
    pub event: Event,
    /// When it was queued.
    pub queued_at: tutti_ump::Instant,
}

impl Arrival {
    /// The arrival of `event`, queued at `queued_at`.
    #[must_use]
    pub const fn new(event: Event, queued_at: tutti_ump::Instant) -> Self {
        Self { event, queued_at }
    }
}

// An event and its arrival are keys.
const _: () = {
    const fn hash<T: core::hash::Hash>() {}
    hash::<Event>();
    hash::<Arrival>();
};

/// A UDP packet to send, and where to send it (M2-124 section 5, "UDP Payload Format").
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Transmit {
    /// Where to send it.
    pub destination: SocketAddr,
    /// The UDP packet: it starts with the signature (section 5.2).
    pub udp_packet: Vec<u8>,
}
