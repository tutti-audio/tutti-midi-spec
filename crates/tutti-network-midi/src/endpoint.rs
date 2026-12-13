//! [`Client`] and [`Host`]: the two roles over any number of datagrams. Each
//! takes a datagram or the clock and gives a datagram, an event or the next
//! time it wants the clock; neither blocks, reads a clock or touches the
//! network.

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::sync::Arc;
use tutti_ump::Instant;

use tutti_ump::Ump;
use tutti_units::Losses;

use crate::datagram::pack;
use crate::session::{Capacity, ClientRole, HostRole, Role, Session};
use crate::{
    Admission, AuthThrottle, ByeReason, Commands, Credentials, EndpointIdentity, Event,
    NonceSource, SendError, SessionConfig, SessionState, Transmit,
};

/// The events an endpoint holds for the application, at most as many as its
/// cap: an application that never polls costs the endpoint a bounded amount of
/// memory. Every event lost is counted
/// ([`dropped`](Host::dropped)).
///
/// A data event (`Ump`, `DataLost`, `Reset`, `Nak`) that finds the queue full
/// is dropped. The events of a session's life (`Established`, `Confirm`,
/// `Closed`, `AuthenticationFailed` and `NonceError`) take priority:
/// one that finds the queue full evicts the oldest data event, and when no
/// data event is queued, the oldest session-life event. Session-life events
/// are lost only when the queue holds nothing else.
#[derive(Debug)]
struct EventQueue {
    events: VecDeque<Event>,
    cap: NonZeroUsize,
}

impl EventQueue {
    fn new(cap: NonZeroUsize) -> Self {
        Self {
            events: VecDeque::new(),
            cap,
        }
    }

    /// Queues `event`, and returns what the queue lost to make room for it or
    /// for want of room.
    fn push(&mut self, event: Event) -> Losses {
        if self.events.len() < self.cap.get() {
            self.events.push_back(event);
            Losses::ZERO
        } else if is_lifecycle(&event) {
            let oldest_data = self.events.iter().position(|e| !is_lifecycle(e));
            self.events.remove(oldest_data.unwrap_or(0));
            self.events.push_back(event);
            Losses::evicted(1)
        } else {
            Losses::lost(1)
        }
    }

    fn pop(&mut self) -> Option<Event> {
        self.events.pop_front()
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

    /// Moves a session's output here: its commands packed into datagrams for
    /// `peer`, its events in order.
    fn drain(&mut self, peer: SocketAddr, session: &mut Session<impl Role>) {
        let output = session.take_output();
        self.losses += output.losses;
        self.transmits.extend(
            pack(&output.commands)
                .into_iter()
                .map(|datagram| Transmit { to: peer, datagram }),
        );
        for event in output.events {
            self.losses += self.events.push(event);
        }
    }
}

/// Whether an event reports a session's life rather than carrying data.
const fn is_lifecycle(event: &Event) -> bool {
    matches!(
        event,
        Event::Established { .. }
            | Event::Confirm { .. }
            | Event::Closed { .. }
            | Event::AuthenticationFailed { .. }
            | Event::NonceError { .. }
    )
}

/// Feeds the commands of a datagram to a session. A datagram that does not
/// carry the signature is ignored whole.
fn feed<R: Role>(session: &mut Session<R>, now: Instant, datagram: &[u8]) {
    let Ok(mut commands) = Commands::new(datagram) else {
        return;
    };
    while let Some(received) = commands.next_received() {
        match received {
            Ok((header, command)) => session.on_message(header, command, now),
            Err(refused) => session.refuse_command(now, refused.header, refused.error),
        }
    }
}

/// A Client: invites one Host and holds the Session with it.
#[derive(Debug)]
pub struct Client {
    host: SocketAddr,
    session: Session<ClientRole>,
    outbox: Outbox,
}

impl Client {
    /// A Client that will invite the Host at `host` and holds at most
    /// `events` events for the application. Nothing is sent until
    /// [`connect`](Self::connect).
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

    /// Sends the Invitation, and repeats it until the Host answers.
    pub fn connect(&mut self, now: Instant) {
        self.session.invite(now);
        self.outbox.drain(self.host, &mut self.session);
    }

    /// The state with respect to the Host.
    #[must_use]
    pub fn state(&self) -> SessionState {
        self.session.state()
    }

    /// Who the Host says it is, once it has answered.
    #[must_use]
    pub fn remote(&self) -> Option<EndpointIdentity> {
        self.session.remote()
    }

    /// Sends UMP to the Host.
    ///
    /// # Errors
    ///
    /// [`SendError::NotEstablished`] when no Session is Established.
    pub fn send(&mut self, now: Instant, packets: &[Ump]) -> Result<(), SendError> {
        self.session.send_ump(now, packets)?;
        self.outbox.drain(self.host, &mut self.session);
        Ok(())
    }

    /// Ends the Session with a Bye.
    pub fn close(&mut self, now: Instant, reason: ByeReason) {
        self.session.close(now, reason);
        self.outbox.drain(self.host, &mut self.session);
    }

