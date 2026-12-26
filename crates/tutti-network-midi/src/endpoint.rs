//! [`Client`] and [`Host`]: the two roles over any number of UDP packets. Each
//! takes a UDP packet or the clock and gives a UDP packet, an event or the next
//! time it wants the clock; neither blocks, reads a clock or touches the
//! network.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::net::SocketAddr;
use core::num::NonZeroUsize;
use tutti_ump::Instant;

use tutti_ump::Ump;
use tutti_units::Losses;

use crate::authentication::{Admission, Credentials, CryptoNonceSource};
use crate::config::{AuthThrottle, EventCapacity};
use crate::login_guard::LoginGuard;
use crate::machine::{Capacity, ClientRole, HostRole, Role, Session};
use crate::session::SendError;
use crate::udp_payload::{Commands, pack};
use crate::{Arrival, Command, EndpointIdentity, Event, SessionConfig, Transmit, bye, session};

/// The events an endpoint holds for the application, each with the time it was queued, at most
/// as many as its capacity: an application that never polls costs the endpoint a bounded amount of
/// memory. Every event lost is counted ([`losses`](Host::losses)).
///
/// The overflow rule is [`EventCapacity`]'s.
#[derive(Debug)]
struct EventQueue {
    events: VecDeque<Arrival>,
    capacity: usize,
}

