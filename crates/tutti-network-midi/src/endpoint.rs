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

/// One end of a Session: invites a [`Host`], then sends and receives UMPs with it.
///
/// A `Client` does no input or output and does not read the clock. Run it in a loop:
///
/// 1. Call [`connect`](Self::connect) once to start the Invitation.
/// 2. Send every datagram that [`poll_transmit`](Self::poll_transmit) returns to the Host's
///    address, until it returns `None`.
/// 3. Handle every [`Event`] that [`poll_event`](Self::poll_event) returns, until it returns `None`.
/// 4. Wait until a datagram arrives from the Host or until [`deadline`](Self::deadline),
///    whichever comes first. Pass a datagram to [`on_message`](Self::on_message), or call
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
    /// poll; see [`dropped`](Self::dropped) for what happens past that.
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

    /// Queues an Invitation for the Host, to be returned by [`poll_transmit`](Self::poll_transmit).
    /// The Invitation is repeated until the Host answers or the [`CommandTimeout`](crate::CommandTimeout) passes.
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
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
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
    pub fn close(&mut self, now: Instant, reason: ByeReason) {
        self.session.close(now, reason);
        self.outbox.drain(self.host, &mut self.session);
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
        self.outbox.drain(self.host, &mut self.session);
    }
}

impl Client {
    /// Handles a UDP datagram that arrived from `from` at time `now`. A datagram from any
    /// address but the Host's, or one that is not Network MIDI 2.0, is ignored. Afterwards, call
    /// [`poll_transmit`](Self::poll_transmit) and [`poll_event`](Self::poll_event).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
    pub fn on_message(&mut self, from: SocketAddr, datagram: &[u8], now: Instant) {
        // A Client talks to its Host's address alone.
        if from != self.host {
            return;
        }
        feed(&mut self.session, now, datagram);
        self.outbox.drain(self.host, &mut self.session);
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
        self.outbox.drain(self.host, &mut self.session);
    }

    /// Removes and returns the next UDP datagram to send, or `None` if there is none. Call it
    /// until it returns `None` after every call to `connect`, `send`, `close`, `on_message` or
    /// `on_timeout`.
    pub fn poll_transmit(&mut self) -> Option<Transmit> {
        self.outbox.transmits.pop_front()
    }

    /// Removes and returns the next [`Event`], or `None` if there is none. Call it until it
    /// returns `None` after every call that can queue one.
    pub fn poll_event(&mut self) -> Option<Event> {
        self.outbox.events.pop()
    }

    /// Returns what this endpoint has dropped since it was created.
    ///
    /// A count is lost when an event for a received UMP found the queue of events full because
    /// [`poll_event`](Self::poll_event) was not called often enough; when a Bye or NAK from the
    /// peer had text that was partly unreadable (the command is still acted on); and for each
    /// UMP Data Command given up as lost on the network (an [`Event::DataLost`] reports the
    /// run). A count is evicted when an event was removed from a full queue to make room for a
    /// later event that changes or ends the Session.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.outbox.losses
    }

    /// Returns the [`Instant`] at which [`on_timeout`](Self::on_timeout) next needs to be
    /// called, or `None` if nothing is waiting. It is measured from the same origin as the `now`
    /// you pass in.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.session.deadline()
    }

    /// Ends every Session with a Bye, as an endpoint that powers down does
    /// ([`ByeReason::PowerDown`]).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
    pub fn close_all(&mut self, now: Instant) {
        self.close(now, ByeReason::PowerDown);
    }
}

/// The most events a [`Client`] or a [`Host`] keeps for you to poll. A data event that finds the
/// queue full is dropped and counted in [`dropped`](Host::dropped).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EventCapacity(NonZeroUsize);

impl EventCapacity {
    /// Creates a queue limit of `events` events.
    #[must_use]
    pub const fn new(events: NonZeroUsize) -> Self {
        Self(events)
    }

    /// Returns the number of events.
    #[must_use]
    pub const fn get(self) -> NonZeroUsize {
        self.0
    }
}

