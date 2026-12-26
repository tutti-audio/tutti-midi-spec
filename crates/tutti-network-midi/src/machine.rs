//! One endpoint's relationship with one peer: the session state machine of
//! M2-124 section 6, over no socket and no clock of its own.
//!
//! [`Session<R>`] holds what both roles share: the link, ping and ping timeout, the
//! established, resetting and closing life, the queued commands and events. A
//! [`Role`] holds what only one role has: its data, the states before a Session
//! is established and the commands addressed to it.

use alloc::boxed::Box;
use alloc::vec::Vec;
mod client;
mod host;

use alloc::collections::VecDeque;
use core::net::SocketAddr;
use core::num::NonZeroUsize;
use tutti_ump::Instant;

use tutti_ump::Ump;
use tutti_units::Losses;

use crate::authentication::{self, Digest};
use crate::link::{Link, Received};
use crate::session::{EndedBy, SendError};
use crate::udp_payload::CommandCode;
use crate::ump_data::UmpData;
use crate::{
    AuthChallenge, Bye, Command, EndpointIdentity, Event, Header, Invitation, Nak, PingId,
    RetransmitError, RetransmitRequest, SessionConfig, UserAuthChallenge, UserAuthentication, bye,
    nak, session,
};
use tutti_ump::reserved::MaybeReserved;

pub(crate) use client::ClientRole;
pub(crate) use host::{Capacity, HostRole};

/// What a session produced since its output was last taken.
#[derive(Debug)]
pub(crate) struct Output {
    pub(crate) commands: Vec<Command>,
    pub(crate) events: Vec<Event>,
    pub(crate) losses: Losses,
}

/// A command sent again until it is answered or `repeat_timeout` passes.
#[derive(Clone, Debug)]
pub(crate) struct Repeat {
    command: Command,
    started: Instant,
    next: Instant,
}

impl Repeat {
    fn deadline(&self, config: &SessionConfig) -> Instant {
        self.next.min(self.started + config.repeat_timeout.get())
    }

    /// Sends the command again when its repeat is due.
    fn repeat_due(&mut self, now: Instant, config: &SessionConfig, out: &mut Vec<Command>) {
        if now >= self.next {
            self.next = now + config.repeat_delay.get();
            out.push(self.command.clone());
        }
    }
}

/// Where a Session stands: the states of its life, and the role's own states
/// before it is established.
#[derive(Clone, Debug)]
enum Phase<Opening> {
    Idle,
    /// A state only the role has, between the first Invitation and the Session.
    Opening(Opening),
    Established,
    Resetting(Repeat),
    Closing {
        repeat: Repeat,
        reason: bye::Reason,
    },
}

/// What one of the two roles has that the other has not.
///
/// The roles are a generic over this trait (style guide T19: kinds that share
/// code), not an enum: each owns its data and its opening states, the caller
/// always knows the role, and an endpoint holds only one kind. A method a role
/// does not handle answers the NAK the spec defines, which is behaviour and
/// not an ignored call.
///
/// A command the role is not the addressee of is answered with a NAK, Command
/// Not Expected (M2-124 sections 6.4 to 6.10).
pub(crate) trait Role: Sized {
    /// The states before the Session is established.
    type Opening: core::fmt::Debug;

    /// What the endpoint keeps for all its Sessions of this role.
    type Shared;

    fn opening_state(opening: &Self::Opening) -> session::State;

    fn opening_deadline(opening: &Self::Opening, config: &SessionConfig) -> Instant;

    /// Does the work due at `now` in an opening state.
    fn tick_opening(&mut self, core: &mut Core<Self>, now: Instant);

    fn on_invitation(
        &mut self,
        core: &mut Core<Self>,
        _now: Instant,
        header: Header,
        _invitation: Invitation,
    ) {
        core.nak(nak::Reason::CommandNotExpected, header);
    }

    fn on_auth(
        &mut self,
        core: &mut Core<Self>,
        _shared: &mut Self::Shared,
        _now: Instant,
        header: Header,
        _digest: &Digest,
    ) {
        core.nak(nak::Reason::CommandNotExpected, header);
    }

    fn on_user_auth(
        &mut self,
        core: &mut Core<Self>,
        _shared: &mut Self::Shared,
        _now: Instant,
        header: Header,
        _auth: &UserAuthentication,
    ) {
        core.nak(nak::Reason::CommandNotExpected, header);
    }

