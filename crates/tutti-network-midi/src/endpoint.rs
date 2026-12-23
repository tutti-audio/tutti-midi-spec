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
    events: EventQueue,
    losses: Losses,
}

impl Outbox {
    fn new(events: EventCapacity) -> Self {
        Self {
            transmits: VecDeque::new(),
            events: EventQueue::new(events.get()),
            losses: Losses::ZERO,
        }
    }

    /// Moves a session's output here: its commands packed into UDP packets for
    /// `peer`, its events in order, each queued with `now`, the time of the call.
    fn drain(&mut self, now: Instant, peer: SocketAddr, session: &mut Session<impl Role>) {
        let output = session.take_output();
        self.losses += output.losses;
        self.transmits.extend(
            pack(&output.commands)
                .into_iter()
                .map(|udp_packet| Transmit {
                    destination: peer,
                    udp_packet,
                }),
        );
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
fn feed<R: Role>(session: &mut Session<R>, now: Instant, udp_packet: &[u8]) {
    let Ok(mut commands) = Commands::new(udp_packet) else {
        return;
    };
    while let Some(received) = commands.next_received() {
        match received {
            Ok((header, command)) => session.on_command(header, command, now),
            Err(refused) => session.refuse_command(now, refused.header, refused.error),
        }
    }
}

/// As [`feed`], for a Host that opens no Session: while there is no Session with the peer, only a
/// Bye and a Ping are taken. The state is read before each command, so what follows the Bye that
/// ends a Session in the same UDP packet is taken as a stranger's.
fn feed_uninvited(session: &mut Session<HostRole>, now: Instant, udp_packet: &[u8]) {
    let Ok(mut commands) = Commands::new(udp_packet) else {
        return;
    };
    while let Some(received) = commands.next_received() {
        let idle = session.state() == session::State::Idle;
        match received {
            Ok((header, command)) => {
                if !idle || matches!(command, Command::Bye(_) | Command::Ping(_)) {
                    session.on_command(header, command, now);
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

/// One end of a Session: invites a [`Host`] (M2-124 section 2.2, "UDP Client", and section 6.4,
/// "Invitation"), then sends and receives UMPs with it.
///
/// A `Client` does no input or output and does not read the clock. Run it in a loop:
///
/// 1. Call [`connect`](Self::connect) once to start the Invitation.
/// 2. Send every UDP packet that [`next_transmit`](Self::next_transmit) returns to the Host's
///    address, until it returns `None`.
/// 3. Handle every [`Event`] that [`next_event`](Self::next_event) returns, until it returns `None`.
/// 4. Wait until a UDP packet arrives from the Host or until [`deadline`](Self::deadline),
///    whichever comes first. Pass a UDP packet to [`on_udp_packet`](Self::on_udp_packet), or call
///    [`on_timeout`](Self::on_timeout) when the deadline is reached, each with the current
///    time as an [`Instant`]. Then go back to step 2.
///
/// Instants are measured from an origin you choose, and every call must use the same origin.
///
/// # Examples
///
/// See the [crate-level example](crate#examples) for a complete Session.
#[derive(Debug)]
pub struct Client {
    host: SocketAddr,
    session: Session<ClientRole>,
    outbox: Outbox,
}

impl Client {
    /// Creates a Client that will invite the Host at address `host`. Nothing is sent until
    /// [`connect`](Self::connect) is called. At most `events` events are kept for you to
    /// poll; see [`losses`](Self::losses) for what happens past that.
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

    /// Queues an Invitation for the Host (M2-124 section 6.4), to be returned by [`next_transmit`](Self::next_transmit).
    /// The Invitation is repeated until the Host answers or the [`RepeatTimeout`](crate::config::RepeatTimeout) passes.
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
    pub fn connect(&mut self, now: Instant) {
        self.session.invite(now);
        self.outbox.drain(now, self.host, &mut self.session);
    }

    /// The Session State with respect to the Host (M2-124 section 6.1).
    #[must_use]
    pub fn state(&self) -> session::State {
        self.session.state()
    }

    /// Who the Host says it is, once it has answered (M2-124 section 6.5, Invitation Reply:
    /// Accepted).
    #[must_use]
    pub fn remote(&self) -> Option<EndpointIdentity> {
        self.session.remote()
    }

    /// Sends UMP to the Host in UMP Data Commands (M2-124 section 7.1).
    ///
    /// # Errors
    ///
    /// [`SendError::SessionNotEstablished`] when no Session is Established.
    pub fn send(&mut self, now: Instant, packets: &[Ump]) -> Result<(), SendError> {
        self.session.send_ump(now, packets)?;
        self.outbox.drain(now, self.host, &mut self.session);
        Ok(())
    }

    /// Ends the Session with a Bye (M2-124 section 6.16). While the Invitation is pending the Bye
    /// gives [`InvitationCanceled`](bye::Reason::InvitationCanceled) in place of `reason`: "the
    /// Client shall terminate the Invitation with a Bye Command with reason 0x80" (section 6.4).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
    pub fn close(&mut self, now: Instant, reason: bye::Reason) {
        let reason = match self.session.state() {
            session::State::PendingInvitation => bye::Reason::InvitationCanceled,
            _ => reason,
        };
        self.session.close(now, reason);
        self.outbox.drain(now, self.host, &mut self.session);
    }

    /// Asks the Host to restart the numbering of UMP Data Commands at both ends (M2-124
    /// section 6.11). UMPs already queued for sending are kept.
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
    pub fn session_reset(&mut self, now: Instant) {
        self.session.reset(now);
        self.outbox.drain(now, self.host, &mut self.session);
    }
}

impl Client {
    /// Handles a UDP packet that arrived from `from` at time `now`. A UDP packet from any
    /// address but the Host's, or one that is not Network MIDI 2.0, is ignored. Afterwards, call
    /// [`next_transmit`](Self::next_transmit) and [`next_event`](Self::next_event).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
    pub fn on_udp_packet(&mut self, from: SocketAddr, udp_packet: &[u8], now: Instant) {
        // A Client talks to its Host's address alone.
        if from != self.host {
            return;
        }
        feed(&mut self.session, now, udp_packet);
        self.outbox.drain(now, self.host, &mut self.session);
    }

    /// Handles the passing of time. Call it when [`deadline`](Self::deadline) is reached, with the
    /// current time. It resends commands that were not answered, sends a Ping when the peer has
    /// been silent, asks for missing UMPs, and ends the Session if the peer does not respond.
    /// Calling it early is harmless.
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
    pub fn on_timeout(&mut self, now: Instant) {
        self.session.on_timeout(now);
        self.outbox.drain(now, self.host, &mut self.session);
    }

    /// Removes and returns the next UDP packet to send, or `None` if there is none. Call it
    /// until it returns `None` after every call to `connect`, `send`, `close`, `on_udp_packet` or
    /// `on_timeout`.
    pub fn next_transmit(&mut self) -> Option<Transmit> {
        self.outbox.transmits.pop_front()
    }

    /// Removes and returns the next [`Event`] with the time it was queued, or `None` if there is
    /// none. The time is the `now` of the call that queued it. Call it until it returns `None`
    /// after every call that can queue one.
    pub fn next_event(&mut self) -> Option<Arrival> {
        self.outbox.events.pop()
    }

    /// Returns what this endpoint has lost since it was created.
    ///
    /// A count is lost when an event for a received UMP found the queue of events full because
    /// [`next_event`](Self::next_event) was not called often enough; when a Bye or NAK from the
    /// peer had text that was partly unreadable (the command is still acted on); and for each
    /// UMP Data Command given up as lost on the network (an [`Event::UmpDataLost`] reports the
    /// gap). A count is evicted when an event was removed from a full queue to make room for a
    /// later event that changes or ends the Session.
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.outbox.losses
    }

    /// Returns the [`Instant`] at which [`on_timeout`](Self::on_timeout) next needs to be
    /// called, or `None` if nothing is waiting. It is measured from the same origin as the `now`
    /// you pass in.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.session.deadline()
    }
}

/// Settings for a [`Host`]: its identity (M2-124 section 4.4), how it admits Clients (sections
/// 6.4 to 6.10), how many Sessions it serves (section 6.16, Table 27: "too many opened
/// sessions") and the timers of each Session.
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
    /// Creates settings for a Host that presents `identity`, admits Clients as `admission` says
    /// (M2-124 section 6.4 leaves it to the Host whether to accept an Invitation unasked, ask the
    /// user or require authentication), serves at most `max_sessions` Clients at once, keeps
    /// `events` events for you to poll, uses `session` for the timers and limits of each Session,
    /// and delays and refuses a Client that fails authentication as `auth_throttle` says.
    ///
    /// # Examples
    ///
    /// See the [crate-level example](crate#examples).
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

    /// Sets the most Clients that can have a Session with the Host at once.
    #[must_use]
    pub const fn max_sessions(mut self, max_sessions: NonZeroUsize) -> Self {
        self.max_sessions = max_sessions;
        self
    }

    /// Sets how a Client that gives a wrong answer is delayed and finally refused.
    #[must_use]
    pub const fn auth_throttle(mut self, throttle: AuthThrottle) -> Self {
        self.auth_throttle = throttle;
        self
    }

    /// Sets the timers and error-recovery options used for each Session.
    #[must_use]
    pub const fn session(mut self, session: SessionConfig) -> Self {
        self.session = session;
        self
    }
}

/// One end of a Session that answers the [`Client`]s that invite it (M2-124 section 2.1, "UDP
/// Host", and sections 6.5 to 6.8, the Invitation Replies), each known by its address and port,
/// and sends and receives UMPs with each.
///
/// A `Host` does no input or output and does not read the clock. Run it in the same loop as a
/// [`Client`]: send the UDP packets [`next_transmit`](Self::next_transmit) returns, each to
/// the address in its [`Transmit`], handle the [`Event`]s [`next_event`](Self::next_event)
/// returns, then wait for a UDP packet, which goes to [`on_udp_packet`](Self::on_udp_packet), or for
/// [`deadline`](Self::deadline), when [`on_timeout`](Self::on_timeout) is called. Every call
/// takes the current time as an [`Instant`] measured from one origin you choose.
///
/// # Examples
///
/// See the [crate-level example](crate#examples) for a complete Session.
#[derive(Debug)]
pub struct Host {
    identity: EndpointIdentity,
    /// Shared with each session that answers an Invitation, so no UDP packet
    /// copies it.
    admission: Arc<Admission>,
    max_sessions: NonZeroUsize,
    session_config: SessionConfig,
    auth_throttle: AuthThrottle,
    nonce_source: Arc<dyn CryptoNonceSource>,
    sessions: BTreeMap<SocketAddr, Session<HostRole>>,
    /// Whether an Invitation from a peer with no Session can open one.
    inviting: bool,
    outbox: Outbox,
}

impl Host {
    /// Creates a Host that accepts Invitations as `config` says. `nonce_source` supplies the
    /// random CryptoNonces used for authentication; use random bytes in a real application.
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
            auth_throttle,
            nonce_source: Arc::new(nonce_source),
            sessions: BTreeMap::new(),
            inviting: true,
            outbox: Outbox::new(events),
        }
    }

    /// The Session State with respect to a Client (M2-124 section 6.1).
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
    /// [`SendError::SessionNotEstablished`] when no Session is Established with it.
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

    /// Accepts an Invitation that was reported as an [`Event::Invitation`], with an Invitation
    /// Reply: Accepted (M2-124 section 6.4, "Invitation", and section 6.5). It does nothing for an
    /// Invitation that has ended, as every pending one has after
    /// [`stop_inviting`](Self::stop_inviting).
    pub fn accept(&mut self, now: Instant, peer: SocketAddr) {
        self.with_session(now, peer, |session| session.accept(now));
    }

    /// Rejects an Invitation that was reported as an [`Event::Invitation`], and ends the pending
    /// Session with a Bye (M2-124 section 6.4: the Host may "reject the invitation"; Bye Reason
    /// 0x42, "Invitation Rejected: user did not accept session").
    pub fn reject(&mut self, now: Instant, peer: SocketAddr) {
        self.with_session(now, peer, |session| session.reject(now));
    }

    /// Ends the Session with a Client with a Bye (M2-124 section 6.16).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
    pub fn close(&mut self, now: Instant, peer: SocketAddr, reason: bye::Reason) {
        self.with_session(now, peer, |session| session.close(now, reason));
    }

    /// Opens no Session from now on, for a Host that is going away.
    ///
    /// Each pending Invitation, one the application has not answered or one still to be
    /// authenticated, is ended with a Bye whose reason is [`PowerDown`](bye::Reason::PowerDown)
    /// (0x02, "Power Down"): M2-124 section 6.4 lets the Host "reject the invitation and end the
    /// session with Bye Command with a suitable reason", and section 6.16 has a Host send one "to
    /// end a Session or to terminate a pending Invitation". The Bye is repeated until answered.
    ///
    /// Of a peer it has no Session with the Host then answers only a Bye and a Ping, which M2-124
    /// has a device answer whether or not there is a Session (sections 6.16 and 8), and ignores
    /// every other command. That includes a peer whose Session ends later. The Sessions that are
    /// established go on until each is ended, with [`close`](Self::close) for one.
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
    pub fn stop_inviting(&mut self, now: Instant) {
        self.inviting = false;
        let peers: Vec<SocketAddr> = self.sessions().collect();
        for peer in peers {
            self.with_session(now, peer, |session| {
                session.end_invitation(now, bye::Reason::PowerDown);
            });
        }
    }

    /// Asks a Client to restart the numbering of UMP Data Commands at both ends of the Session
    /// with it (M2-124 section 6.11).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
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

    /// How many peers the Host holds a Session, an open Invitation or a
    /// pending authentication with. A peer that only sent a stray command is not counted.
    #[must_use]
    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    /// Returns the peer address of each Session this Host holds, an Invitation still
    /// waiting for an answer included.
    ///
    /// A Host holds one Session per Client (M2-124 3.2, 8). Ending one is
    /// [`close`](Self::close) with its peer; M2-124 6.16 defines a Bye for one Session and no
    /// operation that ends all of them. The addresses come in ascending order, as [`SocketAddr`]
    /// orders them: IPv4 before IPv6, then by address, then by port.
    pub fn sessions(&self) -> impl Iterator<Item = SocketAddr> + '_ {
        self.sessions.keys().copied()
    }
}

impl Host {
    /// Handles a UDP packet that arrived from `from` at time `now`. A UDP packet that is not
    /// Network MIDI 2.0 is ignored. Afterwards, call [`next_transmit`](Self::next_transmit) and
    /// [`next_event`](Self::next_event).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
    pub fn on_udp_packet(&mut self, from: SocketAddr, udp_packet: &[u8], now: Instant) {
        let take = if self.inviting {
            feed::<HostRole>
        } else {
            feed_uninvited
        };
        if let Some(session) = self.sessions.get_mut(&from) {
            take(session, now, udp_packet);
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
            self.auth_throttle,
            self.session_config,
            self.identity,
            from,
            now,
        );
        take(&mut session, now, udp_packet);
        self.outbox.drain(now, from, &mut session);
        if session.holds_session() {
            self.sessions.insert(from, session);
        }
    }