impl EventQueue {
    fn new(capacity: usize) -> Self {
        Self {
            events: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    /// Queues `arrival`, and returns what the queue lost to make room for it or
    /// for want of room.
    fn push(&mut self, arrival: Arrival) -> Losses {
        if self.events.len() < self.capacity {
            self.events.push_back(arrival);
            Losses::ZERO
        } else {
            let rank = rank_of(&arrival.event);
            // The first of the lowest rank is the oldest of it.
            let lowest = self
                .events
                .iter()
                .map(|a| rank_of(&a.event))
                .enumerate()
                .min_by_key(|&(_, lowest)| lowest);
            match lowest {
                Some((oldest, lowest)) if lowest <= rank && rank > 0 => {
                    self.events.remove(oldest);
                    self.events.push_back(arrival);
                    Losses::evicted(1)
                }
                _ => Losses::lost(1),
            }
        }
    }

    fn pop(&mut self) -> Option<Arrival> {
        self.events.pop_front()
    }
}

/// The place of `event` in the overflow rule of [`EventQueue`]: higher is kept longer.
const fn rank_of(event: &Event) -> u8 {
    // No wildcard: a variant added to `Event` fails to compile here until it is ranked.
    match event {
        Event::Ump { .. } | Event::Nak { .. } => 0,
        Event::Established { .. }
        | Event::Invitation { .. }
        | Event::Closed { .. }
        | Event::AuthenticationFailed { .. }
        | Event::CryptoNonceError { .. } => 1,
        Event::SessionReset { .. } | Event::UmpDataLost { .. } => 2,
    }
}

#[derive(Debug)]
struct Outbox {
    transmits: VecDeque<Transmit>,
    /// How many packets at the front of `transmits` are Ping Replies.
    ping_replies: usize,
    events: EventQueue,
    losses: Losses,
}

impl Outbox {
    fn new(events: EventCapacity) -> Self {
        Self {
            transmits: VecDeque::new(),
            ping_replies: 0,
            events: EventQueue::new(events.get()),
            losses: Losses::ZERO,
        }
    }

    /// Moves a session's output here: its commands packed into UDP packets for
    /// `peer`, its events in order, each queued with `now`, the time of the call.
    ///
    /// Ping Replies go in packets of their own ahead of every other queued packet, in the order
    /// they were made, so that the round trip they measure waits for nothing else (M2-124
    /// section 6.14).
    fn pop_transmit(&mut self) -> Option<Transmit> {
        self.ping_replies = self.ping_replies.saturating_sub(1);
        self.transmits.pop_front()
    }

    fn drain(&mut self, now: Instant, peer: SocketAddr, session: &mut Session<impl Role>) {
        let output = session.take_output();
        self.losses += output.losses;
        let (replies, others): (Vec<Command>, Vec<Command>) = output
            .commands
            .into_iter()
            .partition(|command| matches!(command, Command::PingReply(_)));
        let to_peer = |udp_packet| Transmit {
            destination: peer,
            udp_packet,
        };
        for transmit in pack(&replies).into_iter().map(to_peer) {
            self.transmits.insert(self.ping_replies, transmit);
            self.ping_replies += 1;
        }
        self.transmits
            .extend(pack(&others).into_iter().map(to_peer));
        for event in output.events {
            self.losses += self.events.push(Arrival {
                event,
                queued_at: now,
            });
        }
    }
}

/// Feeds the commands of a UDP packet to a session. A UDP packet that does not
/// carry the signature is ignored whole.
fn feed<R: Role>(
    session: &mut Session<R>,
    shared: &mut R::Shared,
    now: Instant,
    udp_packet: &[u8],
) {
    let Ok(mut commands) = Commands::new(udp_packet) else {
        return;
    };
    while let Some(received) = commands.next_received() {
        match received {
            Ok((header, command)) => session.on_command(shared, header, command, now),
            Err(refused) => session.refuse_command(now, refused.header, refused.error),
        }
    }
}

/// As [`feed`], for a Host that opens no Session: while there is no Session with the peer, only a
/// Bye and a Ping are taken. The state is read before each command, so what follows the Bye that
/// ends a Session in the same UDP packet is taken as a stranger's.
fn feed_uninvited(
    session: &mut Session<HostRole>,
    logins: &mut LoginGuard,
    now: Instant,
    udp_packet: &[u8],
) {
    let Ok(mut commands) = Commands::new(udp_packet) else {
        return;
    };
    while let Some(received) = commands.next_received() {
        let idle = session.state() == session::State::Idle;
        match received {
            Ok((header, command)) => {
                if !idle || matches!(command, Command::Bye(_) | Command::Ping(_)) {
                    session.on_command(logins, header, command, now);
                }
            }
            Err(refused) => {
                if !idle {
                    session.refuse_command(now, refused.header, refused.error);
                }
            }
        }
    }
}

/// The side that asks for a connection: it invites a [`Host`], then sends and receives MIDI.
///
/// M2-124 calls it the *UDP Client* (sections 2.2 and 6.4). A connection is a *Session*, and the
/// messages sent over it are *UMPs* (Universal MIDI Packets).
///
/// A `Client` sends and receives nothing itself and reads no clock. You run it in a loop:
///
/// 1. Call [`connect`](Self::connect) once to send the invitation.
/// 2. Send every UDP packet that [`next_transmit`](Self::next_transmit) returns to the Host's
///    address, until it returns `None`.
/// 3. Handle every [`Event`] that [`next_event`](Self::next_event) returns, until it returns
///    `None`.
/// 4. Wait until a UDP packet arrives from the Host or until [`deadline`](Self::deadline),
///    whichever is first. Give a packet to [`on_udp_packet`](Self::on_udp_packet), or call
///    [`on_timeout`](Self::on_timeout) once the deadline passes. Then go back to step 2.
///
/// The time is an [`Instant`], measured from a starting point you choose. Every call must use the
/// same one.
///
/// # Examples
///
/// A Client that has not connected yet:
///
/// ```
/// use std::num::{NonZeroU16, NonZeroUsize};
/// use std::time::Duration;
/// use tutti_network_midi::authentication::Credentials;
/// use tutti_network_midi::config::{
///     EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout,
/// };
/// use tutti_network_midi::{Client, EndpointIdentity, SessionConfig, session};
/// use tutti_ump::Instant;
///
/// let ms = Duration::from_millis;
/// let config = SessionConfig::new(
///     PingInterval::new(ms(2_000)).unwrap(),
///     PingTimeout::new(ms(6_000)).unwrap(),
///     RepeatTimeout::new(ms(5_000)).unwrap(),
///     PendingTimeout::new(ms(60_000)).unwrap(),
///     IdleIntervalLimit::new(ms(2_000)).unwrap(),
///     NonZeroU16::new(256).unwrap(),
///     NonZeroUsize::new(8).unwrap(),
/// );
/// let client = Client::new(
///     EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(),
///     Credentials::default(),
///     config,
///     "127.0.0.1:5673".parse().unwrap(),
///     EventCapacity::new(64).unwrap(),
///     Instant::from_micros(0),
/// );
/// assert_eq!(client.state(), session::State::Idle);
/// ```
///
/// The [crate page](crate#examples) shows a whole connection.
#[derive(Debug)]
pub struct Client {
    host: SocketAddr,
    session: Session<ClientRole>,
    outbox: Outbox,
}

impl Client {
    /// Creates a Client that will invite the Host at address `host`.
    ///
    /// Nothing is sent until [`connect`](Self::connect). At most `events` events are kept for you
    /// to read; [`losses`](Self::losses) says what happens past that.
    ///
    /// # Examples
    ///
    /// See the example on [`Client`].
    #[must_use]
    pub fn new(
        identity: EndpointIdentity,
        credentials: Credentials,
        config: SessionConfig,
        host: SocketAddr,
        events: EventCapacity,
        now: Instant,
    ) -> Self {
        Self {
            host,
            session: Session::client(credentials, config, identity, host, now),
            outbox: Outbox::new(events),
        }
    }

    /// Queues the invitation to the Host (M2-124 section 6.4).
    ///
    /// Send it with [`next_transmit`](Self::next_transmit). It is repeated until the Host answers
    /// or the [`RepeatTimeout`](crate::config::RepeatTimeout) passes.
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that adding
    /// a timer to it overflows. Times from a real clock, measured from a recent start, are never
    /// that large.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// assert_eq!(client.state(), session::State::EstablishedSession);
    /// ```
    pub fn connect(&mut self, now: Instant) {
        self.session.invite(now);
        self.outbox.drain(now, self.host, &mut self.session);
    }

    /// Returns where the connection with the Host stands (M2-124 section 6.1).
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Invitation, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// assert_eq!(client.state(), session::State::PendingInvitation);
    /// ```
    #[must_use]
    pub fn state(&self) -> session::State {
        self.session.state()
    }

    /// Returns who the Host says it is, once it has answered (M2-124 section 6.5).
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// assert_eq!(client.remote().unwrap().endpoint_name().as_str(), "Studio");
    /// ```
    #[must_use]
    pub fn remote(&self) -> Option<EndpointIdentity> {
        self.session.remote()
    }

    /// Sends MIDI messages to the Client at `peer`, in UMP Data Commands (M2-124 section 7.1).
    ///
    /// # Errors
    ///
    /// [`SendError::SessionNotEstablished`] if there is no connection with it, and
    /// [`SendError::NotSupportedByPeer`] if it has refused UMP Data.
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] that adding a timer to it overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// let note_on = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
    /// host.send(now, client_addr, &[note_on]).unwrap();
    /// assert!(host.send(now, host_addr, &[note_on]).is_err());
    /// ```
    pub fn send(&mut self, now: Instant, packets: &[Ump]) -> Result<(), SendError> {
        self.session.send_ump(now, packets)?;
        self.outbox.drain(now, self.host, &mut self.session);
        Ok(())
    }

    /// Ends the connection with a goodbye message, a Bye (M2-124 section 6.16).
    ///
    /// While the invitation is still pending, the Bye says
    /// [`InvitationCanceled`](bye::Reason::InvitationCanceled) instead of `reason`: "the Client
    /// shall terminate the Invitation with a Bye Command with reason 0x80" (section 6.4).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] that adding a timer to it overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_network_midi::bye;
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    ///
    /// client.close(now, bye::Reason::UserTerminatedSession);
    /// assert_eq!(client.state(), session::State::PendingBye);
    /// ```
    pub fn close(&mut self, now: Instant, reason: bye::Reason) {
        let reason = match self.session.state() {
            session::State::PendingInvitation => bye::Reason::InvitationCanceled,
            _ => reason,
        };
        self.session.close(now, reason);
        self.outbox.drain(now, self.host, &mut self.session);
    }

    /// Asks the Host to restart the packet numbering at both ends (M2-124 section 6.11).
    ///
    /// MIDI messages already queued are kept.
    ///
    /// Nothing is sent to a peer that has answered that it does not support Session Reset
    /// (section 5.5): the connection goes on as it is.
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] that adding a timer to it overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// client.session_reset(now);
    /// assert_eq!(client.state(), session::State::PendingSessionReset);
    /// ```
    pub fn session_reset(&mut self, now: Instant) {
        self.session.reset(now);
        self.outbox.drain(now, self.host, &mut self.session);
    }
}