    fn on_accepted(
        &mut self,
        core: &mut Core<Self>,
        _now: Instant,
        header: Header,
        _identity: EndpointIdentity,
    ) {
        core.nak(nak::Reason::CommandNotExpected, header);
    }

    fn on_pending(
        &mut self,
        core: &mut Core<Self>,
        _now: Instant,
        header: Header,
        _identity: EndpointIdentity,
    ) {
        core.nak(nak::Reason::CommandNotExpected, header);
    }

    fn on_challenge(
        &mut self,
        core: &mut Core<Self>,
        _now: Instant,
        header: Header,
        _challenge: &AuthChallenge,
    ) {
        core.nak(nak::Reason::CommandNotExpected, header);
    }

    fn on_user_challenge(
        &mut self,
        core: &mut Core<Self>,
        _now: Instant,
        header: Header,
        _challenge: &UserAuthChallenge,
    ) {
        core.nak(nak::Reason::CommandNotExpected, header);
    }
}

/// What both roles of a Session hold.
#[derive(Debug)]
pub(crate) struct Core<R: Role> {
    config: SessionConfig,
    local: EndpointIdentity,
    peer: SocketAddr,
    phase: Phase<R::Opening>,
    remote: Option<EndpointIdentity>,
    link: Link,
    last_heard: Instant,
    last_ping: Option<Instant>,
    ping_id: PingId,
    outstanding_pings: VecDeque<PingId>,
    out: Vec<Command>,
    events: Vec<Event>,
    /// The Command Codes the peer answered with a NAK as not supported, none of which is sent
    /// to it again in this Session (M2-124 section 5.5), Ping excepted. Each is listed once.
    refused: Vec<CommandCode>,
    /// Commands whose advisory text a peer sent partly unreadable, and a Host's unchecked
    /// logins.
    losses: Losses,
}

/// A Session in one role.
#[derive(Debug)]
pub(crate) struct Session<R: Role> {
    core: Core<R>,
    role: R,
}

impl<R: Role> Session<R> {
    fn new(
        role: R,
        config: SessionConfig,
        local: EndpointIdentity,
        peer: SocketAddr,
        now: Instant,
    ) -> Self {
        Self {
            core: Core {
                config,
                local,
                peer,
                phase: Phase::Idle,
                remote: None,
                link: Link::new(),
                last_heard: now,
                last_ping: None,
                ping_id: PingId::new(0),
                outstanding_pings: VecDeque::new(),
                out: Vec::new(),
                events: Vec::new(),
                refused: Vec::new(),
                losses: Losses::ZERO,
            },
            role,
        }
    }

    pub(crate) fn state(&self) -> session::State {
        self.core.state()
    }

    /// The commands and events the last calls produced, and what they lost.
    pub(crate) fn take_output(&mut self) -> Output {
        let core = &mut self.core;
        let mut commands = core::mem::take(&mut core.out);
        commands.retain(|command| !core.refused.contains(&command.code()));
        Output {
            commands,
            events: core::mem::take(&mut core.events),
            losses: core::mem::take(&mut core.losses),
        }
    }

    pub(crate) fn remote(&self) -> Option<EndpointIdentity> {
        self.core.remote
    }

    /// Ends the Session or the invitation with a Bye that is repeated until
    /// answered.
    pub(crate) fn close(&mut self, now: Instant, reason: bye::Reason) {
        self.core.close(now, reason);
    }

    /// Starts a Session Reset (M2-124 section 6.11).
    pub(crate) fn reset(&mut self, now: Instant) {
        self.core.reset(now);
    }

    /// Queues UMP for the peer.
    pub(crate) fn send_ump(&mut self, now: Instant, packets: &[Ump]) -> Result<(), SendError> {
        let core = &mut self.core;
        if !matches!(core.phase, Phase::Established) {
            return Err(SendError::SessionNotEstablished {
                state: core.state(),
            });
        }
        if core.refused.contains(&CommandCode::UmpData) {
            return Err(SendError::NotSupportedByPeer);
        }
        core.link.send(now, &core.config, packets, &mut core.out);
        Ok(())
    }