/// Settings for a [`Host`].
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
    /// Creates settings for a Host that presents `identity`, accepts every Invitation
    /// ([`Admission::Open`]), serves at most `max_sessions` Clients at once, keeps `events` events
    /// for you to poll, uses `session` for the timers and limits of each Session, and delays and
    /// refuses a Client that fails authentication as `auth_throttle` says.
    /// [`admission`](Self::admission) chooses another way in.
    ///
    /// # Examples
    ///
    /// See the [crate-level example](crate#examples).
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

    /// Sets whether Invitations are accepted automatically, confirmed by you, or checked against a
    /// password.
    #[must_use]
    pub fn admission(mut self, admission: Admission) -> Self {
        self.admission = admission;
        self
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

/// One end of a Session that answers the [`Client`]s that invite it, each known by its address
/// and port, and sends and receives UMPs with each.
///
/// A `Host` does no input or output and does not read the clock. Run it in the same loop as a
/// [`Client`]: send the datagrams [`poll_transmit`](Self::poll_transmit) returns, each to
/// the address in its [`Transmit`], handle the [`Event`]s [`poll_event`](Self::poll_event)
/// returns, then wait for a datagram, which goes to [`on_message`](Self::on_message), or for
/// [`deadline`](Self::deadline), when [`on_timeout`](Self::on_timeout) is called. Every call
/// takes the current time as an [`Instant`] measured from one origin you choose.
///
/// # Examples
///
/// See the [crate-level example](crate#examples) for a complete Session.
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
    /// Creates a Host that accepts Invitations as `config` says. `nonce_source` supplies the
    /// random challenges used for authentication; use random bytes in a real application.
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
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
    pub fn close(&mut self, now: Instant, peer: SocketAddr, reason: ByeReason) {
        self.with_session(peer, |session| session.close(now, reason));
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
    /// Handles a UDP datagram that arrived from `from` at time `now`. A datagram that is not
    /// Network MIDI 2.0 is ignored. Afterwards, call [`poll_transmit`](Self::poll_transmit) and
    /// [`poll_event`](Self::poll_event).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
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
        let peers: Vec<SocketAddr> = self.sessions.keys().copied().collect();
        for peer in peers {
            if let Some(session) = self.sessions.get_mut(&peer) {
                session.on_timeout(now);
                self.outbox.drain(peer, session);
            }
            self.forget_if_idle(peer);
        }
    }

    /// Removes and returns the next UDP datagram to send, or `None` if there is none. Call it
    /// until it returns `None` after every call to `connect`, `send`, `close`, `on_message` or
    /// `on_timeout`.
    pub fn poll_transmit(&mut self) -> Option<Transmit> {
        self.outbox.transmits.pop_front()
    }

    /// Removes and returns the next [`Event`], or `None` if there is none. Call it until it
    /// returns `None` after every call that can queue one.
    pub fn poll_event(&mut self) -> Option<Event> {
        self.outbox.events.pop()
    }

    /// Returns what this endpoint has dropped since it was created.
    ///
    /// A count is lost when an event for a received UMP found the queue of events full because
    /// [`poll_event`](Self::poll_event) was not called often enough; when a Bye or NAK from the
    /// peer had text that was partly unreadable (the command is still acted on); and for each
    /// UMP Data Command given up as lost on the network (an [`Event::DataLost`] reports the
    /// run). A count is evicted when an event was removed from a full queue to make room for a
    /// later event that changes or ends the Session.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.outbox.losses
    }

    /// Returns the [`Instant`] at which [`on_timeout`](Self::on_timeout) next needs to be
    /// called, or `None` if nothing is waiting. It is measured from the same origin as the `now`
    /// you pass in.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.sessions.values().filter_map(Session::deadline).min()
    }

    /// Ends every Session with a Bye, as an endpoint that powers down does
    /// ([`ByeReason::PowerDown`]).
    ///
    /// # Panics
    ///
    /// Panics if `now` is so close to the largest [`Instant`] (`u64::MAX` microseconds) that
    /// adding a session timer to it overflows. Instants from a real clock, measured from
    /// a recent origin, are never that large.
    pub fn close_all(&mut self, now: Instant) {
        let peers: Vec<SocketAddr> = self.sessions.keys().copied().collect();
        for peer in peers {
            self.close(now, peer, ByeReason::PowerDown);
        }
    }
}
