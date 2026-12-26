//! The Client role: it invites a Host and answers what the Host replies.

use alloc::boxed::Box;
use core::net::SocketAddr;
use tutti_ump::Instant;

use tutti_ump::reserved::MaybeReserved;

use super::{Core, Phase, Repeat, Role, Session};
use crate::authentication::{self, Credentials, SecretState, UserState};
use crate::{
    AuthChallenge, Command, EndpointIdentity, Header, Invitation, SessionConfig, UserAuthChallenge,
    UserAuthentication, bye, nak, session,
};

/// The states of a Client before the Session is established.
#[derive(Clone, Debug)]
pub(crate) enum ClientOpening {
    /// The Invitation, or the answer to a challenge, is repeated.
    Inviting(Repeat),
    /// A Host said Pending: the Client waits until `until` for the reply, and goes on repeating
    /// its Invitation, since the Host sends a lost reply again only when asked again (M2-124
    /// section 6.6).
    AwaitingAcceptance { until: Instant, repeat: Repeat },
}

/// What a Client holds that a Host does not: the secrets it answers with.
#[derive(Debug)]
pub(crate) struct ClientRole {
    credentials: Credentials,
}

impl Session<ClientRole> {
    pub(crate) fn client(
        credentials: Credentials,
        config: SessionConfig,
        local: EndpointIdentity,
        peer: SocketAddr,
        now: Instant,
    ) -> Self {
        Self::new(ClientRole { credentials }, config, local, peer, now)
    }

    /// The Client's first move: the Invitation.
    pub(crate) fn invite(&mut self, now: Instant) {
        let (core, role) = (&mut self.core, &self.role);
        if !matches!(core.phase, Phase::Idle) {
            return;
        }
        let invitation = Command::Invitation(Invitation {
            capabilities: role.credentials.capabilities(),
            identity: core.local,
        });
        core.last_heard = now;
        let repeat = core.start_repeat(now, invitation);
        core.phase = Phase::Opening(ClientOpening::Inviting(repeat));
    }
}

impl ClientRole {
    /// The credentials, while the Invitation is out and unanswered. A challenge
    /// is expected only then (M2-124 sections 6.7 and 6.8), and only for a
    /// method the Invitation advertised, which is the method these credentials
    /// hold.
    fn inviting_credentials(&self, core: &Core<Self>) -> Option<&Credentials> {
        matches!(core.phase, Phase::Opening(_)).then_some(&self.credentials)
    }
}

impl Role for ClientRole {
    type Opening = ClientOpening;
    type Shared = ();

    fn opening_state(_: &ClientOpening) -> session::State {
        session::State::PendingInvitation
    }

    fn opening_deadline(opening: &ClientOpening, config: &SessionConfig) -> Instant {
        match opening {
            ClientOpening::Inviting(r) => r.deadline(config),
            ClientOpening::AwaitingAcceptance { until, repeat } => repeat.next.min(*until),
        }
    }

    fn tick_opening(&mut self, core: &mut Core<Self>, now: Instant) {
        let config = core.config;
        match &mut core.phase {
            Phase::Opening(ClientOpening::Inviting(r)) => {
                if now >= r.started + config.repeat_timeout.get() {
                    return core.close(now, bye::Reason::InvitationCanceled);
                }
                r.repeat_due(now, &config, &mut core.out);
            }
            Phase::Opening(ClientOpening::AwaitingAcceptance { until, repeat }) => {
                if now >= *until {
                    return core.close(now, bye::Reason::InvitationCanceled);
                }
                repeat.repeat_due(now, &config, &mut core.out);
            }
            _ => {}
        }
    }

    fn on_accepted(
        &mut self,
        core: &mut Core<Self>,
        now: Instant,
        _header: Header,
        identity: EndpointIdentity,
    ) {
        match core.phase {
            Phase::Opening(_) => {
                core.remote = Some(identity);
                core.establish(now);
            }
            Phase::Established | Phase::Resetting(_) => {}
            Phase::Idle | Phase::Closing { .. } => {
                core.refuse(now, bye::Reason::NoPendingSession);
            }
        }
    }

    fn on_pending(
        &mut self,
        core: &mut Core<Self>,
        now: Instant,
        _header: Header,
        identity: EndpointIdentity,
    ) {
        match &core.phase {
            Phase::Opening(opening) => {
                // The wait counts from the first Pending: the repeats draw more of them.
                if let ClientOpening::Inviting(repeat) = opening {
                    let mut repeat = repeat.clone();
                    repeat.next = now + core.config.repeat_delay.get();
                    core.phase = Phase::Opening(ClientOpening::AwaitingAcceptance {
                        until: now + core.config.pending_timeout.get(),
                        repeat,
                    });
                }
                core.remote = Some(identity);
            }
            Phase::Established | Phase::Resetting(_) => {}
            Phase::Idle | Phase::Closing { .. } => {
                core.refuse(now, bye::Reason::NoPendingSession);
            }
        }
    }

    fn on_challenge(
        &mut self,
        core: &mut Core<Self>,
        now: Instant,
        header: Header,
        challenge: &AuthChallenge,
    ) {
        let digest = self
            .inviting_credentials(core)
            .and_then(|credentials| credentials.secret.as_ref())
            .map(|secret| challenge.nonce.secret_digest(secret.as_str()));
        let Some(digest) = digest else {
            return core.nak(nak::Reason::CommandNotExpected, header);
        };
        if challenge.state == MaybeReserved::Value(SecretState::DigestNotCorrect) {
            return core.authentication_failed(
                now,
                authentication::State::Secret(SecretState::DigestNotCorrect),
            );
        }
        core.remote = Some(challenge.identity);
        let repeat = core.start_repeat(now, Command::InvitationWithAuthentication(digest));
        core.phase = Phase::Opening(ClientOpening::Inviting(repeat));
    }

    fn on_user_challenge(
        &mut self,
        core: &mut Core<Self>,
        now: Instant,
        header: Header,
        challenge: &UserAuthChallenge,
    ) {
        let invitation = self
            .inviting_credentials(core)
            .and_then(|credentials| credentials.user.as_ref())
            .map(|(username, password)| {
                Box::new(UserAuthentication {
                    digest: challenge.nonce.user_digest(username, password.as_str()),
                    username: *username,
                })
            });
        let Some(invitation) = invitation else {
            return core.nak(nak::Reason::CommandNotExpected, header);
        };
        // A state the table reserves still carries a challenge to answer.
        match challenge.state {
            MaybeReserved::Value(
                state @ (UserState::DigestNotCorrect | UserState::UsernameNotFound),
            ) => {
                return core.authentication_failed(now, authentication::State::User(state));
            }
            MaybeReserved::Value(UserState::FirstAuthenticationRequest)
            | MaybeReserved::Reserved(_) => {}
        }
        core.remote = Some(challenge.identity);
        let repeat = core.start_repeat(now, Command::InvitationWithUserAuthentication(invitation));
        core.phase = Phase::Opening(ClientOpening::Inviting(repeat));
    }
}