    /// Sends a Session Reset: resets the sequence numbers at both ends (M2-124 section
    /// 6.11). It does not clear this endpoint's queues: that is a restart, not a Session
    /// Reset.
    pub fn session_reset(&mut self, now: Instant) {
        self.session.reset(now);
        self.outbox.drain(self.host, &mut self.session);
    }
}

impl Client {
    /// Takes a datagram received from `from` at `now`.
    pub fn on_message(&mut self, from: SocketAddr, datagram: &[u8], now: Instant) {
        // A Client talks to its Host's address alone.
        if from != self.host {
            return;
        }
        feed(&mut self.session, now, datagram);
        self.outbox.drain(self.host, &mut self.session);
    }

    /// Does the work that is due at `now`: repeats, pings, retransmit
    /// requests, idle declarations and timeouts.
    pub fn on_timeout(&mut self, now: Instant) {
        self.session.on_timeout(now);
        self.outbox.drain(self.host, &mut self.session);
    }

    /// The next datagram to send, if one is queued.
    pub fn poll_transmit(&mut self) -> Option<Transmit> {
        self.outbox.transmits.pop_front()
    }

    /// The next event for the application, if one is queued.
    pub fn poll_event(&mut self) -> Option<Event> {
        self.outbox.events.pop()
    }

    /// What was dropped since this was made: events dropped because as many
    /// events as its queue holds were already waiting for
    /// [`poll_event`](Self::poll_event) (a data event that found the queue full
    /// is [lost](Losses::lost), and an event a later session-life event
    /// displaced is [evicted](Losses::evicted)), a Bye or NAK whose advisory
    /// text a peer sent partly unreadable ([lost](Losses::lost), though the
    /// command is acted on), and each UMP Data Command given up as lost (an
    /// [`Event::DataLost`] reports the run).
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.outbox.losses
    }

    /// When [`on_timeout`](Self::on_timeout) next has work, if ever.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.session.deadline()
    }

    /// Ends every Session with a Bye, as an endpoint that powers down does
    /// ([`ByeReason::PowerDown`]).
    pub fn close_all(&mut self, now: Instant) {
        self.close(now, ByeReason::PowerDown);
    }
}

/// How many events an endpoint holds for the application: a [`Client`] or a [`Host`] drops
/// the data events that find the queue full and counts them
/// ([`dropped`](Host::dropped)). Its own type, so it is not swapped with the
/// number of Clients a Host serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EventCapacity(NonZeroUsize);

impl EventCapacity {
    /// A queue of `events` events.
    #[must_use]
    pub const fn new(events: NonZeroUsize) -> Self {
        Self(events)
    }

    /// How many events.
    #[must_use]
    pub const fn get(self) -> NonZeroUsize {
        self.0
    }
}

/// How a Host is set up.
#[derive(Clone, Debug)]
pub struct HostConfig {
    identity: EndpointIdentity,
    admission: Admission,
    max_sessions: NonZeroUsize,
    events: EventCapacity,
    session: SessionConfig,
    auth_throttle: AuthThrottle,
}

impl HostConfig {
    /// A Host of `identity` that accepts every Invitation ([`Admission::Open`]), serves at
    /// most `max_sessions` Clients at once, holds `events` events for the application, runs
    /// each Session as `session` says and slows and ends a Client that fails authentication
    /// as `auth_throttle` says. [`admission`](Self::admission) chooses another way in.
    #[must_use]
    pub const fn new(
        identity: EndpointIdentity,
        max_sessions: NonZeroUsize,
        events: EventCapacity,
        session: SessionConfig,
        auth_throttle: AuthThrottle,
    ) -> Self {
        Self {
            identity,
            admission: Admission::Open,
            max_sessions,
            events,
            session,
            auth_throttle,
        }
    }

    /// How an Invitation becomes a Session.
    #[must_use]
    pub fn admission(mut self, admission: Admission) -> Self {
        self.admission = admission;
        self
    }

    /// How many Clients are served at once.
    #[must_use]
    pub const fn max_sessions(mut self, max_sessions: NonZeroUsize) -> Self {
        self.max_sessions = max_sessions;
        self
    }

    /// How a Client that fails authentication is slowed and ended.
    #[must_use]
    pub const fn auth_throttle(mut self, throttle: AuthThrottle) -> Self {
        self.auth_throttle = throttle;
        self
    }

    /// How each Session sends, repeats and recovers.
    #[must_use]
    pub const fn session(mut self, session: SessionConfig) -> Self {
        self.session = session;
        self
    }
}

/// A Host: serves any number of Clients, each known by its address and port.
#[derive(Debug)]
pub struct Host {
    identity: EndpointIdentity,
    /// Shared with each session that answers an Invitation, so no datagram
    /// copies it.
    admission: Arc<Admission>,
    max_sessions: NonZeroUsize,
    session_config: SessionConfig,
    auth_throttle: AuthThrottle,
    nonce_source: Arc<dyn NonceSource>,
    sessions: HashMap<SocketAddr, Session<HostRole>>,
    outbox: Outbox,
}