    /// Takes one command of a received UDP packet, with the header it arrived
    /// under: a NAK of the command quotes that header.
    pub(crate) fn on_command(
        &mut self,
        shared: &mut R::Shared,
        header: Header,
        command: Command,
        now: Instant,
    ) {
        let (core, role) = (&mut self.core, &mut self.role);
        core.last_heard = now;
        match command {
            Command::Ping(id) => core.out.push(Command::PingReply(id)),
            Command::PingReply(id) => core.on_ping_reply(id, header),
            Command::Nak(nak) => core.on_nak(now, &nak),
            Command::Bye(bye) => core.on_bye(&bye),
            Command::ByeReply => {
                if let Phase::Closing { reason, .. } = core.phase {
                    core.finish(EndedBy::Local, reason.into());
                }
            }
            Command::Invitation(invitation) => role.on_invitation(core, now, header, invitation),
            Command::InvitationWithAuthentication(digest) => {
                role.on_auth(core, shared, now, header, &digest)
            }
            Command::InvitationWithUserAuthentication(auth) => {
                role.on_user_auth(core, shared, now, header, &auth)
            }
            Command::InvitationReplyAccepted(identity) => {
                role.on_accepted(core, now, header, identity)
            }
            Command::InvitationReplyPending(identity) => {
                role.on_pending(core, now, header, identity)
            }
            Command::InvitationReplyAuthenticationRequired(challenge) => {
                role.on_challenge(core, now, header, &challenge)
            }
            Command::InvitationReplyUserAuthenticationRequired(challenge) => {
                role.on_user_challenge(core, now, header, &challenge);
            }
            Command::UmpData(data) => core.on_ump_data(now, data),
            Command::RetransmitRequest(request) => core.on_retransmit_request(now, header, request),
            Command::RetransmitError(error) => core.on_retransmit_error(now, error),
            Command::SessionReset => core.on_session_reset(now),
            Command::SessionResetReply => core.on_session_reset_reply(now),
        }
    }

    /// Takes a command that could not be read: unknown codes are NAKed as
    /// unsupported, anything else as malformed. A malformed Invitation is a
    /// protocol error that ends the exchange.
    pub(crate) fn refuse_command(
        &mut self,
        now: Instant,
        header: Header,
        error: crate::ParseError,
    ) {
        let core = &mut self.core;
        core.last_heard = now;
        match error {
            crate::ParseError::UnknownCode(_) => core.nak(nak::Reason::CommandNotSupported, header),
            crate::ParseError::Truncated => {}
            _ if header.code() == MaybeReserved::Value(CommandCode::Invitation) => {
                if matches!(core.phase, Phase::Idle) {
                    core.refuse(now, bye::Reason::ProtocolError);
                }
            }
            _ => core.nak(nak::Reason::CommandMalformed, header),
        }
    }

    /// The next instant `on_timeout` has work at.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        let core = &self.core;
        let config = &core.config;
        let earliest = |times: &[Option<Instant>]| times.iter().flatten().copied().min();
        match &core.phase {
            Phase::Idle => None,
            Phase::Opening(opening) => Some(R::opening_deadline(opening, config)),
            Phase::Resetting(r) | Phase::Closing { repeat: r, .. } => Some(r.deadline(config)),
            Phase::Established => earliest(&[
                Some(core.last_heard + config.ping_timeout.get()),
                Some(core.next_ping()),
                core.link.idle_deadline(),
                core.link.gap_deadline(),
            ]),
        }
    }

    pub(crate) fn on_timeout(&mut self, now: Instant) {
        let (core, role) = (&mut self.core, &mut self.role);
        let config = core.config;
        match &mut core.phase {
            Phase::Idle => {}
            Phase::Opening(_) => role.tick_opening(core, now),
            Phase::Resetting(r) => {
                if now >= r.started + config.repeat_timeout.get() {
                    return core.close(now, bye::Reason::Timeout);
                }
                r.repeat_due(now, &config, &mut core.out);
            }
            Phase::Closing { repeat, reason } => {
                let reason = *reason;
                if now >= repeat.started + config.repeat_timeout.get() {
                    return core.finish(EndedBy::Local, reason.into());
                }
                repeat.repeat_due(now, &config, &mut core.out);
            }
            Phase::Established => core.tick_established(now),
        }
    }
}