impl Client {
    /// Takes a UDP packet that arrived from `from` at time `now`.
    ///
    /// A packet from any address but the Host's, or one that is not Network MIDI, is ignored.
    /// Afterwards call [`next_transmit`](Self::next_transmit) and [`next_event`](Self::next_event).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] that adding a timer to it overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// client.on_udp_packet(client_addr, b"not from the host", now);
    /// assert_eq!(client.state(), session::State::EstablishedSession);
    /// ```
    pub fn on_udp_packet(&mut self, from: SocketAddr, udp_packet: &[u8], now: Instant) {
        // A Client talks to its Host's address alone.
        if from != self.host {
            return;
        }
        feed(&mut self.session, &mut (), now, udp_packet);
        self.outbox.drain(now, self.host, &mut self.session);
    }

    /// Lets the passing of time act: call it once [`deadline`](Self::deadline) has passed.
    ///
    /// It repeats unanswered commands, sends a Ping when the other side has been silent, asks for
    /// missing packets, and ends the connection if the other side does not respond. Calling it
    /// early does no harm.
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] that adding a timer to it overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// // Ten seconds of silence is past the 6 s Ping timeout.
    /// let later = now + Duration::from_secs(10);
    /// client.on_timeout(later);
    /// assert_ne!(client.state(), session::State::EstablishedSession);
    /// ```
    pub fn on_timeout(&mut self, now: Instant) {
        self.session.on_timeout(now);
        self.outbox.drain(now, self.host, &mut self.session);
    }

    /// Takes the next UDP packet to send, or `None` if there is none.
    ///
    /// Call it until it returns `None` after every `connect`, `send`, `close`, `session_reset`,
    /// `on_udp_packet` or `on_timeout`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// assert!(client.next_transmit().is_none());
    /// ```
    pub fn next_transmit(&mut self) -> Option<Transmit> {
        self.outbox.pop_transmit()
    }

    /// Takes the next [`Event`], with the time it was queued, or `None` if there is none.
    ///
    /// The time is the `now` of the call that queued it. Call it until it returns `None` after
    /// every call that can queue one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// let first = client.next_event().unwrap();
    /// assert!(matches!(first.event, Event::Established { .. }));
    /// assert_eq!(first.queued_at, now);
    /// ```
    pub fn next_event(&mut self) -> Option<Arrival> {
        self.outbox.events.pop()
    }

    /// Returns what this endpoint has lost since it was created.
    ///
    /// A count goes to `lost` in three cases:
    ///
    /// - an event for a received MIDI message found the queue full, because
    ///   [`next_event`](Self::next_event) was not called often enough;
    /// - a Bye or NAK from the other side had text that was partly unreadable (the command still
    ///   acts);
    /// - a UMP Data Command was given up as lost on the network (an [`Event::UmpDataLost`] reports
    ///   the gap).
    ///
    /// A count goes to `evicted` when an event was removed from a full queue to make room for a
    /// later one that changes or ends the connection.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_units::Losses;
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    ///
    /// assert_eq!(client.losses(), Losses::default());
    /// ```
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.outbox.losses
    }

    /// Returns when [`on_timeout`](Self::on_timeout) next needs to be called, or `None` if nothing
    /// is waiting.
    ///
    /// It is measured from the same starting point as the `now` you pass in.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// assert!(client.deadline().is_some_and(|at| at > now));
    /// ```
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.session.deadline()
    }
}