    /// Handles the passing of time. Call it when [`deadline`](Self::deadline) is reached, with the
    /// current time. It resends commands that were not answered, sends a Ping when the peer has
    /// been silent, asks for missing UMPs, and ends the Session if the peer does not respond.
    /// Calling it early is harmless. The peers are taken in the order of
    /// [`sessions`](Self::sessions), so their UDP packets and events are queued in that order.
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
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

    /// Removes and returns the next UDP packet to send, or `None` if there is none. Call it
    /// until it returns `None` after every call to `connect`, `send`, `close`, `on_udp_packet` or
    /// `on_timeout`.
    pub fn next_transmit(&mut self) -> Option<Transmit> {
        self.outbox.transmits.pop_front()
    }

    /// Removes and returns the next [`Event`] with the time it was queued, or `None` if there is
    /// none. The time is the `now` of the call that queued it. Call it until it returns `None`
    /// after every call that can queue one.
    pub fn next_event(&mut self) -> Option<Arrival> {
        self.outbox.events.pop()
    }

    /// Returns what this endpoint has lost since it was created.
    ///
    /// A count is lost when an event for a received UMP found the queue of events full because
    /// [`next_event`](Self::next_event) was not called often enough; when a Bye or NAK from the
    /// peer had text that was partly unreadable (the command is still acted on); and for each
    /// UMP Data Command given up as lost on the network (an [`Event::UmpDataLost`] reports the
    /// gap). A count is evicted when an event was removed from a full queue to make room for a
    /// later event that changes or ends the Session.
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.outbox.losses
    }

    /// Returns the [`Instant`] at which [`on_timeout`](Self::on_timeout) next needs to be
    /// called, or `None` if nothing is waiting. It is measured from the same origin as the `now`
    /// you pass in.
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