impl Host {
    /// A Host that takes its nonces from `nonce_source`: random bytes in an application, a
    /// fixed value in a test that must repeat.
    #[must_use]
    pub fn new(config: HostConfig, nonce_source: impl NonceSource + 'static) -> Self {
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
            sessions: HashMap::new(),
            outbox: Outbox::new(events),
        }
    }

    /// The state with respect to a Client.
    #[must_use]
    pub fn state(&self, peer: SocketAddr) -> SessionState {
        self.sessions
            .get(&peer)
            .map_or(SessionState::Idle, Session::state)
    }

    /// Sends UMP to a Client.
    ///
    /// # Errors
    ///
    /// [`SendError::NotEstablished`] when no Session is Established with it.
    pub fn send(
        &mut self,
        now: Instant,
        peer: SocketAddr,
        packets: &[Ump],
    ) -> Result<(), SendError> {
        let Some(session) = self.sessions.get_mut(&peer) else {
            return Err(SendError::NotEstablished {
                state: SessionState::Idle,
            });
        };
        session.send_ump(now, packets)?;
        self.outbox.drain(peer, session);
        Ok(())
    }

    /// Accepts an Invitation that was reported as an
    /// [`Event::Confirm`].
    pub fn accept(&mut self, now: Instant, peer: SocketAddr) {
        self.with_session(peer, |session| session.accept(now));
    }

    /// Declines an Invitation that was reported as an [`Event::Confirm`].
    pub fn decline(&mut self, now: Instant, peer: SocketAddr) {
        self.with_session(peer, |session| session.decline(now));
    }

    /// Ends the Session with a Client with a Bye.
    pub fn close(&mut self, now: Instant, peer: SocketAddr, reason: ByeReason) {
        self.with_session(peer, |session| session.close(now, reason));
    }

    /// Sends a Session Reset to a Client: resets the sequence numbers at both ends of the
    /// Session with it (M2-124 section 6.11).
    pub fn session_reset(&mut self, now: Instant, peer: SocketAddr) {
        self.with_session(peer, |session| session.reset(now));
    }

    fn with_session(&mut self, peer: SocketAddr, act: impl FnOnce(&mut Session<HostRole>)) {
        if let Some(session) = self.sessions.get_mut(&peer) {
            act(session);
            self.outbox.drain(peer, session);
            self.forget_if_idle(peer);
        }
    }

    fn forget_if_idle(&mut self, peer: SocketAddr) {
        if self
            .sessions
            .get(&peer)
            .is_some_and(|s| s.state() == SessionState::Idle)
        {
            self.sessions.remove(&peer);
        }
    }

    /// How many peers the Host holds a Session, an open Invitation or a
    /// challenge with. A peer that only sent a stray command is not counted.
    #[must_use]
    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }
}

impl Host {
    /// Takes a datagram received from `from` at `now`.
    pub fn on_message(&mut self, from: SocketAddr, datagram: &[u8], now: Instant) {
        if let Some(session) = self.sessions.get_mut(&from) {
            feed(session, now, datagram);
            self.outbox.drain(from, session);
            self.forget_if_idle(from);
            return;
        }
        // No Session with this peer: answer it from a session that lives for
        // this datagram. Only an Invitation that opens something is kept, so a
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
        feed(&mut session, now, datagram);
        self.outbox.drain(from, &mut session);
        if session.holds_session() {
            self.sessions.insert(from, session);
        }
    }

    /// Does the work that is due at `now`: repeats, pings, retransmit
    /// requests, idle declarations and timeouts.
    pub fn on_timeout(&mut self, now: Instant) {
        let peers: Vec<SocketAddr> = self.sessions.keys().copied().collect();
        for peer in peers {
            if let Some(session) = self.sessions.get_mut(&peer) {
                session.on_timeout(now);
                self.outbox.drain(peer, session);
            }
            self.forget_if_idle(peer);
        }
    }

    /// The next datagram to send, if one is queued.
    pub fn poll_transmit(&mut self) -> Option<Transmit> {
        self.outbox.transmits.pop_front()
    }

    /// The next event for the application, if one is queued.
    pub fn poll_event(&mut self) -> Option<Event> {
        self.outbox.events.pop()
    }

    /// What was dropped since this was made: events dropped because as many
    /// events as its queue holds were already waiting for
    /// [`poll_event`](Self::poll_event) (a data event that found the queue full
    /// is [lost](Losses::lost), and an event a later session-life event
    /// displaced is [evicted](Losses::evicted)), a Bye or NAK whose advisory
    /// text a peer sent partly unreadable ([lost](Losses::lost), though the
    /// command is acted on), and each UMP Data Command given up as lost (an
    /// [`Event::DataLost`] reports the run).
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.outbox.losses
    }

    /// When [`on_timeout`](Self::on_timeout) next has work, if ever.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.sessions.values().filter_map(Session::deadline).min()
    }

    /// Ends every Session with a Bye, as an endpoint that powers down does
    /// ([`ByeReason::PowerDown`]).
    pub fn close_all(&mut self, now: Instant) {
        let peers: Vec<SocketAddr> = self.sessions.keys().copied().collect();
        for peer in peers {
            self.close(now, peer, ByeReason::PowerDown);
        }
    }
}