/// The settings of a [`Host`].
///
/// They are its identity (M2-124 section 4.4), how it admits Clients (sections 6.4 to 6.10), how
/// many connections it serves (section 6.16) and the timers of each connection.
///
/// # Examples
///
/// ```
/// use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
/// use std::time::Duration;
/// use tutti_network_midi::authentication::Admission;
/// use tutti_network_midi::config::{
///     AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout,
///     PingInterval, PingTimeout, RepeatTimeout,
/// };
/// use tutti_network_midi::{EndpointIdentity, HostConfig, SessionConfig};
///
/// let ms = Duration::from_millis;
/// let session = SessionConfig::new(
///     PingInterval::new(ms(2_000)).unwrap(),
///     PingTimeout::new(ms(6_000)).unwrap(),
///     RepeatTimeout::new(ms(5_000)).unwrap(),
///     PendingTimeout::new(ms(60_000)).unwrap(),
///     IdleIntervalLimit::new(ms(2_000)).unwrap(),
///     NonZeroU16::new(256).unwrap(),
///     NonZeroUsize::new(8).unwrap(),
/// );
/// let config = HostConfig::new(
///     EndpointIdentity::new("Studio", "HOST-1").unwrap(),
///     Admission::Open,
///     NonZeroUsize::new(16).unwrap(),
///     EventCapacity::new(4096).unwrap(),
///     session,
///     AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE),
/// )
/// .max_sessions(NonZeroUsize::new(4).unwrap());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HostConfig {
    identity: EndpointIdentity,
    admission: Admission,
    max_sessions: NonZeroUsize,
    events: EventCapacity,
    session: SessionConfig,
    auth_throttle: AuthThrottle,
}

impl HostConfig {
    /// Creates settings for a Host that shows `identity` to Clients.
    ///
    /// The other arguments are:
    ///
    /// - `admission`: whether to accept invitations, ask you, or require a password (M2-124 section
    ///   6.4 leaves this to the Host).
    /// - `max_sessions`: the most Clients at once.
    /// - `events`: the most events kept for you to read.
    /// - `session`: the timers and limits of each connection.
    /// - `auth_throttle`: how to slow and refuse a Client that gets the password wrong.
    ///
    /// # Examples
    ///
    /// See the example on [`HostConfig`].
    #[must_use]
    pub const fn new(
        identity: EndpointIdentity,
        admission: Admission,
        max_sessions: NonZeroUsize,
        events: EventCapacity,
        session: SessionConfig,
        auth_throttle: AuthThrottle,
    ) -> Self {
        Self {
            identity,
            admission,
            max_sessions,
            events,
            session,
            auth_throttle,
        }
    }

    /// Sets the most Clients connected at once. A later Client is refused with a Bye.
    ///
    /// # Examples
    ///
    /// See the example on [`HostConfig`].
    #[must_use]
    pub const fn max_sessions(mut self, max_sessions: NonZeroUsize) -> Self {
        self.max_sessions = max_sessions;
        self
    }

    /// Sets how a Client that gives a wrong password is delayed and then refused.
    ///
    /// # Examples
    ///
    /// See the example on [`HostConfig`].
    #[must_use]
    pub const fn auth_throttle(mut self, throttle: AuthThrottle) -> Self {
        self.auth_throttle = throttle;
        self
    }

    /// Sets the timers and recovery choices of each connection.
    ///
    /// # Examples
    ///
    /// See the example on [`HostConfig`].
    #[must_use]
    pub const fn session(mut self, session: SessionConfig) -> Self {
        self.session = session;
        self
    }
}

/// The side that accepts connections from [`Client`]s, and sends and receives MIDI with each.
///
/// M2-124 calls it the *UDP Host* (sections 2.1 and 6.5 to 6.8). Each Client is known by its
/// address and port.
///
/// A `Host` sends and receives nothing itself and reads no clock. Run it in the same loop as a
/// [`Client`]. Send the packets from [`next_transmit`](Self::next_transmit), each to the address in
/// its [`Transmit`]. Handle the events from [`next_event`](Self::next_event). Then wait for a UDP
/// packet, for [`on_udp_packet`](Self::on_udp_packet), or for [`deadline`](Self::deadline), for
/// [`on_timeout`](Self::on_timeout). Every call takes the time as an [`Instant`] from one starting
/// point you choose.
///
/// # Examples
///
/// The Host has one Client connected:
///
/// ```
/// # use std::net::SocketAddr;
/// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
/// # use std::time::Duration;
/// # use tutti_ump::{Instant, Ump};
/// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
/// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
/// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
/// # let ms = Duration::from_millis;
/// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
/// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
/// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
/// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
/// # let now = Instant::from_micros(0);
/// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
/// # let events = EventCapacity::new(64).unwrap();
/// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
/// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
/// # client.connect(now);
/// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
/// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
/// assert_eq!(host.session_count(), 1);
/// assert_eq!(host.state(client_addr), session::State::EstablishedSession);
/// ```
///
/// The [crate page](crate#examples) shows a whole connection.
#[derive(Debug)]
pub struct Host {
    identity: EndpointIdentity,
    /// Shared with each session that answers an Invitation, so no UDP packet
    /// copies it.
    admission: Arc<Admission>,
    max_sessions: NonZeroUsize,
    session_config: SessionConfig,
    /// The failed logins of every address, kept when its Session ends.
    logins: LoginGuard,
    nonce_source: Arc<dyn CryptoNonceSource>,
    sessions: BTreeMap<SocketAddr, Session<HostRole>>,
    /// Whether an Invitation from a peer with no Session can open one.
    inviting: bool,
    outbox: Outbox,
}