impl<R: Role> Core<R> {
    fn state(&self) -> session::State {
        match &self.phase {
            Phase::Idle => session::State::Idle,
            Phase::Opening(opening) => R::opening_state(opening),
            Phase::Established => session::State::EstablishedSession,
            Phase::Resetting(_) => session::State::PendingSessionReset,
            Phase::Closing { .. } => session::State::PendingBye,
        }
    }

    fn start_repeat(&mut self, now: Instant, command: Command) -> Repeat {
        self.out.push(command.clone());
        Repeat {
            command,
            started: now,
            next: now + self.config.repeat_delay.get(),
        }
    }

    fn nak(&mut self, reason: nak::Reason, refused: Header) {
        self.out
            .push(Command::Nak(Box::new(Nak::new(reason, refused))));
    }

    fn close(&mut self, now: Instant, reason: bye::Reason) {
        if matches!(self.phase, Phase::Closing { .. } | Phase::Idle) {
            return;
        }
        self.refuse(now, reason);
    }

    /// Ends the exchange with a peer that was never in a Session: a Bye
    /// repeated until answered, with no state before it.
    fn refuse(&mut self, now: Instant, reason: bye::Reason) {
        let repeat = self.start_repeat(now, Command::Bye(Box::new(Bye::new(reason))));
        self.phase = Phase::Closing { repeat, reason };
    }

    fn finish(&mut self, ended_by: EndedBy, reason: MaybeReserved<bye::Reason>) {
        self.phase = Phase::Idle;
        self.link = Link::new();
        self.remote = None;
        self.outstanding_pings.clear();
        self.last_ping = None;
        self.refused.clear();
        self.events.push(Event::Closed {
            peer: self.peer,
            ended_by,
            reason,
        });
    }

    fn reset(&mut self, now: Instant) {
        if matches!(self.phase, Phase::Established)
            && !self.refused.contains(&CommandCode::SessionReset)
        {
            let repeat = self.start_repeat(now, Command::SessionReset);
            self.phase = Phase::Resetting(repeat);
        }
    }

    /// Begins the Session. A Host's Accepted is queued by the Host.
    fn establish(&mut self, now: Instant) {
        self.link.reset();
        self.last_heard = now;
        self.last_ping = None;
        self.phase = Phase::Established;
        if let Some(remote) = self.remote {
            self.events.push(Event::Established {
                peer: self.peer,
                remote,
            });
        }
    }

    fn not_established(&mut self, now: Instant) {
        if !matches!(self.phase, Phase::Closing { .. }) {
            self.refuse(now, bye::Reason::SessionNotEstablished);
        }
    }

    /// Reports what the link handed up: the gaps it gave up on, then the UMPs.
    fn report(&mut self, received: Received) {
        let peer = self.peer;
        self.losses += received.losses();
        self.events
            .extend(received.lost.into_iter().map(|gap| Event::UmpDataLost {
                peer,
                first: gap.first,
                count: gap.count,
            }));
        self.events.extend(
            received
                .delivered
                .into_iter()
                .map(|packet| Event::Ump { peer, packet }),
        );
    }

    fn on_ping_reply(&mut self, id: PingId, header: Header) {
        if let Some(at) = self.outstanding_pings.iter().position(|&p| p == id) {
            self.outstanding_pings.remove(at);
        } else {
            self.nak(nak::Reason::BadPingReply, header);
        }
    }

    fn on_ump_data(&mut self, now: Instant, data: UmpData) {
        match self.phase {
            Phase::Established => {
                let received = self.link.receive(now, &self.config, data);
                self.report(received);
            }
            Phase::Resetting(_) => {}
            _ => self.not_established(now),
        }
    }

    fn on_retransmit_request(&mut self, now: Instant, header: Header, request: RetransmitRequest) {
        match self.phase {
            Phase::Established | Phase::Resetting(_) if self.config.retransmit_buffer.is_none() => {
                self.nak(nak::Reason::CommandNotSupported, header);
            }
            Phase::Established => self.link.retransmit(request, &mut self.out),
            Phase::Resetting(_) => {}
            _ => self.not_established(now),
        }
    }

    fn on_retransmit_error(&mut self, now: Instant, error: RetransmitError) {
        match self.phase {
            Phase::Established => {
                let received = self.link.on_retransmit_error(error);
                self.report(received);
            }
            Phase::Resetting(_) => {}
            _ => self.not_established(now),
        }
    }

