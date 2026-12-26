//! What an endpoint tells you: the [`Event`]s it queues and the [`Transmit`]s it asks you to send.

use alloc::vec::Vec;
use core::net::SocketAddr;

use tutti_ump::Ump;
use tutti_ump::reserved::MaybeReserved;
use tutti_units::Losses;

use crate::authentication::{self, CryptoNonceError};
use crate::session::EndedBy;
use crate::udp_payload::{CommandCode, SequenceNumber};
use crate::{EndpointIdentity, bye, nak};

/// Something that happened to a connection.
///
/// [`Client::next_event`](crate::Client::next_event) and
/// [`Host::next_event`](crate::Host::next_event) return it. Each variant is one of the changes in a
/// connection's life that M2-124 section 6 describes.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::Event;
///
/// let reset = Event::SessionReset { peer: "127.0.0.1:5673".parse().unwrap() };
/// assert!(reset.may_leave_hanging_notes());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// The connection is established (M2-124 section 6.1).
    Established {
        /// The other side's address.
        peer: SocketAddr,
        /// Who it says it is.
        remote: EndpointIdentity,
    },
    /// A Client asks to connect and you must answer (M2-124 section 6.4).
    ///
    /// Accept it with [`Host::accept`](crate::Host::accept) or turn it down with
    /// [`Host::reject`](crate::Host::reject).
    Invitation {
        /// The other side's address.
        peer: SocketAddr,
        /// Who it says it is.
        remote: EndpointIdentity,
    },
    /// A MIDI message arrived, in the order it was sent (M2-124 section 7.1).
    Ump {
        /// The other side's address.
        peer: SocketAddr,
        /// The message.
        packet: Ump,
    },
    /// MIDI messages never arrived and cannot be recovered (M2-124 sections 7.2 and 7.2.4).
    ///
    /// You may want to stop notes that were left sounding.
    UmpDataLost {
        /// The other side's address.
        peer: SocketAddr,
        /// The number of the first packet lost.
        first: SequenceNumber,
        /// How many packets in a row were lost, starting at `first`.
        count: Losses,
    },
    /// Both ends restarted their packet numbering and emptied their buffers (M2-124 section 6.11).
    ///
    /// You may want to stop notes that were left sounding.
    SessionReset {
        /// The other side's address.
        peer: SocketAddr,
    },
    /// The connection, or a pending invitation, ended (M2-124 section 6.16).
    Closed {
        /// The other side's address.
        peer: SocketAddr,
        /// Which side ended it.
        ended_by: EndedBy,
        /// Why, as the other side or this endpoint said (Table 27).
        reason: MaybeReserved<bye::Reason>,
    },
    /// The Host had no random string to challenge a Client with, and turned the invitation down
    /// (M2-124 section 6.7).
    CryptoNonceError {
        /// The other side's address.
        peer: SocketAddr,
        /// Why: the [`CryptoNonceSource`](authentication::CryptoNonceSource) had no random bytes.
        error: CryptoNonceError,
    },
    /// The Host did not accept the Client's password (M2-124 sections 6.7 to 6.10).
    AuthenticationFailed {
        /// The other side's address.
        peer: SocketAddr,
        /// What the reply that said so reported (Tables 15 and 17).
        state: authentication::State,
    },
    /// The other side refused a command, with a *NAK* (M2-124 section 6.15).
    Nak {
        /// The other side's address.
        peer: SocketAddr,
        /// The reason it gave (Table 25).
        reason: MaybeReserved<nak::Reason>,
        /// Which kind of command it refused (Table 24).
        command_code: MaybeReserved<CommandCode>,
    },
}

impl Event {
    /// Returns `true` if you may need to stop notes that are left sounding after this event.
    ///
    /// It is `true` for [`SessionReset`](Self::SessionReset) and for every
    /// [`UmpDataLost`](Self::UmpDataLost), since it loses MIDI data, and `false` otherwise. M2-124
    /// says so in two places. Section 6.11: "Both Devices might perform other actions to reset
    /// their own state such as notifying the application layer, so it can reset state such as stop
    /// hanging notes, for example by issuing an All Notes Off." Section 7.2.4: "If a Device
    /// receives the Retransmit Error Command, the requested UMP data is probably lost and cannot be
    /// retrieved. The Device may determine a recovery process appropriate to its own implementation
    /// and the unique circumstances, such as triggering an all-notes off." Both are optional
    /// ("might", "may").
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_network_midi::{Event, bye, session};
    /// use tutti_ump::reserved::MaybeReserved;
    ///
    /// let closed = Event::Closed {
    ///     peer: "127.0.0.1:5673".parse().unwrap(),
    ///     ended_by: session::EndedBy::Remote,
    ///     reason: MaybeReserved::Value(bye::Reason::PowerDown),
    /// };
    /// assert!(!closed.may_leave_hanging_notes());
    /// ```
    #[must_use]
    pub const fn may_leave_hanging_notes(&self) -> bool {
        matches!(self, Self::SessionReset { .. } | Self::UmpDataLost { .. })
    }
}

/// An [`Event`] and the time it was queued, as `next_event` returns it.
///
/// `queued_at` is the `now` of the call that queued it, such as `connect`, `send`, `close`,
/// `on_udp_packet` or `on_timeout`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Arrival {
    /// What happened.
    pub event: Event,
    /// When it was queued.
    pub queued_at: tutti_ump::Instant,
}

impl Arrival {
    /// Creates the arrival of `event`, queued at `queued_at`.
    ///
    /// Endpoints create these; this lets you make one in your own tests.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_network_midi::{Arrival, Event};
    /// use tutti_ump::Instant;
    ///
    /// let peer = "127.0.0.1:5673".parse().unwrap();
    /// let arrival = Arrival::new(Event::SessionReset { peer }, Instant::from_micros(5));
    /// assert_eq!(arrival.queued_at, Instant::from_micros(5));
    /// ```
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

/// A UDP packet to send, and where to send it (M2-124 section 5).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Transmit {
    /// Where to send it.
    pub destination: SocketAddr,
    /// The bytes. They start with the signature that marks Network MIDI (section 5.2).
    pub udp_packet: Vec<u8>,
}