impl Host {
    /// Creates a Host that accepts Clients as `config` says.
    ///
    /// `nonce_source` supplies the random strings, *CryptoNonces*, used to check passwords. Use
    /// real random bytes in your application.
    ///
    /// # Examples
    ///
    /// See the [crate page](crate#examples).
    #[must_use]
    pub fn new(config: HostConfig, nonce_source: impl CryptoNonceSource + 'static) -> Self {
        let HostConfig {
            identity,
            admission,
            max_sessions,
            events,
            session,
            auth_throttle,
        } = config;
        Self {
            identity,
            admission: Arc::new(admission),
            max_sessions,
            session_config: session,
            logins: LoginGuard::new(auth_throttle),
            nonce_source: Arc::new(nonce_source),
            sessions: BTreeMap::new(),
            inviting: true,
            outbox: Outbox::new(events),
        }
    }

    /// Returns where the connection with the Client at `peer` stands (M2-124 section 6.1).
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Invitation, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// assert_eq!(host.state(client_addr), session::State::PendingInvitation);
    /// assert_eq!(host.state(host_addr), session::State::Idle);
    /// ```
    #[must_use]
    pub fn state(&self, peer: SocketAddr) -> session::State {
        self.sessions
            .get(&peer)
            .map_or(session::State::Idle, Session::state)
    }

    /// Sends UMP to a Client in UMP Data Commands (M2-124 section 7.1).
    ///
    /// # Errors
    ///
    /// [`SendError::SessionNotEstablished`] when no Session is Established with it, and
    /// [`SendError::NotSupportedByPeer`] when it has answered that it does not support UMP Data.
    pub fn send(
        &mut self,
        now: Instant,
        peer: SocketAddr,
        packets: &[Ump],
    ) -> Result<(), SendError> {
        let Some(session) = self.sessions.get_mut(&peer) else {
            return Err(SendError::SessionNotEstablished {
                state: session::State::Idle,
            });
        };
        session.send_ump(now, packets)?;
        self.outbox.drain(now, peer, session);
        Ok(())
    }

    /// Accepts an invitation that was reported as an [`Event::Invitation`] (M2-124 sections 6.4 and
    /// 6.5).
    ///
    /// It does nothing for an invitation that has ended, as every pending one has after
    /// [`stop_inviting`](Self::stop_inviting).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] that adding a timer to it overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Invitation, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// assert!(matches!(host.next_event().unwrap().event, Event::Invitation { .. }));
    /// host.accept(now, client_addr);
    /// assert_eq!(host.state(client_addr), session::State::EstablishedSession);
    /// ```
    pub fn accept(&mut self, now: Instant, peer: SocketAddr) {
        self.with_session(now, peer, |session| session.accept(now));
    }

