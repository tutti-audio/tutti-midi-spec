//! The Host role: it answers Invitations, challenges and admits Clients.

use alloc::boxed::Box;
use alloc::sync::Arc;
use core::net::SocketAddr;
use tutti_ump::Instant;
use tutti_units::Losses;

use super::{Core, Phase, Role, Session};
use crate::authentication::{Admission, CryptoNonce, CryptoNonceSource, Digest};
use crate::challenge::{AuthInvitation, Authentication, Challenge};
use crate::login_guard::LoginGuard;
use crate::{
    Command, EndpointIdentity, Event, Header, Invitation, SessionConfig, UserAuthentication, bye,
    nak, session,
};

#[derive(Clone, Debug)]
pub(crate) struct Challenged {
    /// What the Client was challenged with.
    challenge: Challenge,
    nonce: CryptoNonce,
    since: Instant,
    /// A reply kept back so a guessing peer is slowed.
    delayed: Option<(Instant, Command)>,
}

/// The states of a Host before the Session is established.
#[derive(Clone, Debug)]
pub(crate) enum HostOpening {
    /// The Host waits for its application to accept or reject.
    Confirming { since: Instant },
    /// The Host waits for the answer to its challenge. Boxed: `Challenged` is
    /// 232 bytes against 16 for the other state (clippy `large_enum_variant`).
    Challenged(Box<Challenged>),
}

/// Whether a Host has room for another Client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Capacity {
    Available,
    Full,
}

/// What a Host holds that a Client does not: how it admits, the source of its
/// nonces and whether it has room. The count of failed logins is the Host's, shared by its
/// Sessions ([`Role::Shared`]).
#[derive(Debug)]
pub(crate) struct HostRole {
    admission: Arc<Admission>,
    nonce_source: Arc<dyn CryptoNonceSource>,
    capacity: Capacity,
}

impl Session<HostRole> {
    pub(crate) fn host(
        admission: Arc<Admission>,
        nonce_source: Arc<dyn CryptoNonceSource>,
        capacity: Capacity,
        config: SessionConfig,
        local: EndpointIdentity,
        peer: SocketAddr,
        now: Instant,
    ) -> Self {
        let role = HostRole {
            admission,
            nonce_source,
            capacity,
        };
        Self::new(role, config, local, peer, now)
    }

    /// Whether the peer is in a Session, or an Invitation or challenge is
    /// open with it: what a Host keeps an entry for.
    pub(crate) fn holds_session(&self) -> bool {
        matches!(
            self.state(),
            session::State::PendingInvitation
                | session::State::AuthenticationRequired
                | session::State::EstablishedSession
        )
    }

    /// Begins the Session after the application accepted the Invitation it was
    /// asked about.
    pub(crate) fn accept(&mut self, now: Instant) {
        if matches!(
            self.core.phase,
            Phase::Opening(HostOpening::Confirming { .. })
        ) {
            self.role.admit(&mut self.core, now);
        }
    }

    /// Ends a pending Invitation, unanswered or unauthenticated, with a Bye. An
    /// established Session is left as it is.
    pub(crate) fn end_invitation(&mut self, now: Instant, reason: bye::Reason) {
        if matches!(self.core.phase, Phase::Opening(_)) {
            self.core.refuse(now, reason);
        }
    }

    pub(crate) fn reject(&mut self, now: Instant) {
        if matches!(
            self.core.phase,
            Phase::Opening(HostOpening::Confirming { .. })
        ) {
            self.core.refuse(now, bye::Reason::UserDidNotAccept);
        }
    }
}

impl HostRole {
    /// Tells the Client it is accepted and begins the Session.
    fn admit(&self, core: &mut Core<Self>, now: Instant) {
        core.out.push(Command::InvitationReplyAccepted(core.local));
        core.establish(now);
    }

    /// Answers an Invitation with the challenge its Client must meet.
    fn challenge(
        &self,
        core: &mut Core<Self>,
        now: Instant,
        invitation: &Invitation,
        challenge: Challenge,
    ) {
        let local = core.local;
        if !invitation.capabilities.contains(challenge.required()) {
            return core.refuse(now, bye::Reason::NoMatchingAuthenticationMethod);
        }
        let nonce = match self.nonce_source.nonce() {
            Ok(nonce) => nonce,
            Err(error) => {
                core.events.push(Event::CryptoNonceError {
                    peer: core.peer,
                    error,
                });
                return core.refuse(now, bye::Reason::UnknownOrUndefined);
            }
        };
        core.out.push(challenge.first().command(nonce, local));
        core.phase = Phase::Opening(HostOpening::Challenged(Box::new(Challenged {
            challenge,
            nonce,
            since: now,
            delayed: None,
        })));
    }