    fn on_session_reset(&mut self, now: Instant) {
        match self.phase {
            Phase::Established | Phase::Resetting(_) => {
                self.out.push(Command::SessionResetReply);
                self.link.reset();
                self.events.push(Event::SessionReset { peer: self.peer });
            }
            _ => self.not_established(now),
        }
    }

    fn on_session_reset_reply(&mut self, now: Instant) {
        match self.phase {
            Phase::Resetting(_) => {
                self.link.reset();
                self.phase = Phase::Established;
                self.events.push(Event::SessionReset { peer: self.peer });
            }
            Phase::Established => self.reset(now),
            _ => self.not_established(now),
        }
    }

    fn on_nak(&mut self, now: Instant, nak: &Nak) {
        self.count_cut_text(nak.text.cut());
        if nak.reason == MaybeReserved::Value(nak::Reason::CommandNotSupported)
            && let MaybeReserved::Value(code) = nak.refused.code()
        {
            self.on_not_supported(now, code);
        }
        self.events.push(Event::Nak {
            peer: self.peer,
            reason: nak.reason,
            command_code: nak.refused.code(),
        });
    }

    /// Remembers that the peer does not support `code`. A NAK ends no Session (M2-124 section
    /// 6.15): a command awaiting a reply is no longer repeated and times out as an unanswered
    /// one does, except a Session Reset, which the peer has not carried out.
    ///
    /// A Ping is sent again all the same, though section 5.5 says a refused Command should not
    /// be: a NAK ends no Session, and a Session ends only when its Pings draw no reply (section
    /// 6.13). The NAK is such a reply, so a peer that refuses every Ping stays, and one that
    /// falls silent, or whose address was forged, is still found. The NAK does not say which
    /// Ping it refuses, so the oldest outstanding one is dropped.
    fn on_not_supported(&mut self, now: Instant, code: CommandCode) {
        if code == CommandCode::Ping {
            self.outstanding_pings.pop_front();
            return;
        }
        if !self.refused.contains(&code) {
            self.refused.push(code);
        }
        match (&self.phase, code) {
            (Phase::Established, CommandCode::RetransmitRequest) => {
                self.link.on_retransmit_not_supported(now);
            }
            (Phase::Resetting(_), CommandCode::SessionReset) => self.phase = Phase::Established,
            _ => {}
        }
    }

    /// Counts a command whose advisory text a peer sent partly unreadable.
    fn count_cut_text(&mut self, cut: Option<NonZeroUsize>) {
        if cut.is_some() {
            self.losses += Losses::lost(1);
        }
    }

    fn on_bye(&mut self, bye: &Bye) {
        self.count_cut_text(bye.text.cut());
        // Every Bye is answered, repeated ones and ones from a peer that is
        // in no Session with this endpoint included.
        self.out.push(Command::ByeReply);
        match self.phase {
            Phase::Idle => {}
            Phase::Closing { reason, .. } => self.finish(EndedBy::Local, reason.into()),
            _ => self.finish(EndedBy::Remote, bye.reason),
        }
    }

    fn authentication_failed(&mut self, now: Instant, state: authentication::State) {
        self.events.push(Event::AuthenticationFailed {
            peer: self.peer,
            state,
        });
        self.close(now, bye::Reason::InvitationCanceled);
    }

    fn next_ping(&self) -> Instant {
        let quiet_until = self.last_heard + self.config.ping_interval.get();
        match self.last_ping {
            Some(sent) => quiet_until.max(sent + self.config.ping_interval.get()),
            None => quiet_until,
        }
    }

    fn tick_established(&mut self, now: Instant) {
        let config = self.config;
        if now >= self.last_heard + config.ping_timeout.get() {
            return self.close(now, bye::Reason::Timeout);
        }
        if now >= self.next_ping() {
            let id = self.ping_id;
            self.ping_id = id.next();
            self.outstanding_pings.push_back(id);
            if self.outstanding_pings.len() > self.config.outstanding_pings.get() {
                self.outstanding_pings.pop_front();
            }
            self.last_ping = Some(now);
            self.out.push(Command::Ping(id));
        }
        self.link.on_idle(now, &config, &mut self.out);
        let received = self.link.on_gap_timeout(now, &config, &mut self.out);
        self.report(received);
    }
}