    /// Turns down an invitation that was reported as an [`Event::Invitation`].
    ///
    /// It ends the pending connection with a Bye (M2-124 section 6.4: the Host may "reject the
    /// invitation"; Bye Reason 0x42, "Invitation Rejected: user did not accept session").
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] that adding a timer to it overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Invitation, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// host.reject(now, client_addr);
    /// assert_eq!(host.state(client_addr), session::State::PendingBye);
    /// ```
    pub fn reject(&mut self, now: Instant, peer: SocketAddr) {
        self.with_session(now, peer, |session| session.reject(now));
    }

    /// Ends the connection with the Client at `peer` with a Bye (M2-124 section 6.16).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] that adding a timer to it overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_network_midi::bye;
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    ///
    /// host.close(now, client_addr, bye::Reason::UserTerminatedSession);
    /// assert_eq!(host.state(client_addr), session::State::PendingBye);
    /// ```
    pub fn close(&mut self, now: Instant, peer: SocketAddr, reason: bye::Reason) {
        self.with_session(now, peer, |session| session.close(now, reason));
    }

    /// Accepts no new connections from now on, for a Host that is going away.
    ///
    /// Each pending invitation, whether unanswered or waiting for a password, ends with a Bye whose
    /// reason is [`PowerDown`](bye::Reason::PowerDown) (0x02). M2-124 section 6.4 lets the Host
    /// "reject the invitation and end the session with Bye Command with a suitable reason", and
    /// section 6.16 has a Host send one "to end a Session or to terminate a pending Invitation".
    /// The Bye is repeated until answered.
    ///
    /// For a device it has no connection with, the Host then answers only a Bye and a Ping, which
    /// M2-124 has a device answer either way (sections 6.16 and 8). It ignores every other command,
    /// also from a Client whose connection ends later. Established connections go on until each is
    /// ended, for instance with [`close`](Self::close).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] that adding a timer to it overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Invitation, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// host.stop_inviting(now);
    /// assert_eq!(host.state(client_addr), session::State::PendingBye);
    /// ```
    pub fn stop_inviting(&mut self, now: Instant) {
        self.inviting = false;
        let peers: Vec<SocketAddr> = self.sessions().collect();
        for peer in peers {
            self.with_session(now, peer, |session| {
                session.end_invitation(now, bye::Reason::PowerDown);
            });
        }
    }

    /// Ends everything, for a Host that is about to go away.
    ///
    /// It does what [`stop_inviting`](Self::stop_inviting) does, and then ends each connection
    /// with a Bye whose reason is [`PowerDown`](bye::Reason::PowerDown) (M2-124 section 6.16).
    /// Every Bye is repeated until answered, so go on sending what
    /// [`next_transmit`](Self::next_transmit) gives until
    /// [`session_count`](Self::session_count) is zero or you stop waiting.
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] that adding a timer to it overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// host.power_down(now);
    /// // The Bye is on its way, and repeated until the Client answers it.
    /// assert_eq!(host.state(client_addr), session::State::PendingBye);
    /// ```
    pub fn power_down(&mut self, now: Instant) {
        self.stop_inviting(now);
        let peers: Vec<SocketAddr> = self.sessions().collect();
        for peer in peers {
            self.close(now, peer, bye::Reason::PowerDown);
        }
    }

    /// Asks the Client at `peer` to restart the packet numbering at both ends (M2-124 section
    /// 6.11).
    ///
    /// Nothing is sent to a peer that has answered that it does not support Session Reset
    /// (section 5.5): the connection goes on as it is.
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] that adding a timer to it overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// host.session_reset(now, client_addr);
    /// assert_eq!(host.state(client_addr), session::State::PendingSessionReset);
    /// ```
    pub fn session_reset(&mut self, now: Instant, peer: SocketAddr) {
        self.with_session(now, peer, |session| session.reset(now));
    }

    fn with_session(
        &mut self,
        now: Instant,
        peer: SocketAddr,
        act: impl FnOnce(&mut Session<HostRole>),
    ) {
        if let Some(session) = self.sessions.get_mut(&peer) {
            act(session);
            self.outbox.drain(now, peer, session);
            self.forget_if_idle(peer);
        }
    }

    fn forget_if_idle(&mut self, peer: SocketAddr) {
        if self
            .sessions
            .get(&peer)
            .is_some_and(|s| s.state() == session::State::Idle)
        {
            self.sessions.remove(&peer);
        }
    }

    /// Returns how many Clients the Host has a connection, a pending invitation or a pending login
    /// with. A device that only sent a stray command is not counted.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Invitation, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// assert_eq!(host.session_count(), 1);
    /// ```
    #[must_use]
    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    /// Returns the address of each Client the Host holds a connection with, pending invitations
    /// included.
    ///
    /// A Host holds one connection per Client (M2-124 sections 3.2 and 8). End one with
    /// [`close`](Self::close); M2-124 section 6.16 has no command that ends all. The addresses come
    /// in ascending order, as [`SocketAddr`] orders them: IPv4 before IPv6, then by address, then
    /// by port.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// assert_eq!(host.sessions().collect::<Vec<_>>(), [client_addr]);
    /// ```
    pub fn sessions(&self) -> impl Iterator<Item = SocketAddr> + '_ {
        self.sessions.keys().copied()
    }
}

impl Host {
    /// Takes a UDP packet that arrived from `from` at time `now`.
    ///
    /// A packet that is not Network MIDI is ignored. Afterwards call
    /// [`next_transmit`](Self::next_transmit) and [`next_event`](Self::next_event).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] that adding a timer to it overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// host.on_udp_packet(client_addr, b"not Network MIDI", now);
    /// assert_eq!(host.session_count(), 1);
    /// ```
    pub fn on_udp_packet(&mut self, from: SocketAddr, udp_packet: &[u8], now: Instant) {
        let take = if self.inviting {
            feed::<HostRole>
        } else {
            feed_uninvited
        };
        if let Some(session) = self.sessions.get_mut(&from) {
            take(session, &mut self.logins, now, udp_packet);
            self.outbox.drain(now, from, session);
            self.forget_if_idle(from);
            return;
        }
        // No Session with this peer: answer it from a session that lives for
        // this UDP packet. Only an Invitation that opens something is kept, so a
        // stranger costs the Host no state; over the limit the Invitation is
        // refused the same way.
        let capacity = if self.session_count() >= self.max_sessions.get() {
            Capacity::Full
        } else {
            Capacity::Available
        };
        let mut session = Session::host(
            Arc::clone(&self.admission),
            Arc::clone(&self.nonce_source),
            capacity,
            self.session_config,
            self.identity,
            from,
            now,
        );
        take(&mut session, &mut self.logins, now, udp_packet);
        self.outbox.drain(now, from, &mut session);
        if session.holds_session() {
            self.sessions.insert(from, session);
        }
    }