    /// Checks an authenticated Invitation against the challenge in hand.
    ///
    /// While the reply to a failure is delayed the Invitation is neither checked nor answered:
    /// the delayed reply is the one that is due (M2-124 sections 6.7 and 6.8), and the Client
    /// repeats its Invitation until it is answered (section 6.2).
    fn authenticate(
        &self,
        core: &mut Core<Self>,
        logins: &mut LoginGuard,
        now: Instant,
        header: Header,
        invitation: AuthInvitation<'_>,
    ) {
        let local = core.local;
        let peer = core.peer.ip();
        match &mut core.phase {
            Phase::Opening(HostOpening::Challenged(c)) => {
                if logins.is_delayed(peer, now) {
                    core.losses += Losses::refused(1);
                    return;
                }
                let account = c.challenge.account(invitation);
                let state = match c.challenge.authenticate(&c.nonce, invitation) {
                    Authentication::NotExpected => {
                        return core.nak(nak::Reason::CommandNotExpected, header);
                    }
                    Authentication::Authenticated => {
                        logins.succeed(peer, account);
                        return self.admit(core, now);
                    }
                    Authentication::Failed(state) => state,
                };
                let (failures, delay) = logins.fail(peer, account, now);
                if failures >= logins.max_failures().get() {
                    return core.refuse(now, state.bye_reason());
                }
                let again = state.command(c.nonce, local);
                c.delayed = Some((now + delay, again));
            }
            Phase::Established | Phase::Resetting(_) => {
                core.out.push(Command::InvitationReplyAccepted(local))
            }
            Phase::Closing { .. } | Phase::Opening(HostOpening::Confirming { .. }) => {}
            Phase::Idle => core.refuse(now, bye::Reason::MissingPriorInvitation),
        }
    }
}

impl Role for HostRole {
    type Opening = HostOpening;
    type Shared = LoginGuard;

    fn opening_state(opening: &HostOpening) -> session::State {
        match opening {
            HostOpening::Confirming { .. } => session::State::PendingInvitation,
            HostOpening::Challenged(_) => session::State::AuthenticationRequired,
        }
    }

    fn opening_deadline(opening: &HostOpening, config: &SessionConfig) -> Instant {
        match opening {
            HostOpening::Confirming { since } => *since + config.pending_timeout.get(),
            HostOpening::Challenged(c) => {
                let expires = c.since + config.pending_timeout.get();
                c.delayed
                    .as_ref()
                    .map_or(expires, |(at, _)| expires.min(*at))
            }
        }
    }

    fn tick_opening(&mut self, core: &mut Core<Self>, now: Instant) {
        let config = core.config;
        match &mut core.phase {
            Phase::Opening(HostOpening::Confirming { since }) => {
                if now >= *since + config.pending_timeout.get() {
                    core.refuse(now, bye::Reason::UserDidNotAccept);
                }
            }
            Phase::Opening(HostOpening::Challenged(c)) => {
                if let Some((at, _)) = &c.delayed
                    && now >= *at
                    && let Some((_, command)) = c.delayed.take()
                {
                    core.out.push(command);
                }
                if now >= c.since + config.pending_timeout.get() {
                    core.phase = Phase::Idle;
                    core.remote = None;
                }
            }
            _ => {}
        }
    }

    fn on_invitation(
        &mut self,
        core: &mut Core<Self>,
        now: Instant,
        _header: Header,
        invitation: Invitation,
    ) {
        let local = core.local;
        match &core.phase {
            // A peer the Host already admitted asks again: it missed the reply.
            Phase::Established | Phase::Resetting(_) => {
                return core.out.push(Command::InvitationReplyAccepted(local));
            }
            Phase::Opening(HostOpening::Confirming { .. }) => {
                return core.out.push(Command::InvitationReplyPending(local));
            }
            Phase::Opening(HostOpening::Challenged(c)) => {
                let again = c.challenge.first().command(c.nonce, local);
                return core.out.push(again);
            }
            Phase::Closing { .. } => return,
            Phase::Idle => {}
        }
        if self.capacity == Capacity::Full {
            return core.refuse(now, bye::Reason::TooManyOpenedSessions);
        }
        core.remote = Some(invitation.identity);
        match &*self.admission {
            Admission::Open => self.admit(core, now),
            Admission::Invitation => {
                core.out.push(Command::InvitationReplyPending(local));
                core.phase = Phase::Opening(HostOpening::Confirming { since: now });
                core.events.push(Event::Invitation {
                    peer: core.peer,
                    remote: invitation.identity,
                });
            }
            Admission::SharedSecret(secret) => {
                let challenge = Challenge::SharedSecret(Arc::clone(secret));
                self.challenge(core, now, &invitation, challenge);
            }
            Admission::Users(users) => {
                let challenge = Challenge::Users(Arc::clone(users));
                self.challenge(core, now, &invitation, challenge);
            }
        }
    }

    fn on_auth(
        &mut self,
        core: &mut Core<Self>,
        logins: &mut LoginGuard,
        now: Instant,
        header: Header,
        digest: &Digest,
    ) {
        self.authenticate(core, logins, now, header, AuthInvitation::WithAuth(digest));
    }

    fn on_user_auth(
        &mut self,
        core: &mut Core<Self>,
        logins: &mut LoginGuard,
        now: Instant,
        header: Header,
        auth: &UserAuthentication,
    ) {
        self.authenticate(
            core,
            logins,
            now,
            header,
            AuthInvitation::WithUserAuth(auth),
        );
    }
}