    /// Lets the passing of time act: call it once [`deadline`](Self::deadline) has passed.
    ///
    /// It repeats unanswered commands, sends a Ping when a Client has been silent, asks for missing
    /// packets, and ends a connection that does not respond. Calling it early does no harm. Clients
    /// are handled in the order of [`sessions`](Self::sessions), so their packets and events are
    /// queued in that order.
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] that adding a timer to it overflows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// host.on_timeout(now);
    /// assert_eq!(host.session_count(), 1);
    /// ```
    pub fn on_timeout(&mut self, now: Instant) {
        let peers: Vec<SocketAddr> = self.sessions.keys().copied().collect();
        for peer in peers {
            if let Some(session) = self.sessions.get_mut(&peer) {
                session.on_timeout(now);
                self.outbox.drain(now, peer, session);
            }
            self.forget_if_idle(peer);
        }
    }

    /// Takes the next UDP packet to send, or `None` if there is none.
    ///
    /// Call it until it returns `None` after every call that can queue one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// assert!(host.next_transmit().is_none());
    /// ```
    pub fn next_transmit(&mut self) -> Option<Transmit> {
        self.outbox.pop_transmit()
    }

    /// Takes the next [`Event`], with the time it was queued, or `None` if there is none.
    ///
    /// Call it until it returns `None` after every call that can queue one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// assert!(matches!(host.next_event().unwrap().event, Event::Established { .. }));
    /// ```
    pub fn next_event(&mut self) -> Option<Arrival> {
        self.outbox.events.pop()
    }

    /// Returns what this Host has lost since it was created.
    ///
    /// The counting is that of [`Client::losses`], with one addition. A login that arrives while
    /// its address is made to wait ([`AuthThrottle`]) is not checked, and is counted as
    /// [`refused`](Losses::refused). A count that keeps rising is a sign that someone is guessing.
    /// A Client that repeats its own login during a long wait adds to it too.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_units::Losses;
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    ///
    /// assert_eq!(host.losses(), Losses::default());
    /// ```
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.outbox.losses
    }

    /// Returns the earliest time any connection needs [`on_timeout`](Self::on_timeout), or `None`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::net::SocketAddr;
    /// # use std::num::{NonZeroU16, NonZeroU8, NonZeroUsize};
    /// # use std::time::Duration;
    /// # use tutti_ump::{Instant, Ump};
    /// # use tutti_network_midi::authentication::{Admission, Credentials, CryptoNonce, CryptoNonceError};
    /// # use tutti_network_midi::config::{AuthFailureDelay, AuthThrottle, EventCapacity, IdleIntervalLimit, PendingTimeout, PingInterval, PingTimeout, RepeatTimeout};
    /// # use tutti_network_midi::{Client, EndpointIdentity, Event, Host, HostConfig, SessionConfig, session};
    /// # let ms = Duration::from_millis;
    /// # let config = SessionConfig::new(PingInterval::new(ms(2000)).unwrap(), PingTimeout::new(ms(6000)).unwrap(), RepeatTimeout::new(ms(5000)).unwrap(), PendingTimeout::new(ms(60_000)).unwrap(), IdleIntervalLimit::new(ms(2000)).unwrap(), NonZeroU16::new(256).unwrap(), NonZeroUsize::new(8).unwrap());
    /// # fn nonce() -> Result<CryptoNonce, CryptoNonceError> { Ok(CryptoNonce::new(*b"0123456789abcdef").unwrap()) }
    /// # let host_addr: SocketAddr = "127.0.0.1:5673".parse().unwrap();
    /// # let client_addr: SocketAddr = "127.0.0.1:50000".parse().unwrap();
    /// # let now = Instant::from_micros(0);
    /// # let throttle = AuthThrottle::new(NonZeroU8::new(5).unwrap(), AuthFailureDelay::EXAMPLE);
    /// # let events = EventCapacity::new(64).unwrap();
    /// # let mut host = Host::new(HostConfig::new(EndpointIdentity::new("Studio", "HOST-1").unwrap(), Admission::Open, NonZeroUsize::new(16).unwrap(), events, config, throttle), nonce as fn() -> Result<CryptoNonce, CryptoNonceError>);
    /// # let mut client = Client::new(EndpointIdentity::new("Laptop", "CLIENT-1").unwrap(), Credentials::default(), config, host_addr, events, now);
    /// # client.connect(now);
    /// # while let Some(sent) = client.next_transmit() { host.on_udp_packet(client_addr, &sent.udp_packet, now); }
    /// # while let Some(sent) = host.next_transmit() { client.on_udp_packet(host_addr, &sent.udp_packet, now); }
    /// assert!(host.deadline().is_some_and(|at| at > now));
    /// ```
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.sessions.values().filter_map(Session::deadline).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::EndedBy;
    use crate::udp_payload::SequenceNumber;
    use tutti_ump::reserved::MaybeReserved;

    /// `event`, queued at the first microsecond.
    fn arrival(event: Event) -> Arrival {
        Arrival::new(event, Instant::from_micros(0))
    }

    fn peer() -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], 5004))
    }

    fn ump() -> Event {
        Event::Ump {
            peer: peer(),
            packet: Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]),
        }
    }

    fn data_lost() -> Event {
        Event::UmpDataLost {
            peer: peer(),
            first: SequenceNumber::ZERO,
            count: Losses::lost(1),
        }
    }

    fn reset() -> Event {
        Event::SessionReset { peer: peer() }
    }

    fn full_of_ump() -> EventQueue {
        let mut queue = EventQueue::new(2);
        assert_eq!(queue.push(arrival(ump())), Losses::ZERO);
        assert_eq!(queue.push(arrival(ump())), Losses::ZERO);
        queue
    }

    /// The application may need to stop hanging notes.
    ///
    /// Spec: m2-124/6.11, m2-124/7.2.4
    #[test]
    fn an_event_that_may_leave_hanging_notes_evicts_a_ump_at_a_full_queue() {
        for event in [reset(), data_lost()] {
            let mut queue = full_of_ump();
            assert_eq!(queue.push(arrival(event.clone())), Losses::evicted(1));
            assert_eq!(queue.pop(), Some(arrival(ump())));
            assert_eq!(queue.pop(), Some(arrival(event)));
        }
    }

    /// The queue takes its room when it is built: pushing past the capacity never grows it.
    #[test]
    fn the_queue_takes_its_room_when_built_and_never_grows_past_it() {
        let mut queue = EventQueue::new(4);
        let room = queue.events.capacity();
        assert!(room >= 4);
        for _ in 0..12 {
            queue.push(arrival(ump()));
        }
        assert_eq!(queue.events.len(), 4);
        assert_eq!(queue.events.capacity(), room);
    }

    #[test]
    fn a_ump_at_a_full_queue_is_dropped() {
        let mut queue = full_of_ump();
        assert_eq!(queue.push(arrival(ump())), Losses::lost(1));
    }

    #[test]
    fn a_queue_of_events_that_may_leave_hanging_notes_drops_a_session_event_and_evicts_for_another_of_them()
     {
        let mut queue = EventQueue::new(2);
        assert_eq!(queue.push(arrival(reset())), Losses::ZERO);
        assert_eq!(queue.push(arrival(data_lost())), Losses::ZERO);
        let closed = Event::Closed {
            peer: peer(),
            ended_by: EndedBy::Remote,
            reason: MaybeReserved::Value(bye::Reason::PowerDown),
        };
        assert_eq!(queue.push(arrival(closed)), Losses::lost(1));
        assert_eq!(queue.push(arrival(reset())), Losses::evicted(1));
        assert_eq!(queue.pop(), Some(arrival(data_lost())));
    }

    /// Every kind of event has its rank: `Ump` and `Nak` lowest, the five events that report a
    /// change of a Session next, and exactly the events for which
    /// [`Event::may_leave_hanging_notes`] is `true` highest. A queue of `Ump`s makes room for each
    /// event above rank 0, and a queue of the top rank refuses each event below it.
    #[test]
    fn every_kind_of_event_has_its_rank_and_a_queue_keeps_the_higher() {
        use crate::authentication::{self, CryptoNonceError};
        use crate::session::EndedBy;
        use tutti_ump::reserved::MaybeReserved;

        let nak = Event::Nak {
            peer: peer(),
            reason: MaybeReserved::from(crate::nak::Reason::Other),
            command_code: MaybeReserved::from(crate::udp_payload::CommandCode::Ping),
        };
        let session_events = [
            Event::Established {
                peer: peer(),
                remote: EndpointIdentity::new("Keys", "DEV-1").unwrap(),
            },
            Event::Invitation {
                peer: peer(),
                remote: EndpointIdentity::new("Keys", "DEV-1").unwrap(),
            },
            Event::Closed {
                peer: peer(),
                ended_by: EndedBy::Remote,
                reason: MaybeReserved::from(bye::Reason::PowerDown),
            },
            Event::AuthenticationFailed {
                peer: peer(),
                state: authentication::State::Secret(authentication::SecretState::DigestNotCorrect),
            },
            Event::CryptoNonceError {
                peer: peer(),
                error: CryptoNonceError,
            },
        ];
        assert_eq!((rank_of(&ump()), rank_of(&nak)), (0, 0));
        for event in &session_events {
            assert_eq!(rank_of(event), 1, "{event:?}");
            let mut queue = full_of_ump();
            assert_eq!(queue.push(arrival(event.clone())), Losses::evicted(1));
            let mut top = EventQueue::new(1);
            assert_eq!(top.push(arrival(reset())), Losses::ZERO);
            assert_eq!(
                top.push(arrival(event.clone())),
                Losses::lost(1),
                "{event:?}"
            );
        }
        for event in [reset(), data_lost()] {
            assert_eq!(rank_of(&event), 2);
        }
        for event in session_events
            .iter()
            .chain([&ump(), &nak, &reset(), &data_lost()])
        {
            assert_eq!(
                rank_of(event) == 2,
                event.may_leave_hanging_notes(),
                "{event:?}"
            );
        }
    }
}
