//! A Client and a Host over a simulated network: Session establishment and
//! authentication, data transfer with loss, keep-alive, reset and Bye.

use std::num::{NonZeroU8, NonZeroU16};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;
use tutti_midi_testing::millis;
use tutti_ump::Instant;
use tutti_ump::reserved::MaybeReserved;
use tutti_units::Losses;

use crate::authentication::{
    Admission, Credentials, CryptoNonce, CryptoNonceError, Digest, SecretState, UserState, Username,
};
use crate::config::{
    AuthFailureDelay, AuthThrottle, EventCapacity, PingInterval, PingTimeout,
    RetransmitRequestDelay,
};
use crate::invitation::Capabilities;
use crate::session::{EndedBy, SendError};
use crate::tests::sim::{
    Delivery, Direction, NonceFn, Sim, client_addr, fixed_nonce, host_addr, host_config,
    host_config_admitting, host_with_fixed_nonce, identity, max_queued_events, note_on,
    session_config, session_config_with,
};
use crate::udp_payload::{CommandCode, Commands, SequenceNumber, UdpPayloadBuilder};
use crate::ump_data::{
    Fec, IdleInterval, RetransmitBuffer, RetransmitErrorReason, RetransmitRequestLimit, UmpData,
};
use crate::{
    AuthChallenge, Bye, Client, Command, Event, Host, HostConfig, Invitation, Nak, PingId,
    RetransmitError, RetransmitRequest, SessionConfig, UserAuthChallenge, UserAuthentication,
    authentication, bye, nak, session,
};

fn udp_packet(command: &Command) -> Vec<u8> {
    let mut b = UdpPayloadBuilder::new();
    b.push(command);
    b.finish()
}

fn host_with(admission: Admission) -> HostConfig {
    host_config_admitting(identity("Studio", "HOST-1"), admission)
}

fn established() -> Sim {
    let mut sim = Sim::open();
    sim.connect();
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    sim.client_events.clear();
    sim.host_events.clear();
    sim.log.clear();
    sim
}

fn data_commands(sim: &Sim, dir: Direction) -> Vec<UmpData> {
    sim.commands(dir)
        .into_iter()
        .filter_map(|c| match c {
            Command::UmpData(d) => Some(d),
            _ => None,
        })
        .collect()
}

// ---- Establishing a Session ----

/// Spec: m2-124/6.4#1, m2-124/6.5#1, m2-124/6.5#5, m2-124/6.5#8, m2-124/6.4#6, m2-124/4.1#2
#[test]
fn an_invitation_to_an_open_host_establishes_both_ends_and_each_learns_the_other() {
    let mut sim = Sim::open();
    sim.connect();
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    assert_eq!(
        sim.host.state(client_addr()),
        session::State::EstablishedSession
    );
    assert_eq!(
        sim.client_events,
        vec![Event::Established {
            peer: host_addr(),
            remote: identity("Studio", "HOST-1")
        }]
    );
    assert_eq!(
        sim.host_events,
        vec![Event::Established {
            peer: client_addr(),
            remote: identity("Laptop", "CLIENT-1")
        }]
    );
}

/// Spec: m2-124/6.6#1, m2-124/6.6#2, m2-124/6.4#6
#[test]
fn a_pending_reply_waits_for_the_application_then_accepts() {
    let mut sim = Sim::new(
        host_with(Admission::Invitation),
        Credentials::default(),
        session_config(),
    );
    sim.connect();
    assert_eq!(sim.client.state(), session::State::PendingInvitation);
    assert!(matches!(sim.host_events[..], [Event::Invitation { .. }]));
    sim.host.accept(sim.now, client_addr());
    sim.flush();
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    assert_eq!(
        sim.host.state(client_addr()),
        session::State::EstablishedSession
    );
}

/// The Host sends Accepted once. If it is lost, the Client's next repeat of its Invitation,
/// which goes on through the Pending replies, draws it again.
/// Spec: m2-124/6.2#1
#[test]
fn a_client_told_pending_repeats_its_invitation_until_accepted() {
    let mut sim = Sim::new(
        host_with(Admission::Invitation),
        Credentials::default(),
        session_config(),
    );
    sim.connect();
    // Past the 5 s an unanswered Invitation is repeated for: one repeat every 500 ms.
    sim.advance(millis(6_000));
    assert_eq!(count_sent(&sim, CommandCode::Invitation), 13);
    assert_eq!(sim.client.state(), session::State::PendingInvitation);

    sim.set_delivery(|dir, _| match dir {
        Direction::HostToClient => Delivery::Drop,
        Direction::ClientToHost => Delivery::Deliver,
    });
    sim.host.accept(sim.now, client_addr());
    sim.flush();
    assert_eq!(sim.client.state(), session::State::PendingInvitation);
    sim.set_delivery(|_, _| Delivery::Deliver);
    sim.advance(millis(500));
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
}

/// The Pending replies the repeats draw do not restart the Client's wait: it gives up after the
/// pending timeout from the first.
/// Spec: m2-124/6.2#1
#[test]
fn repeated_pending_replies_do_not_extend_the_wait() {
    let mut sim = Sim::new(
        host_with(Admission::Invitation),
        Credentials::default(),
        session_config(),
    );
    sim.connect();
    // The Host's own wait is as long, so its reply is lost and only the Client's Bye tells.
    sim.advance(millis(59_900));
    assert_eq!(sim.client.state(), session::State::PendingInvitation);
    sim.set_delivery(|dir, _| match dir {
        Direction::HostToClient => Delivery::Drop,
        Direction::ClientToHost => Delivery::Deliver,
    });
    sim.advance(millis(100));
    assert!(
        sim.commands(Direction::ClientToHost)
            .contains(&Command::Bye(Box::new(Bye::new(
                bye::Reason::InvitationCanceled
            ))))
    );
}

/// Spec: m2-124/6.4#6
#[test]
fn a_declined_invitation_ends_with_the_user_declined_reason() {
    let mut sim = Sim::new(
        host_with(Admission::Invitation),
        Credentials::default(),
        session_config(),
    );
    sim.connect();
    sim.host.reject(sim.now, client_addr());
    sim.flush();
    assert!(sim.client_events.contains(&Event::Closed {
        peer: host_addr(),
        ended_by: EndedBy::Remote,
        reason: MaybeReserved::Value(bye::Reason::UserDidNotAccept)
    }));
    assert_eq!(sim.client.state(), session::State::Idle);
    assert_eq!(sim.host.state(client_addr()), session::State::Idle);
}

/// Spec: m2-124/6.4#3, m2-124/6.2
#[test]
fn a_lost_invitation_is_repeated_and_the_lost_reply_is_answered_again() {
    let mut sim = Sim::open();
    let mut dropped = 0;
    sim.set_delivery(move |dir, _| {
        if dir == Direction::HostToClient && dropped < 1 {
            dropped += 1;
            Delivery::Drop
        } else {
            Delivery::Deliver
        }
    });
    sim.connect();
    assert_eq!(sim.client.state(), session::State::PendingInvitation);
    // §6.2: no repeat before 300 ms, the shortest recommended delay.
    let invitations = |sim: &Sim| {
        sim.commands(Direction::ClientToHost)
            .iter()
            .filter(|c| matches!(c, Command::Invitation(_)))
            .count()
    };
    sim.advance(millis(299));
    assert_eq!(invitations(&sim), 1);
    sim.advance(millis(201));
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    assert_eq!(invitations(&sim), 2);
}

/// Spec: m2-124/6.4#4, m2-124/6.4#5, m2-124/6.2#3
#[test]
fn an_unanswered_invitation_is_cancelled_with_a_bye_after_the_timeout() {
    let mut sim = Sim::open();
    sim.set_delivery(|_, _| Delivery::Drop);
    sim.connect();
    sim.advance(Duration::from_secs(5));
    let sent = sim.commands(Direction::ClientToHost);
    assert!(
        sent.iter()
            .filter(|c| matches!(c, Command::Invitation(_)))
            .count()
            >= 5
    );
    assert!(sent.contains(&Command::Bye(Box::new(Bye::new(
        bye::Reason::InvitationCanceled
    )))));
    sim.advance(Duration::from_secs(6));
    assert_eq!(sim.client.state(), session::State::Idle);
    assert!(sim.client_events.contains(&Event::Closed {
        peer: host_addr(),
        ended_by: EndedBy::Local,
        reason: MaybeReserved::Value(bye::Reason::InvitationCanceled)
    }));
}

/// A Client that gives up its pending Invitation says so whatever reason it was closed with, and an
/// established one gives the reason.
///
/// Spec: m2-124/6.4#5
#[test]
fn closing_a_pending_invitation_cancels_it() {
    let bye = |sim: &Sim| {
        sim.commands(Direction::ClientToHost)
            .iter()
            .find_map(|command| match command {
                Command::Bye(bye) => Some(bye.reason),
                _ => None,
            })
    };
    let mut pending = Sim::open();
    pending.set_delivery(|_, _| Delivery::Drop);
    pending.connect();
    pending.client.close(pending.now, bye::Reason::PowerDown);
    pending.flush();
    assert_eq!(
        bye(&pending),
        Some(MaybeReserved::Value(bye::Reason::InvitationCanceled))
    );

    let mut established = established();
    established
        .client
        .close(established.now, bye::Reason::PowerDown);
    established.flush();
    assert_eq!(
        bye(&established),
        Some(MaybeReserved::Value(bye::Reason::PowerDown))
    );
}

/// Spec: m2-124/6.4#8
#[test]
fn a_repeated_invitation_in_an_established_session_is_accepted_again() {
    let mut sim = established();
    let again = udp_packet(&Command::Invitation(Invitation {
        capabilities: Capabilities::empty(),
        identity: identity("Laptop", "CLIENT-1"),
    }));
    sim.host.on_udp_packet(client_addr(), &again, sim.now);
    sim.flush();
    assert!(matches!(
        sim.commands(Direction::HostToClient)[..],
        [Command::InvitationReplyAccepted(_)]
    ));
    assert_eq!(
        sim.host.state(client_addr()),
        session::State::EstablishedSession
    );
}

/// Spec: m2-124/6.4#17
#[test]
fn a_malformed_invitation_is_a_protocol_error_bye() {
    let mut sim = Sim::open();
    // Name only: no Product Instance Id.
    let mut bytes = b"MIDI".to_vec();
    bytes.extend_from_slice(&[0x01, 0x01, 0x01, 0x00, b'a', 0, 0, 0]);
    sim.host.on_udp_packet(client_addr(), &bytes, sim.now);
    sim.flush();
    assert_eq!(
        sim.commands(Direction::HostToClient),
        vec![Command::Bye(Box::new(Bye::new(bye::Reason::ProtocolError)))]
    );
}

/// Spec: m2-124/8#4
#[test]
fn a_host_at_its_limit_turns_a_newcomer_away_with_too_many_sessions() {
    let mut config = host_with(Admission::Open);
    config = config.max_sessions(std::num::NonZeroUsize::MIN);
    let mut sim = Sim::new(config, Credentials::default(), session_config());
    sim.connect();
    let other = "10.0.0.3:6000".parse().unwrap();
    let invitation = udp_packet(&Command::Invitation(Invitation {
        capabilities: Capabilities::empty(),
        identity: identity("Other", "OTHER-1"),
    }));
    sim.host.on_udp_packet(other, &invitation, sim.now);
    let reply = sim.host.next_transmit().unwrap();
    assert_eq!(reply.destination, other);
    let commands: Vec<_> = Commands::new(&reply.udp_packet)
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        commands,
        vec![Command::Bye(Box::new(Bye::new(
            bye::Reason::TooManyOpenedSessions
        )))]
    );
    assert_eq!(
        sim.host.state(client_addr()),
        session::State::EstablishedSession
    );
}

/// Spec: m2-124/6.5#4
#[test]
fn an_accepted_reply_with_no_invitation_gets_a_bye_for_no_pending_invitation() {
    let mut sim = Sim::open();
    let accepted = udp_packet(&Command::InvitationReplyAccepted(identity(
        "Studio", "HOST-1",
    )));
    sim.client.on_udp_packet(host_addr(), &accepted, sim.now);
    sim.flush();
    assert_eq!(
        sim.commands(Direction::ClientToHost),
        vec![Command::Bye(Box::new(Bye::new(
            bye::Reason::NoPendingSession
        )))]
    );
}

/// Spec: m2-124/6.4#9, m2-124/6.15#1
#[test]
fn a_client_naks_an_invitation_as_not_expected() {
    let mut sim = Sim::open();
    let invitation = Command::Invitation(Invitation {
        capabilities: Capabilities::empty(),
        identity: identity("X", "Y"),
    });
    sim.client
        .on_udp_packet(host_addr(), &udp_packet(&invitation), sim.now);
    sim.flush();
    let [Command::Nak(nak)] = &sim.commands(Direction::ClientToHost)[..] else {
        panic!("expected a NAK")
    };
    assert_eq!(
        nak.reason,
        MaybeReserved::Value(nak::Reason::CommandNotExpected)
    );
    assert_eq!(nak.refused, invitation.header());
    // §6.15: text only adds to the reason; the Session's own NAKs carry none.
    assert_eq!(nak.text, crate::NakText::default());
}

// ---- Authentication ----

fn secret_sim(client_secret: &str) -> Sim {
    Sim::new(
        host_with(Admission::SharedSecret("5483".into())),
        Credentials::default().secret(client_secret),
        session_config(),
    )
}

/// Spec: m2-124/6.7#1, m2-124/6.7#3, m2-124/6.7#4, m2-124/6.7#12, m2-124/6.9#1, m2-124/6.9#3, m2-124/6.4#6,
/// m2-124/6.4#10
#[test]
fn the_right_shared_secret_establishes_the_session() {
    let mut sim = secret_sim("5483");
    sim.connect();
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    let to_client = sim.commands(Direction::HostToClient);
    assert!(matches!(
        to_client[0],
        Command::InvitationReplyAuthenticationRequired(ref c) if c.state == MaybeReserved::Value(SecretState::FirstAuthenticationRequest) && c.nonce == fixed_nonce()
    ));
    let to_host = sim.commands(Direction::ClientToHost);
    assert!(to_host.contains(&Command::InvitationWithAuthentication(
        fixed_nonce().secret_digest("5483")
    )));
}

/// Spec: m2-124/6.7#7, m2-124/6.7#8, m2-124/6.7#13, m2-124/6.9#4
#[test]
fn a_wrong_secret_is_answered_after_a_delay_and_the_client_gives_up() {
    let mut sim = secret_sim("0000");
    sim.connect();
    let challenges = |sim: &Sim| {
        sim.commands(Direction::HostToClient)
            .into_iter()
            .filter(|c| matches!(c, Command::InvitationReplyAuthenticationRequired(_)))
            .count()
    };
    assert_eq!(challenges(&sim), 1);
    sim.advance(millis(50));
    assert_eq!(
        challenges(&sim),
        1,
        "the reply to a wrong digest is kept back"
    );
    sim.advance(millis(60));
    assert_eq!(challenges(&sim), 2);
    assert!(
        sim.commands(Direction::HostToClient)
            .iter()
            .any(|c| matches!(
                c,
                Command::InvitationReplyAuthenticationRequired(c) if c.state == MaybeReserved::Value(SecretState::DigestNotCorrect)
            ))
    );
    assert!(sim.client_events.contains(&Event::AuthenticationFailed {
        peer: host_addr(),
        state: authentication::State::Secret(SecretState::DigestNotCorrect)
    }));
    assert!(
        sim.commands(Direction::ClientToHost)
            .contains(&Command::Bye(Box::new(Bye::new(
                bye::Reason::InvitationCanceled
            ))))
    );
    assert_eq!(sim.host.state(client_addr()), session::State::Idle);
}

/// Spec: m2-124/6.7#8
#[test]
fn the_delay_after_each_failed_digest_doubles() {
    let mut sim = secret_sim("5483");
    let guesser = "10.0.0.9:7000".parse().unwrap();
    let invitation = udp_packet(&Command::Invitation(Invitation {
        capabilities: Capabilities::AUTHENTICATION,
        identity: identity("Guess", "G-1"),
    }));
    let wrong = udp_packet(&Command::InvitationWithAuthentication(Digest::new([0; 32])));
    let drain = |sim: &mut Sim| {
        let mut n = 0;
        while sim.host.next_transmit().is_some() {
            n += 1;
        }
        n
    };
    let start = sim.now;
    sim.host.on_udp_packet(guesser, &invitation, start);
    assert_eq!(drain(&mut sim), 1, "the challenge");
    // First failure: 100 ms.
    sim.host.on_udp_packet(guesser, &wrong, start);
    sim.host.on_timeout(start + millis(99));
    assert_eq!(drain(&mut sim), 0);
    sim.host.on_timeout(start + millis(100));
    assert_eq!(drain(&mut sim), 1);
    // Second failure: 200 ms.
    let second = start + millis(100);
    sim.host.on_udp_packet(guesser, &wrong, second);
    sim.host.on_timeout(second + millis(199));
    assert_eq!(drain(&mut sim), 0);
    sim.host.on_timeout(second + millis(200));
    assert_eq!(drain(&mut sim), 1);
}

/// Spec: m2-124/6.7#13
#[test]
fn five_failed_digests_end_the_invitation_with_authentication_failed() {
    let mut sim = Sim::new(
        host_with(Admission::SharedSecret("5483".into())),
        Credentials::default().secret("5483"),
        session_config(),
    );
    // A guesser invites, and answers every challenge with a wrong digest.
    let guesser = "10.0.0.9:7000".parse().unwrap();
    let invitation = udp_packet(&Command::Invitation(Invitation {
        capabilities: Capabilities::AUTHENTICATION,
        identity: identity("Guess", "G-1"),
    }));
    let wrong = udp_packet(&Command::InvitationWithAuthentication(Digest::new([0; 32])));
    sim.host.on_udp_packet(guesser, &invitation, sim.now);
    // Each guess follows the delay of the one before: 100, 200, 400 and 800 ms.
    let mut at = sim.now;
    for delay in [100, 200, 400, 800, 0] {
        sim.host.on_udp_packet(guesser, &wrong, at);
        at += millis(delay);
        sim.host.on_timeout(at);
    }
    let mut saw_bye = false;
    while let Some(t) = sim.host.next_transmit() {
        for c in Commands::new(&t.udp_packet).unwrap().map(Result::unwrap) {
            saw_bye |= c == Command::Bye(Box::new(Bye::new(bye::Reason::AuthenticationFailed)));
        }
    }
    assert!(saw_bye);
}

/// The failures that end an Invitation and the first delay are the application's
/// to choose, and the delay doubles from the one chosen.
/// Spec: m2-124/6.7#13
#[test]
fn the_throttle_the_application_chose_sets_the_delay_and_the_failures_that_end_the_invitation() {
    let mut config = host_with(Admission::SharedSecret("5483".into()));
    config = config.auth_throttle(AuthThrottle::new(
        NonZeroU8::new(2).unwrap(),
        AuthFailureDelay::new(millis(30)).unwrap(),
    ));
    let mut sim = Sim::new(
        config,
        Credentials::default().secret("5483"),
        session_config(),
    );
    let guesser = "10.0.0.9:7000".parse().unwrap();
    let invitation = udp_packet(&Command::Invitation(Invitation {
        capabilities: Capabilities::AUTHENTICATION,
        identity: identity("Guess", "G-1"),
    }));
    let wrong = udp_packet(&Command::InvitationWithAuthentication(Digest::new([0; 32])));
    let sent = |sim: &mut Sim| {
        let mut commands = Vec::new();
        while let Some(t) = sim.host.next_transmit() {
            commands.extend(Commands::new(&t.udp_packet).unwrap().map(Result::unwrap));
        }
        commands
    };
    let start = sim.now;
    sim.host.on_udp_packet(guesser, &invitation, start);
    assert_eq!(sent(&mut sim).len(), 1, "the challenge");
    sim.host.on_udp_packet(guesser, &wrong, start);
    sim.host.on_timeout(start + millis(29));
    assert!(sent(&mut sim).is_empty(), "the first failure waits 30 ms");
    sim.host.on_timeout(start + millis(30));
    assert_eq!(sent(&mut sim).len(), 1, "the challenge again");
    sim.host.on_udp_packet(guesser, &wrong, start + millis(30));
    assert_eq!(
        sent(&mut sim),
        [Command::Bye(Box::new(Bye::new(
            bye::Reason::AuthenticationFailed
        )))],
        "the second failure ends the Invitation"
    );
}

/// A Host that needs a method the Invitation did not flag sends no challenge
/// of any kind: its one reply is the Bye.
/// Spec: m2-124/6.4#13, m2-124/6.7#2, m2-124/6.8#2
#[test]
fn a_client_with_no_matching_credentials_is_told_there_is_no_matching_method() {
    let users =
        || Admission::Users(vec![(Username::new("Rosa").unwrap(), "RPBqBno".into())].into());
    let cases = [
        (
            Admission::SharedSecret("5483".into()),
            Credentials::default(),
        ),
        (
            Admission::SharedSecret("5483".into()),
            Credentials::default().user(Username::new("Rosa").unwrap(), "RPBqBno"),
        ),
        (users(), Credentials::default()),
        (users(), Credentials::default().secret("5483")),
    ];
    for (admission, credentials) in cases {
        let mut sim = Sim::new(host_with(admission), credentials, session_config());
        sim.connect();
        assert!(sim.client_events.contains(&Event::Closed {
            peer: host_addr(),
            ended_by: EndedBy::Remote,
            reason: MaybeReserved::Value(bye::Reason::NoMatchingAuthenticationMethod)
        }));
        assert_eq!(sim.host.state(client_addr()), session::State::Idle);
        assert_eq!(
            sim.commands(Direction::HostToClient),
            vec![Command::Bye(Box::new(Bye::new(
                bye::Reason::NoMatchingAuthenticationMethod
            )))],
            "no challenge before the Bye"
        );
    }
}

static NONCE_CALLS: AtomicU8 = AtomicU8::new(0);

fn counting_nonce() -> Result<CryptoNonce, CryptoNonceError> {
    let n = NONCE_CALLS.fetch_add(1, Ordering::SeqCst);
    Ok(CryptoNonce::new([b'a' + n; 16]).unwrap())
}

fn no_nonce() -> Result<CryptoNonce, CryptoNonceError> {
    Err(CryptoNonceError)
}

// A Host that cannot get random bytes for a challenge refuses the Invitation
// that needed it, and tells its application why; it does not panic.
/// Spec: m2-124/6.7#1
#[test]
fn a_host_without_a_nonce_refuses_the_invitation_that_needs_one() {
    let mut sim = Sim::with_nonces(
        host_with(Admission::SharedSecret("5483".into())),
        Credentials::default().secret("5483"),
        session_config(),
        no_nonce,
    );
    sim.connect();
    assert!(sim.host_events.contains(&Event::CryptoNonceError {
        peer: client_addr(),
        error: CryptoNonceError,
    }));
    assert_ne!(sim.client.state(), session::State::EstablishedSession);
}

/// Spec: m2-124/6.7#5, m2-124/6.7#6
#[test]
fn a_repeated_invitation_gets_the_same_nonce_and_a_new_session_a_new_one() {
    NONCE_CALLS.store(0, Ordering::SeqCst);
    let mut sim = Sim::with_nonces(
        host_with(Admission::SharedSecret("5483".into())),
        Credentials::default().secret("5483"),
        session_config(),
        counting_nonce,
    );
    // The first challenge is lost, so the client repeats its invitation.
    let mut dropped = false;
    sim.set_delivery(move |dir, _| {
        if dir == Direction::HostToClient && !dropped {
            dropped = true;
            Delivery::Drop
        } else {
            Delivery::Deliver
        }
    });
    sim.connect();
    sim.advance(millis(500));
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    let nonces: Vec<CryptoNonce> = sim
        .commands(Direction::HostToClient)
        .into_iter()
        .filter_map(|c| match c {
            Command::InvitationReplyAuthenticationRequired(c) => Some(c.nonce),
            _ => None,
        })
        .collect();
    assert_eq!(nonces.len(), 2);
    assert_eq!(nonces[0], nonces[1]);
    assert_eq!(NONCE_CALLS.load(Ordering::SeqCst), 1);
    // A fresh invitation from the same peer after the session ends is new.
    sim.client
        .close(sim.now, bye::Reason::UserTerminatedSession);
    sim.flush();
    sim.log.clear();
    let mut again = crate::Client::new(
        identity("Laptop", "CLIENT-1"),
        Credentials::default().secret("5483"),
        session_config(),
        host_addr(),
        max_queued_events(),
        sim.now,
    );
    again.connect(sim.now);
    let t = again.next_transmit().unwrap();
    sim.host
        .on_udp_packet(client_addr(), &t.udp_packet, sim.now);
    sim.flush();
    let fresh = sim.commands(Direction::HostToClient);
    assert!(matches!(
        fresh[0],
        Command::InvitationReplyAuthenticationRequired(ref c) if c.nonce != nonces[0]
    ));
}

/// Spec: m2-124/6.9#5, m2-124/6.10#9
#[test]
fn an_invitation_with_authentication_without_a_prior_invitation_is_rejected() {
    let with_user = Command::InvitationWithUserAuthentication(Box::new(UserAuthentication {
        digest: Digest::new([0; 32]),
        username: Username::new("Rosa").unwrap(),
    }));
    let cases = [
        (
            secret_sim("5483"),
            Command::InvitationWithAuthentication(Digest::new([0; 32])),
        ),
        (users_sim("Rosa", "RPBqBno"), with_user),
    ];
    for (mut sim, command) in cases {
        sim.host
            .on_udp_packet(client_addr(), &udp_packet(&command), sim.now);
        sim.flush();
        assert_eq!(
            sim.commands(Direction::HostToClient),
            vec![Command::Bye(Box::new(Bye::new(
                bye::Reason::MissingPriorInvitation
            )))]
        );
    }
}

const GUESSER: &str = "10.0.0.9:7000";
/// The guesser's address from another port.
const GUESSER_AGAIN: &str = "10.0.0.9:7001";
const BYSTANDER: &str = "10.0.0.8:7000";

/// The replies a Host of a shared secret gives to one command from `peer` at `at`.
fn host_replies(host: &mut Host, peer: &str, command: &Command, at: Instant) -> Vec<Command> {
    host.on_udp_packet(peer.parse().unwrap(), &udp_packet(command), at);
    drain(host)
}

fn drain(host: &mut Host) -> Vec<Command> {
    let mut replies = Vec::new();
    while let Some(t) = host.next_transmit() {
        replies.extend(Commands::new(&t.udp_packet).unwrap().map(Result::unwrap));
    }
    replies
}

fn invite(host: &mut Host, peer: &str, at: Instant) {
    let invitation = Command::Invitation(Invitation {
        capabilities: Capabilities::AUTHENTICATION,
        identity: identity("Guess", "G-1"),
    });
    assert_eq!(host_replies(host, peer, &invitation, at).len(), 1);
}

fn login(secret: &str) -> Command {
    Command::InvitationWithAuthentication(fixed_nonce().secret_digest(secret))
}

fn secret_host() -> Host {
    host_with_fixed_nonce(host_with(Admission::SharedSecret("5483".into())))
}

fn accepted(replies: &[Command]) -> bool {
    matches!(replies, [Command::InvitationReplyAccepted(_)])
}

/// While the reply to a wrong digest is delayed, the right one is neither checked nor answered;
/// sent again after the delay, it is accepted. Both kinds of authentication.
/// Spec: m2-124/6.7#8, m2-124/6.8#6
#[test]
fn a_right_login_sent_during_the_delay_is_not_admitted() {
    let rosa = || Username::new("Rosa").unwrap();
    let user_login = |password: &str| {
        Command::InvitationWithUserAuthentication(Box::new(UserAuthentication {
            digest: fixed_nonce().user_digest(&rosa(), password),
            username: rosa(),
        }))
    };
    let cases = [
        (
            Admission::SharedSecret("5483".into()),
            Capabilities::AUTHENTICATION,
            login("0000"),
            login("5483"),
        ),
        (
            Admission::Users(vec![(rosa(), "RPBqBno".into())].into()),
            Capabilities::USER_AUTHENTICATION,
            user_login("nope"),
            user_login("RPBqBno"),
        ),
    ];
    for (admission, capabilities, wrong, right) in cases {
        let mut host = host_with_fixed_nonce(host_with(admission));
        let start = Instant::from_micros(0);
        let invitation = Command::Invitation(Invitation {
            capabilities,
            identity: identity("Guess", "G-1"),
        });
        assert_eq!(
            host_replies(&mut host, GUESSER, &invitation, start).len(),
            1
        );
        assert!(host_replies(&mut host, GUESSER, &wrong, start).is_empty());
        assert_eq!(host.losses(), Losses::ZERO);
        assert!(host_replies(&mut host, GUESSER, &right, start + millis(99)).is_empty());
        assert_eq!(host.losses(), Losses::refused(1), "the unchecked login");
        assert_eq!(
            host.state(GUESSER.parse().unwrap()),
            session::State::AuthenticationRequired
        );
        host.on_timeout(start + millis(100));
        drain(&mut host);
        let replies = host_replies(&mut host, GUESSER, &right, start + millis(100));
        assert!(accepted(&replies), "{replies:?}");
    }
}

/// The count goes on when the peer ends its Session, or opens one from another port: neither
/// resets the delay. Another address is checked meanwhile, and a login clears the count.
/// Spec: m2-124/6.7#8
#[test]
fn the_delay_grows_across_sessions_and_delays_no_other_address() {
    let mut host = secret_host();
    let ms = |n| Instant::from_micros(0) + millis(n);
    let bye = Command::Bye(Box::new(Bye::new(bye::Reason::InvitationCanceled)));
    invite(&mut host, GUESSER, ms(0));
    host_replies(&mut host, GUESSER, &login("0000"), ms(0));
    host_replies(&mut host, GUESSER, &bye, ms(0));
    // A new Session inside the delay is challenged, and its login is not checked.
    invite(&mut host, GUESSER_AGAIN, ms(10));
    assert!(host_replies(&mut host, GUESSER_AGAIN, &login("5483"), ms(99)).is_empty());
    // Another address is checked at once.
    invite(&mut host, BYSTANDER, ms(10));
    assert!(accepted(&host_replies(
        &mut host,
        BYSTANDER,
        &login("5483"),
        ms(20)
    )));
    // The second failure waits twice as long, though it is this Session's first.
    assert!(host_replies(&mut host, GUESSER_AGAIN, &login("0000"), ms(100)).is_empty());
    host.on_timeout(ms(299));
    assert!(drain(&mut host).is_empty());
    host.on_timeout(ms(300));
    assert_eq!(drain(&mut host).len(), 1);
    // The login that succeeds clears the count: the next failure waits 100 ms again.
    assert!(accepted(&host_replies(
        &mut host,
        GUESSER_AGAIN,
        &login("5483"),
        ms(300)
    )));
    invite(&mut host, GUESSER, ms(400));
    host_replies(&mut host, GUESSER, &login("0000"), ms(400));
    host.on_timeout(ms(500));
    assert_eq!(drain(&mut host).len(), 1);
}

fn users_sim(user: &str, password: &str) -> Sim {
    Sim::new(
        host_with(Admission::Users(
            vec![(Username::new("Rosa").unwrap(), "RPBqBno".into())].into(),
        )),
        Credentials::default().user(Username::new(user).unwrap(), password),
        session_config(),
    )
}

/// Spec: m2-124/6.8#1, m2-124/6.8#3, m2-124/6.8#4, m2-124/6.8#10, m2-124/6.10#1, m2-124/6.10#4,
/// m2-124/6.4#11, m2-124/6.10#3
#[test]
fn a_known_user_with_the_right_password_establishes_the_session() {
    let mut sim = users_sim("Rosa", "RPBqBno");
    sim.connect();
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    assert!(matches!(
        sim.commands(Direction::HostToClient)[0],
        Command::InvitationReplyUserAuthenticationRequired(ref c) if c.state == MaybeReserved::Value(UserState::FirstAuthenticationRequest)
    ));
}

/// Spec: m2-124/6.8#11, m2-124/6.10#5, m2-124/6.10#4
#[test]
fn an_unknown_user_is_told_the_user_was_not_found() {
    let mut sim = users_sim("Bob", "RPBqBno");
    sim.connect();
    sim.advance(millis(150));
    assert!(
        sim.commands(Direction::HostToClient)
            .iter()
            .any(|c| matches!(
                c,
                Command::InvitationReplyUserAuthenticationRequired(c) if c.state == MaybeReserved::Value(UserState::UsernameNotFound)
            ))
    );
    assert!(sim.client_events.contains(&Event::AuthenticationFailed {
        peer: host_addr(),
        state: authentication::State::User(UserState::UsernameNotFound)
    }));
}

/// The last failure the throttle allows ends the Invitation with the Bye Reason of its cause:
/// an unknown user is Username Not Found (0x44), a wrong password is Authentication Failed
/// (0x43). Only user authentication has the first.
/// Spec: m2-124/6.8#11, m2-124/6.7#13
#[test]
fn the_last_user_failure_ends_with_the_bye_reason_of_its_cause() {
    let cases = [
        ("Bob", bye::Reason::UsernameNotFound),
        ("Rosa", bye::Reason::AuthenticationFailed),
    ];
    for (user, reason) in cases {
        let config = host_with(Admission::Users(
            vec![(Username::new("Rosa").unwrap(), "RPBqBno".into())].into(),
        ))
        .auth_throttle(AuthThrottle::new(
            NonZeroU8::new(1).unwrap(),
            AuthFailureDelay::new(millis(30)).unwrap(),
        ));
        let mut sim = Sim::new(config, Credentials::default(), session_config());
        let guesser = "10.0.0.9:7000".parse().unwrap();
        let start = sim.now;
        let invitation = udp_packet(&Command::Invitation(Invitation {
            capabilities: Capabilities::USER_AUTHENTICATION,
            identity: identity("Guess", "G-1"),
        }));
        sim.host.on_udp_packet(guesser, &invitation, start);
        let reply = udp_packet(&Command::InvitationWithUserAuthentication(Box::new(
            UserAuthentication {
                digest: Digest::new([0; 32]),
                username: Username::new(user).unwrap(),
            },
        )));
        while sim.host.next_transmit().is_some() {}
        sim.host.on_udp_packet(guesser, &reply, start);
        let mut sent = Vec::new();
        while let Some(t) = sim.host.next_transmit() {
            sent.extend(Commands::new(&t.udp_packet).unwrap().map(Result::unwrap));
        }
        assert_eq!(sent, [Command::Bye(Box::new(Bye::new(reason)))], "{user}");
    }
}

/// Spec: m2-124/6.9#4
#[test]
fn a_wrong_password_is_told_the_digest_is_wrong() {
    let mut sim = users_sim("Rosa", "nope");
    sim.connect();
    sim.advance(millis(150));
    assert!(sim.client_events.contains(&Event::AuthenticationFailed {
        peer: host_addr(),
        state: authentication::State::User(UserState::DigestNotCorrect)
    }));
}

/// What a Client answers when a challenge reaches it: the NAKs, as a Host
/// would see them.
fn naks_from_client(sim: &Sim) -> Vec<(MaybeReserved<nak::Reason>, u32)> {
    sim.commands(Direction::ClientToHost)
        .into_iter()
        .filter_map(|c| match c {
            Command::Nak(n) => Some((n.reason, n.refused.word())),
            _ => None,
        })
        .collect()
}

fn auth_required() -> Command {
    Command::InvitationReplyAuthenticationRequired(Box::new(AuthChallenge {
        state: MaybeReserved::Value(SecretState::FirstAuthenticationRequest),
        nonce: fixed_nonce(),
        identity: identity("Studio", "HOST-1"),
    }))
}

fn user_auth_required() -> Command {
    Command::InvitationReplyUserAuthenticationRequired(Box::new(UserAuthChallenge {
        state: MaybeReserved::Value(UserState::FirstAuthenticationRequest),
        nonce: fixed_nonce(),
        identity: identity("Studio", "HOST-1"),
    }))
}

/// Spec: m2-124/6.7#10, m2-124/6.8#8
#[test]
fn a_client_that_sent_no_invitation_naks_a_challenge_as_not_expected() {
    for challenge in [auth_required(), user_auth_required()] {
        let mut sim = Sim::new(
            host_config(identity("Studio", "HOST-1")),
            Credentials::default().secret("1234"),
            session_config(),
        );
        sim.client
            .on_udp_packet(host_addr(), &udp_packet(&challenge), sim.now);
        sim.flush();
        assert_eq!(
            naks_from_client(&sim),
            vec![(
                MaybeReserved::Value(nak::Reason::CommandNotExpected),
                challenge.header().word()
            )]
        );
        assert_eq!(sim.client.state(), session::State::Idle);
    }
}

/// M2-124 sections 6.7 and 6.8: a Client that did not advertise the method in
/// its Invitation answers its challenge with NAK 0x02 (Command Not Expected).
/// Spec: m2-124/6.7#11, m2-124/6.8#9
#[test]
fn a_client_naks_a_challenge_for_a_method_its_invitation_did_not_advertise() {
    let cases = [
        // Holds a user, advertised USER: a shared-secret challenge is unexpected.
        (
            Credentials::default().user(Username::new("Rosa").unwrap(), "pw"),
            auth_required(),
        ),
        // Holds a secret, advertised SHARED_SECRET: a user challenge is unexpected.
        (Credentials::default().secret("1234"), user_auth_required()),
        // Advertised nothing: neither is expected.
        (Credentials::default(), auth_required()),
        (Credentials::default(), user_auth_required()),
    ];
    for (credentials, challenge) in cases {
        // A Host that holds the Invitation pending leaves it unanswered.
        let mut sim = Sim::new(
            host_with(Admission::Invitation),
            credentials,
            session_config(),
        );
        sim.client.connect(sim.now);
        sim.client
            .on_udp_packet(host_addr(), &udp_packet(&challenge), sim.now);
        sim.flush();
        assert_eq!(
            naks_from_client(&sim),
            vec![(
                MaybeReserved::Value(nak::Reason::CommandNotExpected),
                challenge.header().word()
            )]
        );
        assert_eq!(sim.client.state(), session::State::PendingInvitation);
        assert!(
            !sim.client_events
                .iter()
                .any(|e| matches!(e, Event::AuthenticationFailed { .. })),
            "an unexpected challenge is not a failed authentication"
        );
    }
}

/// A NAK quotes the refused command's header as it arrived, reserved bits included.
/// Spec: m2-124/5.3#6, m2-124/6.15#4
#[test]
fn a_nak_quotes_the_header_as_received() {
    let mut sim = established();
    // A Ping Reply for a Ping never sent, with its reserved data bits set.
    let mut bytes = b"MIDI".to_vec();
    bytes.extend_from_slice(&[0x21, 0x01, 0x12, 0x34, 0, 0, 0, 9]);
    sim.client.on_udp_packet(host_addr(), &bytes, sim.now);
    sim.flush();
    assert_eq!(
        naks_from_client(&sim),
        vec![(MaybeReserved::Value(nak::Reason::BadPingReply), 0x2101_1234)]
    );
}

// ---- Data transfer ----

/// Spec: m2-124/7.1#1, m2-124/6.5#2
#[test]
fn ump_arrives_once_in_order_and_sequence_numbers_start_at_zero() {
    let mut sim = established();
    let notes: Vec<_> = (60..64).map(note_on).collect();
    for n in &notes {
        sim.client.send(sim.now, &[*n]).unwrap();
        sim.flush();
    }
    assert_eq!(Sim::umps(&sim.host_events), notes);
    let first = data_commands(&sim, Direction::ClientToHost)[0].sequence();
    assert_eq!(first, SequenceNumber::ZERO);
}

/// Spec: m2-124/7.1#4, m2-124/7.2.2#1, m2-124/7.2.2#7
#[test]
fn each_udp_packet_carries_the_two_previous_commands_before_the_new_one() {
    let mut sim = established();
    for n in 60..63 {
        sim.client.send(sim.now, &[note_on(n)]).unwrap();
    }
    let mut last = None;
    while let Some(t) = sim.client.next_transmit() {
        last = Some(t);
    }
    let commands: Vec<_> = Commands::new(&last.unwrap().udp_packet)
        .unwrap()
        .map(|c| match c.unwrap() {
            Command::UmpData(d) => d.sequence().get(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        commands,
        vec![0, 1, 2],
        "older commands first, in the order sent"
    );
}

/// Spec: m2-124/7.2.2#1
#[test]
fn forward_error_correction_recovers_two_lost_udp_packets_with_no_retransmit_request() {
    let mut sim = established();
    let mut seen = 0;
    sim.set_delivery(move |dir, _| {
        if dir != Direction::ClientToHost {
            return Delivery::Deliver;
        }
        seen += 1;
        // The second and third UDP packets are lost.
        if seen == 2 || seen == 3 {
            Delivery::Drop
        } else {
            Delivery::Deliver
        }
    });
    let notes: Vec<_> = (60..64).map(note_on).collect();
    for n in &notes {
        sim.client.send(sim.now, &[*n]).unwrap();
        sim.flush();
    }
    sim.advance(millis(500));
    assert_eq!(Sim::umps(&sim.host_events), notes);
    assert!(
        !sim.commands(Direction::HostToClient)
            .iter()
            .any(|c| matches!(c, Command::RetransmitRequest(_))),
        "FEC filled the gap before any request was due"
    );
}

fn no_fec() -> SessionConfig {
    session_config().fec(None)
}

fn lossy_sim(client: SessionConfig, lost: Vec<usize>) -> Sim {
    lossy_sim_with(host_config(identity("Studio", "HOST-1")), client, lost)
}

fn lossy_sim_with(host: HostConfig, client: SessionConfig, lost: Vec<usize>) -> Sim {
    let mut sim = Sim::new(host, Credentials::default(), client);
    sim.connect();
    sim.client_events.clear();
    sim.host_events.clear();
    sim.log.clear();
    let mut seen = 0;
    sim.set_delivery(move |dir, bytes| {
        let is_data = bytes.len() > 8 && bytes[4] == 0xFF;
        if dir != Direction::ClientToHost || !is_data {
            return Delivery::Deliver;
        }
        seen += 1;
        if lost.contains(&seen) {
            Delivery::Drop
        } else {
            Delivery::Deliver
        }
    });
    sim
}

/// Spec: m2-124/7.2.3, m2-124/7.2.3#1, m2-124/7.2.3#4
#[test]
fn a_missing_command_is_requested_after_the_wait_and_retransmitted_in_order() {
    let mut sim = lossy_sim(no_fec(), vec![2]);
    let notes: Vec<_> = (60..63).map(note_on).collect();
    for n in &notes {
        sim.client.send(sim.now, &[*n]).unwrap();
        sim.flush();
    }
    // Kept, not yet delivered past the gap.
    assert_eq!(Sim::umps(&sim.host_events), vec![notes[0]]);
    // §7.2.3: the request waits, here the 10 ms of the example.
    let asked = |sim: &Sim| {
        sim.commands(Direction::HostToClient)
            .iter()
            .any(|c| matches!(c, Command::RetransmitRequest(_)))
    };
    sim.advance(millis(9));
    assert!(!asked(&sim), "no request before the delay is over");
    sim.advance(millis(1));
    assert_eq!(Sim::umps(&sim.host_events), notes);
    assert!(
        sim.commands(Direction::HostToClient)
            .contains(&Command::RetransmitRequest(RetransmitRequest {
                first: SequenceNumber::new(1),
                count: Some(NonZeroU16::MIN)
            }))
    );
    assert!(
        !sim.host_events
            .iter()
            .any(|e| matches!(e, Event::UmpDataLost { .. }))
    );
}

/// Sequence Numbers of the UMP Data Commands the client put on the wire, repeats included.
fn sent_numbers(sim: &Sim) -> Vec<u16> {
    data_commands(sim, Direction::ClientToHost)
        .iter()
        .map(|d| d.sequence().get())
        .collect()
}

/// §7.2.3: every command asked for is kept, so all are resent, in order and with no gap.
///
/// Spec: m2-124/7.2.3#7
#[test]
fn a_retransmit_request_that_can_be_answered_is_answered_without_gaps() {
    // Commands 1, 2 and 3 are lost.
    let mut sim = lossy_sim(
        no_fec().idle_interval(IdleInterval::new(millis(300)).unwrap()),
        vec![2, 3, 4],
    );
    let notes: Vec<_> = (60..65).map(note_on).collect();
    for n in &notes {
        sim.client.send(sim.now, &[*n]).unwrap();
        sim.flush();
    }
    sim.advance(millis(10));
    assert_eq!(sent_numbers(&sim), [0, 1, 2, 3, 4, 1, 2, 3]);
    assert_eq!(Sim::umps(&sim.host_events), notes);
}

/// §7.2.3 has the Error name the first missing Sequence Number and the sender go on to resend
/// the rest; §7.2.4 forbids resending the rest, and Table 31 names the first command that could
/// be resent. So the Error carries that number, and the receiver asks again from it and loses
/// only what is gone.
///
/// Spec: m2-124/7.2.3#5
#[test]
fn a_retransmit_error_names_the_first_command_still_kept_and_the_rest_are_asked_for_again() {
    // Three commands are kept, 2, 3 and 4; 1, 2 and 3 are lost on the way.
    let mut sim = lossy_sim(
        no_fec()
            .retransmit_buffer(Some(RetransmitBuffer::new(3).unwrap()))
            .idle_interval(IdleInterval::new(millis(300)).unwrap()),
        vec![2, 3, 4],
    );
    let notes: Vec<_> = (60..65).map(note_on).collect();
    for n in &notes {
        sim.client.send(sim.now, &[*n]).unwrap();
        sim.flush();
    }
    sim.advance(millis(10));
    let errors: Vec<_> = sim
        .commands(Direction::ClientToHost)
        .into_iter()
        .filter_map(|c| match c {
            Command::RetransmitError(e) => Some(e.first.get()),
            _ => None,
        })
        .collect();
    assert_eq!(errors, [2], "asked from 1, which is gone");
    sim.advance(millis(20));
    assert_eq!(sent_numbers(&sim), [0, 1, 2, 3, 4, 2, 3]);
    assert_eq!(
        Sim::umps(&sim.host_events),
        [notes[0], notes[2], notes[3], notes[4]]
    );
    assert_eq!(sim.host.losses(), Losses::lost(1));
}

/// Spec: m2-124/7.2.4#1, m2-124/7.2.4#2
#[test]
fn a_retransmit_request_the_sender_cannot_answer_reports_the_data_lost() {
    // Only the last command is kept; commands 1 and 2 are gone.
    let mut sim = lossy_sim(
        no_fec()
            .retransmit_buffer(Some(RetransmitBuffer::new(1).unwrap()))
            .idle_interval(IdleInterval::new(millis(300)).unwrap()),
        vec![2, 3],
    );
    let notes: Vec<_> = (60..64).map(note_on).collect();
    for n in &notes {
        sim.client.send(sim.now, &[*n]).unwrap();
        sim.flush();
    }
    sim.advance(millis(10));
    assert!(
        sim.commands(Direction::ClientToHost)
            .iter()
            .any(|c| matches!(
                c,
                Command::RetransmitError(e) if e.first == SequenceNumber::new(3)
            ))
    );
    // Command 3 is still kept and was asked for, but the Error answers alone.
    let sent_3 = data_commands(&sim, Direction::ClientToHost)
        .iter()
        .filter(|d| d.sequence() == SequenceNumber::new(3))
        .count();
    assert_eq!(sent_3, 1, "sent once, not resent behind the Error");
    let kinds: Vec<_> = sim
        .host_events
        .iter()
        .filter(|e| matches!(e, Event::Ump { .. } | Event::UmpDataLost { .. }))
        .cloned()
        .collect();
    assert_eq!(
        kinds,
        vec![
            Event::Ump {
                peer: client_addr(),
                packet: notes[0]
            },
            Event::UmpDataLost {
                peer: client_addr(),
                first: SequenceNumber::new(1),
                count: Losses::lost(2)
            },
            Event::Ump {
                peer: client_addr(),
                packet: notes[3]
            },
        ]
    );
    assert_eq!(
        sim.host.losses(),
        Losses::lost(2),
        "the two commands given up are counted beside their event"
    );
}

/// Spec: m2-124/7.2.3#10, m2-124/7.2.3#11
#[test]
fn a_peer_without_retransmit_naks_the_request_and_the_gap_is_given_up() {
    let mut sim = lossy_sim(no_fec().retransmit_buffer(None), vec![2]);
    let notes: Vec<_> = (60..63).map(note_on).collect();
    for n in &notes {
        sim.client.send(sim.now, &[*n]).unwrap();
        sim.flush();
    }
    sim.advance(millis(30));
    assert!(
        sim.commands(Direction::ClientToHost)
            .iter()
            .any(|c| matches!(
                c,
                Command::Nak(n) if n.reason == MaybeReserved::Value(nak::Reason::CommandNotSupported) && n.refused.code() == MaybeReserved::Value(CommandCode::RetransmitRequest)
            ))
    );
    assert!(sim.host_events.contains(&Event::UmpDataLost {
        peer: client_addr(),
        first: SequenceNumber::new(1),
        count: Losses::lost(1)
    }));
    assert_eq!(Sim::umps(&sim.host_events), vec![notes[0], notes[2]]);
    // No second request after the refusal.
    let requests = sim
        .commands(Direction::HostToClient)
        .iter()
        .filter(|c| matches!(c, Command::RetransmitRequest(_)))
        .count();
    assert_eq!(requests, 1);
}

/// The wait between requests doubles from `retransmit_request_delay`, and an hour is the
/// most any wait is, so the doubling never overflows an `Instant`.
///
/// Spec: m2-124/7.2.3#3
#[test]
fn the_wait_between_retransmit_requests_stops_doubling_at_the_timer_ceiling() {
    let hour = Duration::from_secs(60 * 60);
    let mut host = host_config(identity("Studio", "HOST-1"));
    host = host.session(
        no_fec()
            .retransmit_request_delay(RetransmitRequestDelay::new(hour).unwrap())
            .retransmit_request_limit(Some(RetransmitRequestLimit::new(u8::MAX).unwrap()))
            .ping_interval(PingInterval::new(hour).unwrap())
            .ping_timeout(PingTimeout::new(hour).unwrap()),
    );
    // Every retransmission is lost as well, so the gap stays open.
    let mut sim = lossy_sim_with(host, no_fec(), std::iter::once(2).chain(4..60).collect());
    for n in (60..63).map(note_on) {
        sim.client.send(sim.now, &[n]).unwrap();
        sim.flush();
    }
    let requests = |sim: &Sim| {
        sim.commands(Direction::HostToClient)
            .iter()
            .filter(|c| matches!(c, Command::RetransmitRequest(_)))
            .count()
    };
    assert_eq!(requests(&sim), 0, "the first wait is an hour");
    sim.advance(hour);
    assert_eq!(requests(&sim), 1);
    // The second wait would be two hours doubled; the ceiling holds it to one.
    sim.advance(hour);
    assert_eq!(requests(&sim), 2);
    sim.advance(hour);
    assert_eq!(requests(&sim), 3);
}

/// Spec: m2-124/7.2.3#3
#[test]
fn a_gap_that_is_never_filled_is_given_up_after_the_requests_are_spent() {
    // Every retransmission is lost as well.
    let mut sim = lossy_sim(no_fec(), std::iter::once(2).chain(4..60).collect());
    let notes: Vec<_> = (60..63).map(note_on).collect();
    for n in &notes {
        sim.client.send(sim.now, &[*n]).unwrap();
        sim.flush();
    }
    sim.advance(Duration::from_secs(2));
    assert!(sim.host_events.contains(&Event::UmpDataLost {
        peer: client_addr(),
        first: SequenceNumber::new(1),
        count: Losses::lost(1)
    }));
    assert_eq!(Sim::umps(&sim.host_events), vec![notes[0], notes[2]]);
}

/// Spec: m2-124/7.2.2#3
#[test]
fn duplicated_udp_packets_deliver_each_ump_once() {
    let mut sim = established();
    sim.set_delivery(|dir, _| {
        if dir == Direction::ClientToHost {
            Delivery::Twice
        } else {
            Delivery::Deliver
        }
    });
    let notes: Vec<_> = (60..64).map(note_on).collect();
    for n in &notes {
        sim.client.send(sim.now, &[*n]).unwrap();
        sim.flush();
    }
    assert_eq!(Sim::umps(&sim.host_events), notes);
}

/// Spec: m2-124/7.1#5, m2-124/7.2#1
#[test]
fn commands_arriving_out_of_order_are_delivered_in_order() {
    let mut sim = Sim::new(
        host_config(identity("Studio", "HOST-1")),
        Credentials::default(),
        no_fec(),
    );
    sim.connect();
    sim.host_events.clear();
    let notes: Vec<_> = (60..63).map(note_on).collect();
    let mut udp_packets = Vec::new();
    for n in &notes {
        sim.client.send(sim.now, &[*n]).unwrap();
        udp_packets.push(sim.client.next_transmit().unwrap());
    }
    for i in [2, 0, 1] {
        sim.host
            .on_udp_packet(client_addr(), &udp_packets[i].udp_packet, sim.now);
    }
    sim.flush();
    assert_eq!(Sim::umps(&sim.host_events), notes);
}

/// Spec: m2-124/7.1#4, m2-124/7.2.3#8
#[test]
fn sequence_numbers_wrap_through_ffff_without_losing_or_repeating_a_command() {
    let mut sim = established();
    let total = 65_540usize;
    for i in 0..total {
        sim.client
            .send(sim.now, &[note_on(u8::try_from(i % 128).unwrap())])
            .unwrap();
        sim.flush();
    }
    let umps = Sim::umps(&sim.host_events);
    assert_eq!(umps.len(), total);
    assert!(
        umps.iter()
            .enumerate()
            .all(|(i, u)| *u == note_on(u8::try_from(i % 128).unwrap()))
    );
    let (_, last) = sim.log.last().unwrap();
    let last_seq = Commands::new(last)
        .unwrap()
        .filter_map(|c| match c.unwrap() {
            Command::UmpData(d) => Some(d.sequence()),
            _ => None,
        })
        .last()
        .unwrap();
    assert_eq!(last_seq, SequenceNumber::new(3));
}

/// Spec: m2-124/5.1.1#1, m2-124/7.1#7
#[test]
fn a_burst_larger_than_one_command_is_split_and_no_udp_packet_exceeds_1400_bytes() {
    let mut sim = established();
    let packets: Vec<_> = (0..100)
        .map(|i| tutti_ump::Ump::masked([0x5000_0000 | i, 1, 2, 3]))
        .collect();
    sim.client.send(sim.now, &packets).unwrap();
    sim.flush();
    assert_eq!(Sim::umps(&sim.host_events), packets);
    assert!(sim.log.iter().all(|(_, b)| b.len() <= 1400));
    assert!(
        sim.log.len() >= 2,
        "the burst took more than one udp_packet"
    );
    assert!(
        data_commands(&sim, Direction::ClientToHost)
            .iter()
            .all(|d| d.word_count() <= 64)
    );
}

#[test]
fn sending_before_a_session_is_established_fails_with_the_state() {
    let mut sim = Sim::open();
    assert_eq!(
        sim.client.send(sim.now, &[note_on(60)]),
        Err(SendError::SessionNotEstablished {
            state: session::State::Idle
        })
    );
    assert_eq!(
        sim.host.send(sim.now, client_addr(), &[note_on(60)]),
        Err(SendError::SessionNotEstablished {
            state: session::State::Idle
        })
    );
}

/// Spec: m2-124/7.1#1, m2-124/6.5#2
#[test]
fn the_host_sends_to_the_client_too() {
    let mut sim = established();
    sim.host
        .send(sim.now, client_addr(), &[note_on(72)])
        .unwrap();
    sim.flush();
    assert_eq!(Sim::umps(&sim.client_events), vec![note_on(72)]);
}

/// An edge counts what it loses: an application that never polls events keeps
/// the first events the cap holds and the count of the rest.
#[test]
fn a_full_event_queue_keeps_what_it_holds_and_counts_the_rest() {
    // A Client whose events nobody polls: UDP packets cross by hand.
    let now = Instant::from_micros(0);
    let mut host = host_with_fixed_nonce(host_config(identity("Studio", "HOST-1")));
    let mut client = Client::new(
        identity("Laptop", "CLIENT-1"),
        Credentials::default(),
        session_config(),
        host_addr(),
        max_queued_events(),
        now,
    );
    let deliver = |host: &mut Host, client: &mut Client, now| loop {
        let mut moved = false;
        while let Some(t) = client.next_transmit() {
            moved = true;
            host.on_udp_packet(client_addr(), &t.udp_packet, now);
        }
        while let Some(t) = host.next_transmit() {
            moved = true;
            client.on_udp_packet(host_addr(), &t.udp_packet, now);
        }
        if !moved {
            break;
        }
    };
    client.connect(now);
    deliver(&mut host, &mut client, now);
    assert_eq!(client.state(), session::State::EstablishedSession);
    let batches = 300;
    let per_batch = 16;
    for batch in 0..batches {
        // The first batch is the oldest data in the queue.
        let note = if batch == 0 { 100 } else { 60 };
        host.send(now, client_addr(), &[note_on(note); 16]).unwrap();
        deliver(&mut host, &mut client, now);
    }
    // One Established event, then one per UMP delivered; the queue holds the
    // first events the cap holds.
    let total = 1 + batches * per_batch;
    assert!(total > max_queued_events().get());
    let lost = Losses::lost((total - max_queued_events().get()) as u64);
    assert_eq!(client.losses(), lost);
    // A Closed at a full queue is delivered and evicts the oldest data event.
    host.close(now, client_addr(), bye::Reason::PowerDown);
    deliver(&mut host, &mut client, now);
    assert_eq!(client.losses(), lost + Losses::evicted(1));
    let mut kept = 0;
    let mut first = None;
    let mut last = None;
    let mut oldest_notes = 0;
    while let Some(event) = client.next_event().map(|arrival| arrival.event) {
        if event
            == (Event::Ump {
                peer: host_addr(),
                packet: note_on(100),
            })
        {
            oldest_notes += 1;
        }
        first.get_or_insert_with(|| event.clone());
        last = Some(event);
        kept += 1;
    }
    assert_eq!(
        kept,
        max_queued_events().get(),
        "the queue never exceeds the cap"
    );
    assert_eq!(oldest_notes, per_batch - 1, "the oldest data event is gone");
    assert!(matches!(first, Some(Event::Established { .. })));
    assert!(matches!(
        last,
        Some(Event::Closed {
            reason: MaybeReserved::Value(bye::Reason::PowerDown),
            ..
        })
    ));
}

/// The application is told of a reset, so a full queue evicts a UMP for it.
///
/// Spec: m2-124/6.11
#[test]
fn a_session_reset_at_a_full_queue_evicts_a_ump_and_is_delivered() {
    let now = Instant::from_micros(0);
    let mut host = host_with_fixed_nonce(host_config(identity("Studio", "HOST-1")));
    let mut client = Client::new(
        identity("Laptop", "CLIENT-1"),
        Credentials::default(),
        session_config(),
        host_addr(),
        EventCapacity::new(2).unwrap(),
        now,
    );
    let deliver = |host: &mut Host, client: &mut Client| loop {
        let mut moved = false;
        while let Some(t) = client.next_transmit() {
            moved = true;
            host.on_udp_packet(client_addr(), &t.udp_packet, now);
        }
        while let Some(t) = host.next_transmit() {
            moved = true;
            client.on_udp_packet(host_addr(), &t.udp_packet, now);
        }
        if !moved {
            break;
        }
    };
    client.connect(now);
    deliver(&mut host, &mut client);
    // Established and one UMP fill the queue; a second UMP is dropped.
    host.send(now, client_addr(), &[note_on(60)]).unwrap();
    host.send(now, client_addr(), &[note_on(61)]).unwrap();
    deliver(&mut host, &mut client);
    assert_eq!(client.losses(), Losses::lost(1));
    client.session_reset(now);
    deliver(&mut host, &mut client);
    assert_eq!(client.losses(), Losses::lost(1) + Losses::evicted(1));
    let mut events = Vec::new();
    while let Some(event) = client.next_event().map(|arrival| arrival.event) {
        events.push(event);
    }
    assert!(matches!(events[0], Event::Established { .. }));
    assert_eq!(events[1], Event::SessionReset { peer: host_addr() });
    assert_eq!(events.len(), 2);
}

/// An event comes with the `now` of the call that queued it: the Established event at the Client
/// is queued by the call that fed it the Host's reply, a later UMP by the call that fed it the data.
#[test]
fn an_event_comes_with_the_time_of_the_call_that_queued_it() {
    let mut host = host_with_fixed_nonce(host_config(identity("Studio", "HOST-1")));
    let mut client = Client::new(
        identity("Laptop", "CLIENT-1"),
        Credentials::default(),
        session_config(),
        host_addr(),
        max_queued_events(),
        Instant::from_micros(0),
    );
    let deliver = |host: &mut Host, client: &mut Client, now: Instant| loop {
        let mut moved = false;
        while let Some(t) = client.next_transmit() {
            moved = true;
            host.on_udp_packet(client_addr(), &t.udp_packet, now);
        }
        while let Some(t) = host.next_transmit() {
            moved = true;
            client.on_udp_packet(host_addr(), &t.udp_packet, now);
        }
        if !moved {
            break;
        }
    };
    client.connect(Instant::from_micros(10));
    deliver(&mut host, &mut client, Instant::from_micros(20));
    host.send(Instant::from_micros(30), client_addr(), &[note_on(60)])
        .unwrap();
    deliver(&mut host, &mut client, Instant::from_micros(40));
    let first = client.next_event().unwrap();
    assert!(matches!(first.event, Event::Established { .. }));
    assert_eq!(first.queued_at, Instant::from_micros(20));
    let second = client.next_event().unwrap();
    assert!(matches!(second.event, Event::Ump { .. }));
    assert_eq!(second.queued_at, Instant::from_micros(40));
    assert!(client.next_event().is_none());
}

/// A queue full of session-life events loses its oldest to a newer one.
#[test]
fn a_queue_of_session_events_evicts_its_oldest_for_the_newest() {
    let now = Instant::from_micros(0);
    let mut host = host_with_fixed_nonce(host_config(identity("Studio", "HOST-1")));
    let mut client = Client::new(
        identity("Laptop", "CLIENT-1"),
        Credentials::default(),
        session_config(),
        host_addr(),
        max_queued_events(),
        now,
    );
    let deliver = |host: &mut Host, client: &mut Client| loop {
        let mut moved = false;
        while let Some(t) = client.next_transmit() {
            moved = true;
            host.on_udp_packet(client_addr(), &t.udp_packet, now);
        }
        while let Some(t) = host.next_transmit() {
            moved = true;
            client.on_udp_packet(host_addr(), &t.udp_packet, now);
        }
        if !moved {
            break;
        }
    };
    // Each cycle is an Established and a Closed.
    for _ in 0..max_queued_events().get() / 2 {
        client.connect(now);
        deliver(&mut host, &mut client);
        host.close(now, client_addr(), bye::Reason::UserTerminatedSession);
        deliver(&mut host, &mut client);
    }
    assert_eq!(client.state(), session::State::Idle);
    assert_eq!(client.losses(), Losses::ZERO);
    // One more session-life event: the oldest (the first Established) goes.
    client.connect(now);
    deliver(&mut host, &mut client);
    assert_eq!(client.losses(), Losses::evicted(1));
    let mut events = Vec::new();
    while let Some(event) = client.next_event().map(|arrival| arrival.event) {
        events.push(event);
    }
    assert_eq!(events.len(), max_queued_events().get());
    assert!(matches!(events[0], Event::Closed { .. }));
    assert!(matches!(
        events[max_queued_events().get() - 1],
        Event::Established { .. }
    ));
}

// ---- Idle periods ----

fn count_zero_length_commands(sim: &Sim) -> usize {
    data_commands(sim, Direction::ClientToHost)
        .iter()
        .filter(|d| d.word_count() == 0)
        .map(|d| d.sequence())
        .collect::<std::collections::HashSet<_>>()
        .len()
}

/// Spec: m2-124/7.2.1#1, m2-124/7.2.1#7
#[test]
fn an_idle_period_is_declared_with_zero_length_commands_that_use_sequence_numbers() {
    let mut sim = established();
    sim.client.send(sim.now, &[note_on(60)]).unwrap();
    sim.flush();
    assert_eq!(count_zero_length_commands(&sim), 0);
    sim.advance(millis(10));
    assert_eq!(count_zero_length_commands(&sim), 1);
    // The two FEC repeats follow at the same interval.
    sim.advance(millis(20));
    assert_eq!(count_zero_length_commands(&sim), 3);
    let mut idle: Vec<_> = data_commands(&sim, Direction::ClientToHost)
        .iter()
        .filter(|d| d.word_count() == 0)
        .map(|d| d.sequence().get())
        .collect();
    idle.sort_unstable();
    idle.dedup();
    assert_eq!(
        idle,
        [1, 2, 3],
        "each zero-length command takes the next number after the note's 0"
    );
    assert!(
        sim.host_events
            .iter()
            .all(|e| !matches!(e, Event::Ump { packet, .. } if *packet != note_on(60)))
    );
}

/// The first three Zero Length commands carry the two FEC repeats of the note; the ones past
/// them are the further packets an idle Sender may send (M2-124 §A.3 p.54).
/// Spec: m2-124/7.2.1#6, m2-124/a.3#1
#[test]
fn zero_length_commands_slow_down_and_then_stop() {
    let mut sim = established();
    sim.client.send(sim.now, &[note_on(60)]).unwrap();
    sim.flush();
    sim.advance(Duration::from_secs(10));
    let after_ten = count_zero_length_commands(&sim);
    assert!(after_ten > 3 && after_ten < 20, "{after_ten}");
    sim.advance(Duration::from_secs(10));
    assert_eq!(
        count_zero_length_commands(&sim),
        after_ten,
        "no more once the interval is long"
    );
}

/// Spec: m2-124/7.2.1#2, m2-124/7.2.1
#[test]
fn the_first_zero_length_command_comes_within_300_ms_at_the_longest_idle_interval() {
    let mut sim = Sim::new(
        host_config(identity("Studio", "HOST-1")),
        Credentials::default(),
        session_config().idle_interval(IdleInterval::new(millis(300)).unwrap()),
    );
    sim.connect();
    sim.log.clear();
    sim.client.send(sim.now, &[note_on(60)]).unwrap();
    sim.flush();
    sim.advance(millis(299));
    assert_eq!(count_zero_length_commands(&sim), 0);
    sim.advance(millis(1));
    assert_eq!(count_zero_length_commands(&sim), 1);
}

// ---- Keep-alive ----

/// Spec: m2-124/6.13#1, m2-124/6.13#2, m2-124/6.14#1
#[test]
fn quiet_peers_ping_each_other_and_keep_the_session_alive() {
    let mut sim = established();
    sim.advance(Duration::from_secs(30));
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    assert_eq!(
        sim.host.state(client_addr()),
        session::State::EstablishedSession
    );
    let pings: Vec<PingId> = sim
        .commands(Direction::ClientToHost)
        .into_iter()
        .filter_map(|c| match c {
            Command::Ping(id) => Some(id),
            _ => None,
        })
        .collect();
    assert!(pings.len() >= 5, "{pings:?}");
    let replies: Vec<PingId> = sim
        .commands(Direction::HostToClient)
        .into_iter()
        .filter_map(|c| match c {
            Command::PingReply(id) => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(
        &replies[..pings.len().min(replies.len())],
        &pings[..pings.len().min(replies.len())]
    );
}

/// Spec: m2-124/6.14#1, m2-124/6.14#4
#[test]
fn a_ping_gets_a_reply_with_the_same_id_in_any_state() {
    let mut sim = Sim::open();
    sim.host.on_udp_packet(
        client_addr(),
        &udp_packet(&Command::Ping(PingId::new(0xCAFE))),
        sim.now,
    );
    sim.flush();
    assert_eq!(
        sim.commands(Direction::HostToClient),
        vec![Command::PingReply(PingId::new(0xCAFE))]
    );
}

/// A Ping Reply leaves before the data already waiting, and before what a command ahead of its Ping
/// draws in the same UDP packet; replies keep the order of their Pings.
/// Spec: m2-124/6.14#2
#[test]
fn a_ping_reply_goes_ahead_of_every_command_waiting_to_be_sent() {
    let mut sim = established();
    sim.client.send(sim.now, &[note_on(60)]).unwrap();
    let alone = udp_packet(&Command::Ping(PingId::new(7)));
    sim.client.on_udp_packet(host_addr(), &alone, sim.now);
    // An unasked Session Reset Reply draws a Session Reset.
    let mut after_another = UdpPayloadBuilder::new();
    after_another.push(&Command::SessionResetReply);
    after_another.push(&Command::Ping(PingId::new(8)));
    sim.client
        .on_udp_packet(host_addr(), &after_another.finish(), sim.now);
    let mut sent = Vec::new();
    while let Some(t) = sim.client.next_transmit() {
        sent.push(
            Commands::new(&t.udp_packet)
                .unwrap()
                .map(Result::unwrap)
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(sent[0], [Command::PingReply(PingId::new(7))]);
    assert_eq!(sent[1], [Command::PingReply(PingId::new(8))]);
    assert!(matches!(sent[2][..], [Command::UmpData(_)]));
    assert!(sent.len() > 3, "what the other commands drew follows");
}

/// Spec: m2-124/6.14#3
#[test]
fn a_ping_reply_nobody_asked_for_gets_a_bad_ping_reply_nak() {
    let mut sim = established();
    sim.host.on_udp_packet(
        client_addr(),
        &udp_packet(&Command::PingReply(PingId::new(77))),
        sim.now,
    );
    sim.flush();
    assert!(
        sim.commands(Direction::HostToClient)
            .iter()
            .any(|c| matches!(
                c,
                Command::Nak(n) if n.reason == MaybeReserved::Value(nak::Reason::BadPingReply)
            ))
    );
}

/// Spec: m2-124/6.13#2, m2-124/6.13#3, m2-124/6.16#2
#[test]
fn a_silent_peer_ends_the_session_with_a_timeout_bye_that_is_repeated() {
    let mut sim = established();
    sim.set_delivery(|dir, _| {
        if dir == Direction::HostToClient {
            Delivery::Drop
        } else {
            Delivery::Deliver
        }
    });
    sim.advance(Duration::from_secs(20));
    let byes = sim
        .commands(Direction::ClientToHost)
        .into_iter()
        .filter(|c| *c == Command::Bye(Box::new(Bye::new(bye::Reason::Timeout))))
        .count();
    assert!(
        byes >= 2,
        "the Bye is repeated until answered or given up: {byes}"
    );
    assert!(sim.host_events.contains(&Event::Closed {
        peer: client_addr(),
        ended_by: EndedBy::Remote,
        reason: MaybeReserved::Value(bye::Reason::Timeout)
    }));
    assert!(sim.client_events.contains(&Event::Closed {
        peer: host_addr(),
        ended_by: EndedBy::Local,
        reason: MaybeReserved::Value(bye::Reason::Timeout)
    }));
    assert_eq!(sim.client.state(), session::State::Idle);
}

// ---- Bye ----

/// Spec: m2-124/6.16#3, m2-124/6.17#1, m2-124/6.17#2
#[test]
fn a_bye_is_answered_once_and_both_ends_return_to_idle() {
    let mut sim = established();
    sim.client
        .close(sim.now, bye::Reason::UserTerminatedSession);
    sim.flush();
    assert_eq!(sim.client.state(), session::State::Idle);
    assert_eq!(sim.host.state(client_addr()), session::State::Idle);
    assert!(sim.host_events.contains(&Event::Closed {
        peer: client_addr(),
        ended_by: EndedBy::Remote,
        reason: MaybeReserved::Value(bye::Reason::UserTerminatedSession)
    }));
    assert!(sim.client_events.contains(&Event::Closed {
        peer: host_addr(),
        ended_by: EndedBy::Local,
        reason: MaybeReserved::Value(bye::Reason::UserTerminatedSession)
    }));
    let replies = sim
        .commands(Direction::HostToClient)
        .iter()
        .filter(|c| **c == Command::ByeReply)
        .count();
    assert_eq!(replies, 1);
    assert_eq!(
        sim.client.send(sim.now, &[note_on(1)]),
        Err(SendError::SessionNotEstablished {
            state: session::State::Idle
        })
    );
    // The Bye Reply stopped the repeats: nothing more is sent, ever.
    sim.log.clear();
    sim.advance(Duration::from_secs(60));
    assert_eq!(sim.log, vec![]);
}

/// A UDP packet holding one Bye (reason User Terminated) whose message field is
/// `text`, padded with zero to a word.
fn raw_bye(text: &[u8]) -> Vec<u8> {
    let words = text.len().div_ceil(4);
    let mut bytes = b"MIDI".to_vec();
    bytes.extend_from_slice(&[0xF0, u8::try_from(words).unwrap(), 0x01, 0x00]);
    bytes.extend_from_slice(text);
    bytes.resize(8 + words * 4, 0);
    bytes
}

/// Table 26: a Bye's payload length is 0..255 words, so its message is up to 1020 bytes.
/// Spec: m2-124/6.16#1, m2-124/6.16#5
#[test]
fn a_bye_with_the_longest_message_the_wire_allows_ends_the_session() {
    let mut sim = established();
    sim.client
        .on_udp_packet(host_addr(), &raw_bye(&[b'x'; 1020]), sim.now);
    sim.flush();
    assert_eq!(sim.client.state(), session::State::Idle);
    assert!(sim.client_events.contains(&Event::Closed {
        peer: host_addr(),
        ended_by: EndedBy::Remote,
        reason: MaybeReserved::Value(bye::Reason::UserTerminatedSession)
    }));
    assert!(
        sim.commands(Direction::ClientToHost)
            .contains(&Command::ByeReply)
    );
}

/// The message is advisory: a Bye or NAK message that is not UTF-8 does not keep the Session open,
/// and is counted as lost.
/// Spec: m2-124/6.16#1, m2-124/6.16#5
#[test]
fn a_bye_whose_message_is_not_utf8_still_ends_the_session() {
    let mut sim = established();
    sim.client
        .on_udp_packet(host_addr(), &raw_bye(b"ok\xFF\xFEtail"), sim.now);
    sim.flush();
    assert_eq!(sim.client.state(), session::State::Idle);
    assert!(sim.client_events.contains(&Event::Closed {
        peer: host_addr(),
        ended_by: EndedBy::Remote,
        reason: MaybeReserved::Value(bye::Reason::UserTerminatedSession)
    }));
    assert!(
        sim.commands(Direction::ClientToHost)
            .contains(&Command::ByeReply)
    );
    assert_eq!(sim.client.losses(), Losses::lost(1));

    // A NAK's message is read the same way and counted the same.
    let mut sim = established();
    let nak = [
        b"MIDI".as_slice(),
        &[0x8F, 0x02, 0x03, 0x00, 0x20, 1, 0, 0],
        b"ok\xFF\xFE",
    ]
    .concat();
    sim.client.on_udp_packet(host_addr(), &nak, sim.now);
    assert_eq!(sim.client.losses(), Losses::lost(1));
}

/// A Bye whose message is whole loses nothing.
/// Spec: m2-124/6.16#5
#[test]
fn a_bye_whose_message_is_whole_is_not_counted_as_lost() {
    let mut sim = established();
    sim.client
        .on_udp_packet(host_addr(), &raw_bye(b"all of it"), sim.now);
    assert_eq!(sim.client.losses(), Losses::ZERO);
}

/// Spec: m2-124/6.16#4
#[test]
fn a_bye_from_a_peer_in_no_session_is_still_answered() {
    let mut sim = Sim::open();
    sim.host.on_udp_packet(
        client_addr(),
        &udp_packet(&Command::Bye(Box::new(Bye::new(
            bye::Reason::UserTerminatedSession,
        )))),
        sim.now,
    );
    sim.flush();
    assert_eq!(
        sim.commands(Direction::HostToClient),
        vec![Command::ByeReply]
    );
    assert_eq!(sim.host.state(client_addr()), session::State::Idle);
}

/// Spec: m2-124/6.16#1
#[test]
fn a_client_that_powers_down_ends_its_session_with_the_power_down_reason() {
    let mut sim = established();
    sim.client.close(sim.now, bye::Reason::PowerDown);
    sim.flush();
    assert!(sim.host_events.contains(&Event::Closed {
        peer: client_addr(),
        ended_by: EndedBy::Remote,
        reason: MaybeReserved::Value(bye::Reason::PowerDown)
    }));
}

/// Spec: m2-124/6.16#1
#[test]
fn a_host_that_powers_down_ends_its_session_with_the_power_down_reason() {
    let mut sim = established();
    sim.host
        .close(sim.now, client_addr(), bye::Reason::PowerDown);
    sim.flush();
    assert!(sim.client_events.contains(&Event::Closed {
        peer: host_addr(),
        ended_by: EndedBy::Remote,
        reason: MaybeReserved::Value(bye::Reason::PowerDown)
    }));
}

/// Spec: m2-124/7.1#2
#[test]
fn data_outside_a_session_gets_a_bye_for_session_not_established() {
    let mut sim = Sim::open();
    let data = Command::UmpData(UmpData::new(SequenceNumber::ZERO, [note_on(60)]).unwrap());
    sim.host
        .on_udp_packet(client_addr(), &udp_packet(&data), sim.now);
    sim.flush();
    assert_eq!(
        sim.commands(Direction::HostToClient),
        vec![Command::Bye(Box::new(Bye::new(
            bye::Reason::SessionNotEstablished
        )))]
    );
    assert!(Sim::umps(&sim.host_events).is_empty());
}

// ---- Session reset ----

/// Spec: m2-124/6.11#4, m2-124/6.11#8, m2-124/6.11#10, m2-124/6.11#11, m2-124/6.11#12, m2-124/6.12#1, m2-124/6.12#2,
/// m2-124/6.11#1
#[test]
fn a_reset_zeroes_both_sequence_numbers_and_flushes_the_buffers() {
    let mut sim = established();
    for n in 60..63 {
        sim.client.send(sim.now, &[note_on(n)]).unwrap();
        sim.flush();
    }
    sim.client.session_reset(sim.now);
    sim.flush();
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    assert!(
        sim.client_events
            .contains(&Event::SessionReset { peer: host_addr() })
    );
    assert!(sim.host_events.contains(&Event::SessionReset {
        peer: client_addr()
    }));
    sim.log.clear();
    sim.host_events.clear();
    // The Retransmit buffers are empty: each end answers a request for the
    // commands it sent before the reset with an Error and no data.
    let request = udp_packet(&Command::RetransmitRequest(RetransmitRequest {
        first: SequenceNumber::ZERO,
        count: None,
    }));
    sim.client.on_udp_packet(host_addr(), &request, sim.now);
    sim.host.on_udp_packet(client_addr(), &request, sim.now);
    sim.flush();
    for dir in [Direction::ClientToHost, Direction::HostToClient] {
        let sent = sim.commands(dir);
        assert!(
            matches!(&sent[..], [Command::RetransmitError(_)]),
            "{dir:?}: {sent:?}"
        );
    }
    sim.log.clear();
    sim.host_events.clear();
    sim.client.send(sim.now, &[note_on(100)]).unwrap();
    sim.flush();
    let sent = data_commands(&sim, Direction::ClientToHost);
    assert_eq!(
        sent.len(),
        1,
        "the flushed buffer leaves no FEC repeat to send"
    );
    assert_eq!(sent[0].sequence(), SequenceNumber::ZERO);
    assert_eq!(Sim::umps(&sim.host_events), vec![note_on(100)]);
    // The host's side restarts at 0 too, and the client takes it as the next.
    sim.client_events.clear();
    sim.host
        .send(sim.now, client_addr(), &[note_on(101)])
        .unwrap();
    sim.flush();
    let back = data_commands(&sim, Direction::HostToClient);
    assert_eq!(back.len(), 1, "the host's flushed buffer leaves no repeat");
    assert_eq!(back[0].sequence(), SequenceNumber::ZERO);
    assert_eq!(Sim::umps(&sim.client_events), vec![note_on(101)]);
}

/// Spec: m2-124/6.11#2, m2-124/6.11#3, m2-124/6.11#6
#[test]
fn no_data_is_sent_while_a_reset_is_pending_and_the_reset_is_repeated() {
    let mut sim = established();
    sim.set_delivery(|dir, _| {
        if dir == Direction::HostToClient {
            Delivery::Drop
        } else {
            Delivery::Deliver
        }
    });
    sim.client.session_reset(sim.now);
    sim.flush();
    assert_eq!(sim.client.state(), session::State::PendingSessionReset);
    assert_eq!(
        sim.client.send(sim.now, &[note_on(1)]),
        Err(SendError::SessionNotEstablished {
            state: session::State::PendingSessionReset
        })
    );
    sim.advance(millis(1200));
    let resets = sim
        .commands(Direction::ClientToHost)
        .iter()
        .filter(|c| **c == Command::SessionReset)
        .count();
    assert!(resets >= 3, "{resets}");
}

/// Spec: m2-124/6.11#5, m2-124/6.11#7
#[test]
fn an_unanswered_reset_ends_the_session_with_a_timeout_bye() {
    let mut sim = established();
    sim.set_delivery(|dir, _| {
        if dir == Direction::HostToClient {
            Delivery::Drop
        } else {
            Delivery::Deliver
        }
    });
    sim.client.session_reset(sim.now);
    sim.advance(Duration::from_secs(6));
    assert!(
        sim.commands(Direction::ClientToHost)
            .contains(&Command::Bye(Box::new(Bye::new(bye::Reason::Timeout))))
    );
}

/// Spec: m2-124/6.11#9
#[test]
fn a_reset_outside_a_session_gets_a_bye_for_session_not_established() {
    let mut sim = Sim::open();
    sim.host
        .on_udp_packet(client_addr(), &udp_packet(&Command::SessionReset), sim.now);
    sim.flush();
    assert_eq!(
        sim.commands(Direction::HostToClient),
        vec![Command::Bye(Box::new(Bye::new(
            bye::Reason::SessionNotEstablished
        )))]
    );
}

// ---- Unreadable and unknown commands ----

/// A NAK of `refused` as not supported, from the Host.
fn not_supported(sim: &mut Sim, refused: &Command) {
    let nak = Command::Nak(Box::new(Nak::new(
        nak::Reason::CommandNotSupported,
        refused.header(),
    )));
    sim.client
        .on_udp_packet(host_addr(), &udp_packet(&nak), sim.now);
    sim.flush();
}

fn count_sent(sim: &Sim, code: CommandCode) -> usize {
    sim.commands(Direction::ClientToHost)
        .iter()
        .filter(|command| command.code() == code)
        .count()
}

/// Loses every UDP packet the Client sends, so that only the test answers it.
fn lose_client_packets(sim: &mut Sim) {
    sim.set_delivery(|dir, _| match dir {
        Direction::ClientToHost => Delivery::Drop,
        Direction::HostToClient => Delivery::Deliver,
    });
}

/// A Session Reset the peer does not support is not repeated, the Session goes on past the
/// time an unanswered one would end it, and it is not asked for again.
/// Spec: m2-124/5.5#2
#[test]
fn a_session_reset_naked_as_not_supported_is_not_sent_again() {
    let mut sim = established();
    lose_client_packets(&mut sim);
    sim.client.session_reset(sim.now);
    sim.flush();
    assert_eq!(count_sent(&sim, CommandCode::SessionReset), 1);
    not_supported(&mut sim, &Command::SessionReset);
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    sim.advance(millis(5_500));
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    sim.client.session_reset(sim.now);
    sim.flush();
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    assert_eq!(count_sent(&sim, CommandCode::SessionReset), 1);
}

/// An authenticated Invitation the Host does not support is not repeated; the Client still
/// gives up with a Bye after the repeat timeout.
/// Spec: m2-124/5.5#2
#[test]
fn an_invitation_naked_as_not_supported_is_not_sent_again() {
    let mut sim = secret_sim("5483");
    // The Host's challenge arrives; the Client's answer to it is lost.
    sim.set_delivery(
        |_, bytes| match Commands::new(bytes).unwrap().next().unwrap().unwrap() {
            Command::InvitationWithAuthentication(_) => Delivery::Drop,
            _ => Delivery::Deliver,
        },
    );
    sim.connect();
    let auth = Command::InvitationWithAuthentication(fixed_nonce().secret_digest("5483"));
    not_supported(&mut sim, &auth);
    sim.advance(millis(4_900));
    assert_eq!(
        count_sent(&sim, CommandCode::InvitationWithAuthentication),
        1
    );
    assert_eq!(sim.client.state(), session::State::PendingInvitation);
    sim.advance(millis(100));
    assert!(count_sent(&sim, CommandCode::Bye) >= 1);
}

/// Ping is the exception: each NAK shows the peer is there, so the Client goes on pinging and
/// the Session stays past the 6 s ping timeout. Once the peer is silent it ends with Timeout.
/// Spec: m2-124/5.5#2
#[test]
fn a_peer_that_naks_every_ping_stays_until_it_falls_silent() {
    let mut sim = established();
    // The NAKs are all the Client hears from its peer.
    sim.set_delivery(|_, _| Delivery::Drop);
    for n in 0..10_u32 {
        sim.advance(millis(2_000));
        assert_eq!(count_sent(&sim, CommandCode::Ping), n as usize + 1);
        not_supported(&mut sim, &Command::Ping(PingId::new(n)));
    }
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    // The NAK took the Ping off the outstanding ones: a reply to it now is to no Ping.
    let late = udp_packet(&Command::PingReply(PingId::new(9)));
    sim.client.on_udp_packet(host_addr(), &late, sim.now);
    sim.flush();
    assert_eq!(count_sent(&sim, CommandCode::Nak), 1);
    sim.advance(millis(5_999));
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    sim.advance(millis(1));
    assert!(
        sim.commands(Direction::ClientToHost)
            .contains(&Command::Bye(Box::new(Bye::new(bye::Reason::Timeout))))
    );
}

/// Spec: m2-124/5.5#2
#[test]
fn ump_data_naked_as_not_supported_is_not_sent_again() {
    let mut sim = established();
    lose_client_packets(&mut sim);
    sim.client.send(sim.now, &[note_on(60)]).unwrap();
    sim.flush();
    let data = data_commands(&sim, Direction::ClientToHost);
    not_supported(&mut sim, &Command::UmpData(data[0].clone()));
    let sent = count_sent(&sim, CommandCode::UmpData);
    assert_eq!(
        sim.client.send(sim.now, &[note_on(61)]),
        Err(SendError::NotSupportedByPeer)
    );
    // Nor the empty commands that declare the sender idle.
    sim.advance(millis(400));
    assert_eq!(count_sent(&sim, CommandCode::UmpData), sent);
}

/// Spec: m2-124/5.5#1
#[test]
fn an_unknown_command_gets_a_nak_for_command_not_supported() {
    let mut sim = established();
    let mut bytes = b"MIDI".to_vec();
    bytes.extend_from_slice(&[0x55, 0x00, 0x00, 0x00]);
    sim.host.on_udp_packet(client_addr(), &bytes, sim.now);
    sim.flush();
    let [Command::Nak(nak)] = &sim.commands(Direction::HostToClient)[..] else {
        panic!()
    };
    assert_eq!(
        nak.reason,
        MaybeReserved::Value(nak::Reason::CommandNotSupported)
    );
    assert_eq!(nak.refused.word(), 0x5500_0000);
    assert_eq!(
        sim.host.state(client_addr()),
        session::State::EstablishedSession,
        "a NAK ends no session"
    );
}

#[test]
fn a_malformed_command_gets_a_nak_for_command_malformed() {
    let mut sim = established();
    let mut bytes = b"MIDI".to_vec();
    bytes.extend_from_slice(&[0x20, 0x00, 0x00, 0x00]);
    sim.host.on_udp_packet(client_addr(), &bytes, sim.now);
    sim.flush();
    assert!(matches!(
        &sim.commands(Direction::HostToClient)[..],
        [Command::Nak(n)] if n.reason == MaybeReserved::Value(nak::Reason::CommandMalformed)
    ));
}

/// Spec: m2-124/5.2#3
#[test]
fn a_udp_packet_without_the_signature_changes_nothing() {
    let mut sim = established();
    sim.host
        .on_udp_packet(client_addr(), b"XXXX\xF0\x00\x01\x00", sim.now);
    sim.flush();
    assert!(sim.log.is_empty());
    assert_eq!(
        sim.host.state(client_addr()),
        session::State::EstablishedSession
    );
}

#[test]
fn a_client_ignores_udp_packets_from_any_address_but_its_host() {
    let mut sim = established();
    let stranger = "10.0.0.77:1".parse().unwrap();
    sim.client.on_udp_packet(
        stranger,
        &udp_packet(&Command::Bye(Box::new(Bye::new(
            bye::Reason::UserTerminatedSession,
        )))),
        sim.now,
    );
    sim.flush();
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
}

/// Spec: m2-124/3.2#4
#[test]
fn a_stranger_that_is_not_inviting_is_answered_statelessly_and_costs_the_host_no_entry() {
    let mut sim = Sim::open();
    let stranger = "10.0.0.50:9000".parse().unwrap();
    let replies = |sim: &mut Sim, bytes: &[u8]| {
        sim.host.on_udp_packet(stranger, bytes, sim.now);
        let mut out = Vec::new();
        while let Some(t) = sim.host.next_transmit() {
            assert_eq!(t.destination, stranger);
            out.extend(Commands::new(&t.udp_packet).unwrap().map(Result::unwrap));
        }
        out
    };
    let data = Command::UmpData(UmpData::new(SequenceNumber::ZERO, [note_on(60)]).unwrap());
    assert_eq!(
        replies(&mut sim, &udp_packet(&data)),
        vec![Command::Bye(Box::new(Bye::new(
            bye::Reason::SessionNotEstablished
        )))]
    );
    assert_eq!(sim.host.session_count(), 0);
    assert_eq!(
        replies(&mut sim, &udp_packet(&Command::Ping(PingId::new(5)))),
        vec![Command::PingReply(PingId::new(5))]
    );
    assert_eq!(sim.host.session_count(), 0);
    assert_eq!(
        replies(&mut sim, &udp_packet(&Command::SessionReset)),
        vec![Command::Bye(Box::new(Bye::new(
            bye::Reason::SessionNotEstablished
        )))]
    );
    assert_eq!(sim.host.session_count(), 0);
    assert_eq!(sim.host.state(stranger), session::State::Idle);
}

/// Spec: m2-124/8#2, m2-124/8#3
#[test]
fn only_an_invitation_below_capacity_creates_a_host_entry() {
    let mut sim = Sim::open();
    sim.connect();
    assert_eq!(sim.host.session_count(), 1);
}

/// Spec: m2-124/7.2.3#1
#[test]
fn a_receiver_that_never_requests_gives_a_gap_up_without_asking() {
    let mut host = host_config(identity("Studio", "HOST-1"));
    host = host.session(session_config().retransmit_request_limit(None));
    let mut sim = Sim::new(host, Credentials::default(), no_fec());
    sim.connect();
    sim.host_events.clear();
    let notes: Vec<_> = (60..63).map(note_on).collect();
    let mut udp_packets = Vec::new();
    for n in &notes {
        sim.client.send(sim.now, &[*n]).unwrap();
        udp_packets.push(sim.client.next_transmit().unwrap());
    }
    for i in [0, 2] {
        sim.host
            .on_udp_packet(client_addr(), &udp_packets[i].udp_packet, sim.now);
    }
    sim.advance(millis(10));
    assert!(sim.host_events.contains(&Event::UmpDataLost {
        peer: client_addr(),
        first: SequenceNumber::new(1),
        count: Losses::lost(1)
    }));
    assert!(
        !sim.commands(Direction::HostToClient)
            .iter()
            .any(|c| matches!(c, Command::RetransmitRequest(_)))
    );
}

// ---- Commands outside the state they belong to ----

/// Spec: m2-124/6.5#3, m2-124/6.6#3
#[test]
fn a_late_accepted_or_pending_is_ignored_by_an_established_client() {
    let mut sim = established();
    for reply in [
        Command::InvitationReplyAccepted(identity("Impostor", "HOST-2")),
        Command::InvitationReplyPending(identity("Impostor", "HOST-2")),
    ] {
        sim.client
            .on_udp_packet(host_addr(), &udp_packet(&reply), sim.now);
        sim.flush();
    }
    assert_eq!(sim.log, vec![], "no reply to either");
    assert!(sim.client_events.is_empty());
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
    assert_eq!(sim.client.remote(), Some(identity("Studio", "HOST-1")));
}

/// Spec: m2-124/6.6#3
#[test]
fn a_pending_reply_to_a_client_with_no_invitation_gets_a_bye_for_no_pending_invitation() {
    let mut sim = Sim::open();
    let pending = udp_packet(&Command::InvitationReplyPending(identity(
        "Studio", "HOST-1",
    )));
    sim.client.on_udp_packet(host_addr(), &pending, sim.now);
    sim.flush();
    assert_eq!(
        sim.commands(Direction::ClientToHost),
        vec![Command::Bye(Box::new(Bye::new(
            bye::Reason::NoPendingSession
        )))]
    );
}

/// A Host is not the one a Client's replies are meant for: each reply it
/// receives is refused as not expected, quoting the header, and no Session is
/// harmed.
/// Spec: m2-124/6.6#4, m2-124/6.7#9, m2-124/6.8#7
#[test]
fn a_host_naks_a_pending_or_a_challenge_as_not_expected() {
    let mut sim = established();
    for command in [
        Command::InvitationReplyPending(identity("Laptop", "CLIENT-1")),
        auth_required(),
        user_auth_required(),
    ] {
        sim.log.clear();
        sim.host
            .on_udp_packet(client_addr(), &udp_packet(&command), sim.now);
        sim.flush();
        let [Command::Nak(nak)] = &sim.commands(Direction::HostToClient)[..] else {
            panic!("expected one NAK for {command:?}")
        };
        assert_eq!(
            nak.reason,
            MaybeReserved::Value(nak::Reason::CommandNotExpected)
        );
        assert_eq!(nak.refused, command.header());
        assert_eq!(
            sim.host.state(client_addr()),
            session::State::EstablishedSession
        );
    }
}

/// A Host that challenged with one method refuses an reply of the other as not
/// expected, quoting the header, keeps the challenge and counts no failure: the
/// next wrong digest of the right method is the first failure, delayed 100 ms.
/// (No M2-124 id covers an reply of the wrong method.)
#[test]
fn a_host_naks_an_answer_of_the_other_method_and_keeps_its_challenge() {
    let rosa = Username::new("Rosa").unwrap();
    let user_answer = |digest| {
        Command::InvitationWithUserAuthentication(Box::new(UserAuthentication {
            digest,
            username: Username::new("Rosa").unwrap(),
        }))
    };
    let cases = [
        // A shared-secret challenge, answered as a user.
        (
            Admission::SharedSecret("5483".into()),
            Capabilities::AUTHENTICATION,
            user_answer(Digest::new([0; 32])),
            Command::InvitationWithAuthentication(Digest::new([0; 32])),
        ),
        // A users challenge, answered with a shared secret.
        (
            Admission::Users(vec![(rosa, "RPBqBno".into())].into()),
            Capabilities::USER_AUTHENTICATION,
            Command::InvitationWithAuthentication(Digest::new([0; 32])),
            user_answer(Digest::new([0; 32])),
        ),
    ];
    for (admission, methods, other, same) in cases {
        let mut sim = Sim::new(
            host_with(admission),
            Credentials::default(),
            session_config(),
        );
        let peer = "10.0.0.9:7000".parse().unwrap();
        let start = sim.now;
        let invite = udp_packet(&Command::Invitation(Invitation {
            capabilities: methods,
            identity: identity("Guess", "G-1"),
        }));
        sim.host.on_udp_packet(peer, &invite, start);
        let mut sent = Vec::new();
        while let Some(t) = sim.host.next_transmit() {
            sent.push(t);
        }
        assert_eq!(sent.len(), 1, "the challenge");
        assert_eq!(sim.host.state(peer), session::State::AuthenticationRequired);

        sim.host.on_udp_packet(peer, &udp_packet(&other), start);
        let mut naks = Vec::new();
        while let Some(t) = sim.host.next_transmit() {
            naks.extend(Commands::new(&t.udp_packet).unwrap().map(Result::unwrap));
        }
        let [Command::Nak(nak)] = &naks[..] else {
            panic!("expected one NAK, got {naks:?}")
        };
        assert_eq!(
            nak.reason,
            MaybeReserved::Value(nak::Reason::CommandNotExpected)
        );
        assert_eq!(nak.refused, other.header());
        assert_eq!(sim.host.state(peer), session::State::AuthenticationRequired);

        // No failure was counted: the next wrong digest is the first, and is
        // answered after 100 ms rather than 200 ms.
        sim.host.on_udp_packet(peer, &udp_packet(&same), start);
        sim.host.on_timeout(start + millis(99));
        assert!(sim.host.next_transmit().is_none());
        sim.host.on_timeout(start + millis(100));
        assert!(sim.host.next_transmit().is_some());
    }
}

/// A Host is never the one an Accepted is meant for, and a Client never the
/// one an Invitation with Authentication is meant for: each refuses it as not
/// expected, quoting the header, and no Session is harmed. (No M2-124 id covers
/// either.)
#[test]
fn a_host_naks_an_accepted_and_a_client_naks_an_authenticated_invitation_as_not_expected() {
    let mut sim = established();
    let accepted = Command::InvitationReplyAccepted(identity("Laptop", "CLIENT-1"));
    sim.host
        .on_udp_packet(client_addr(), &udp_packet(&accepted), sim.now);
    sim.flush();
    let [Command::Nak(nak)] = &sim.commands(Direction::HostToClient)[..] else {
        panic!("expected one NAK for the Accepted")
    };
    assert_eq!(
        nak.reason,
        MaybeReserved::Value(nak::Reason::CommandNotExpected)
    );
    assert_eq!(nak.refused, accepted.header());
    assert_eq!(
        sim.host.state(client_addr()),
        session::State::EstablishedSession
    );

    for command in [
        Command::InvitationWithAuthentication(Digest::new([0; 32])),
        Command::InvitationWithUserAuthentication(Box::new(UserAuthentication {
            digest: Digest::new([0; 32]),
            username: Username::new("Rosa").unwrap(),
        })),
    ] {
        sim.log.clear();
        sim.client
            .on_udp_packet(host_addr(), &udp_packet(&command), sim.now);
        sim.flush();
        assert_eq!(
            naks_from_client(&sim),
            vec![(
                MaybeReserved::Value(nak::Reason::CommandNotExpected),
                command.header().word()
            )]
        );
        assert_eq!(sim.client.state(), session::State::EstablishedSession);
    }
}

/// Spec: m2-124/6.17#3
#[test]
fn a_bye_reply_outside_an_established_session_is_ignored() {
    let mut sim = Sim::open();
    sim.client
        .on_udp_packet(host_addr(), &udp_packet(&Command::ByeReply), sim.now);
    sim.host
        .on_udp_packet(client_addr(), &udp_packet(&Command::ByeReply), sim.now);
    sim.flush();
    assert_eq!(sim.log, vec![]);
    assert!(sim.client_events.is_empty() && sim.host_events.is_empty());
    assert_eq!(sim.client.state(), session::State::Idle);
    assert_eq!(sim.host.state(client_addr()), session::State::Idle);
}

/// Spec: m2-124/6.12#4, m2-124/7.2.3#12, m2-124/7.2.4#4
#[test]
fn a_reset_reply_a_retransmit_request_or_error_outside_a_session_gets_a_bye() {
    let commands = [
        Command::SessionResetReply,
        Command::RetransmitRequest(RetransmitRequest {
            first: SequenceNumber::ZERO,
            count: Some(NonZeroU16::MIN),
        }),
        Command::RetransmitError(RetransmitError {
            reason: MaybeReserved::Value(
                RetransmitErrorReason::TransmitBufferDoesNotContainCommand,
            ),
            first: SequenceNumber::new(4),
        }),
    ];
    for command in commands {
        // To a Host that holds no session for the peer, and to a Client that
        // has sent no Invitation.
        let mut sim = Sim::open();
        sim.host
            .on_udp_packet(client_addr(), &udp_packet(&command), sim.now);
        sim.client
            .on_udp_packet(host_addr(), &udp_packet(&command), sim.now);
        sim.flush();
        // Each Bye reaches the other end, which answers it; the Byes are
        // what the commands themselves drew.
        let bye = Command::Bye(Box::new(Bye::new(bye::Reason::SessionNotEstablished)));
        for dir in [Direction::HostToClient, Direction::ClientToHost] {
            let sent = sim.commands(dir);
            assert_eq!(sent.first(), Some(&bye), "{dir:?} {command:?}");
            assert!(!sent.iter().any(|c| matches!(c, Command::Nak(_))));
        }
    }
}

/// A Client answers a challenge whose Authentication State the table reserves
/// as it answers a first challenge: the state only says why the Host asks.
/// Spec: m2-124/6.7#13
#[test]
fn a_client_answers_a_challenge_whose_state_is_reserved() {
    let cases = [
        (
            Credentials::default().secret("1234"),
            Command::InvitationReplyAuthenticationRequired(Box::new(AuthChallenge {
                state: MaybeReserved::from_raw(2),
                nonce: fixed_nonce(),
                identity: identity("Studio", "HOST-1"),
            })),
            CommandCode::InvitationWithAuthentication,
        ),
        (
            Credentials::default().user(Username::new("Rosa").unwrap(), "pw"),
            Command::InvitationReplyUserAuthenticationRequired(Box::new(UserAuthChallenge {
                state: MaybeReserved::from_raw(3),
                nonce: fixed_nonce(),
                identity: identity("Studio", "HOST-1"),
            })),
            CommandCode::InvitationWithUserAuthentication,
        ),
    ];
    for (credentials, challenge, reply) in cases {
        let mut sim = Sim::new(
            host_with(Admission::Invitation),
            credentials,
            session_config(),
        );
        sim.client.connect(sim.now);
        sim.client
            .on_udp_packet(host_addr(), &udp_packet(&challenge), sim.now);
        sim.flush();
        let sent: Vec<_> = sim
            .commands(Direction::ClientToHost)
            .iter()
            .map(Command::code)
            .collect();
        assert_eq!(sent.last(), Some(&reply), "{challenge:?}");
        assert!(naks_from_client(&sim).is_empty());
    }
}

/// How far ahead a command may be and still wait is the application's figure.
///
/// Spec: m2-124/7.1#5
#[test]
fn a_command_past_the_out_of_order_window_gives_the_gap_up_at_once() {
    let ahead = |window: u16| {
        let mut host = host_config(identity("Studio", "HOST-1"));
        host = host.session(session_config_with(2_000, window, 8));
        let mut sim = Sim::new(host, Credentials::default(), no_fec());
        sim.connect();
        sim.host_events.clear();
        let mut udp_packets = Vec::new();
        for n in 60..65 {
            sim.client.send(sim.now, &[note_on(n)]).unwrap();
            udp_packets.push(sim.client.next_transmit().unwrap());
        }
        sim.host
            .on_udp_packet(client_addr(), &udp_packets[4].udp_packet, sim.now);
        sim.flush();
        sim.host_events
    };
    assert!(
        ahead(2).contains(&Event::UmpDataLost {
            peer: client_addr(),
            first: SequenceNumber::new(0),
            count: Losses::lost(4)
        }),
        "four ahead is past a window of two"
    );
    assert!(
        !ahead(4)
            .iter()
            .any(|e| matches!(e, Event::UmpDataLost { .. })),
        "four ahead is within a window of four"
    );
}

/// The interval at which the idle Zero Length commands stop is the
/// application's figure: each doubles from the first until the next would pass it.
/// Spec: m2-124/7.2.1#6
#[test]
fn the_zero_length_commands_stop_at_the_idle_interval_limit_the_application_chose() {
    let mut sim = Sim::new(
        host_config(identity("Studio", "HOST-1")),
        Credentials::default(),
        session_config_with(40, 256, 8),
    );
    sim.connect();
    sim.log.clear();
    sim.client.send(sim.now, &[note_on(60)]).unwrap();
    sim.flush();
    sim.advance(Duration::from_secs(10));
    // At 10, 20 and 30 ms (the first and its two repeats), then at 50 and 90.
    assert_eq!(count_zero_length_commands(&sim), 5);
}

/// How many Pings stay matchable is the application's figure.
/// Spec: m2-124/6.14#3
#[test]
fn a_ping_reply_to_a_ping_forgotten_past_the_outstanding_figure_is_not_expected() {
    let mut sim = Sim::new(
        host_config(identity("Studio", "HOST-1")),
        Credentials::default(),
        session_config_with(2_000, 256, 1),
    );
    sim.connect();
    sim.set_delivery(|dir, _| {
        if dir == Direction::HostToClient {
            Delivery::Drop
        } else {
            Delivery::Deliver
        }
    });
    sim.log.clear();
    sim.advance(Duration::from_secs(5));
    let pings: Vec<PingId> = sim
        .commands(Direction::ClientToHost)
        .into_iter()
        .filter_map(|c| match c {
            Command::Ping(id) => Some(id),
            _ => None,
        })
        .collect();
    assert!(pings.len() >= 2, "{pings:?}");
    sim.log.clear();
    for id in [pings[0], pings[pings.len() - 1]] {
        sim.client
            .on_udp_packet(host_addr(), &udp_packet(&Command::PingReply(id)), sim.now);
    }
    sim.flush();
    let naks = sim
        .commands(Direction::ClientToHost)
        .into_iter()
        .filter(
            |c| matches!(c, Command::Nak(n) if n.reason == MaybeReserved::Value(nak::Reason::BadPingReply)),
        )
        .count();
    assert_eq!(naks, 1, "only the forgotten Ping's reply is unexpected");
}

// ---- Repeats ----

/// Loses the Client's commands of `code`: all of them, or only the first.
fn lose(sim: &mut Sim, code: CommandCode, only_first: bool) {
    let mut lost = 0;
    sim.set_delivery(move |dir, bytes| {
        let command = Commands::new(bytes).unwrap().next().unwrap().unwrap();
        if dir == Direction::ClientToHost && command.code() == code && !(only_first && lost == 1) {
            lost += 1;
            Delivery::Drop
        } else {
            Delivery::Deliver
        }
    });
}

/// A Client that will answer a challenge, with the code of its answer.
fn challenged() -> [(Sim, CommandCode); 2] {
    [
        (
            secret_sim("5483"),
            CommandCode::InvitationWithAuthentication,
        ),
        (
            users_sim("Rosa", "RPBqBno"),
            CommandCode::InvitationWithUserAuthentication,
        ),
    ]
}

/// The five Commands section 6.2 lists, each sent again after the repeat delay when nothing
/// answers it.
/// Spec: m2-124/6.2#4
#[test]
fn each_of_the_five_repeated_commands_is_sent_again() {
    let [(secret, auth), (user, user_auth)] = challenged();
    let cases: [(Sim, CommandCode, fn(&mut Sim)); 5] = [
        (Sim::open(), CommandCode::Invitation, Sim::connect),
        (secret, auth, Sim::connect),
        (user, user_auth, Sim::connect),
        (established(), CommandCode::SessionReset, |sim| {
            sim.client.session_reset(sim.now);
            sim.flush();
        }),
        (established(), CommandCode::Bye, |sim| {
            sim.client
                .close(sim.now, bye::Reason::UserTerminatedSession);
            sim.flush();
        }),
    ];
    for (mut sim, code, start) in cases {
        lose(&mut sim, code, false);
        start(&mut sim);
        sim.advance(millis(499));
        assert_eq!(count_sent(&sim, code), 1, "{code:?}");
        sim.advance(millis(1));
        assert_eq!(count_sent(&sim, code), 2, "{code:?}");
    }
}

/// Spec: m2-124/6.9#6, m2-124/6.10#7
#[test]
fn a_lost_authenticated_invitation_is_repeated_until_it_is_answered() {
    for (mut sim, code) in challenged() {
        lose(&mut sim, code, true);
        sim.connect();
        assert_eq!(sim.client.state(), session::State::PendingInvitation);
        sim.advance(millis(500));
        assert_eq!(
            sim.client.state(),
            session::State::EstablishedSession,
            "{code:?}"
        );
    }
}

/// After the 5 s repeat timeout the Client ends the Invitation with Bye 0x80.
/// Spec: m2-124/6.9#7, m2-124/6.10#8
#[test]
fn an_unanswered_authenticated_invitation_is_given_up_with_a_bye() {
    let cancel = Command::Bye(Box::new(Bye::new(bye::Reason::InvitationCanceled)));
    for (mut sim, code) in challenged() {
        lose(&mut sim, code, false);
        sim.connect();
        sim.advance(millis(4_999));
        assert!(!sim.commands(Direction::ClientToHost).contains(&cancel));
        sim.advance(millis(1));
        assert!(sim.commands(Direction::ClientToHost).contains(&cancel));
        assert!(
            sim.client_events
                .iter()
                .any(|e| matches!(e, Event::Closed { .. })),
            "{code:?}"
        );
    }
}

/// The Client answers a second challenge with the secret it was built with.
/// Spec: m2-124/6.9#2
#[test]
fn a_client_answers_a_later_challenge_with_no_further_input() {
    let mut sim = secret_sim("5483");
    for _ in 0..2 {
        sim.connect();
        assert_eq!(sim.client.state(), session::State::EstablishedSession);
        sim.client
            .close(sim.now, bye::Reason::UserTerminatedSession);
        sim.flush();
        assert_eq!(sim.client.state(), session::State::Idle);
    }
    assert_eq!(
        count_sent(&sim, CommandCode::InvitationWithAuthentication),
        2
    );
}

/// Spec: m2-124/6.10#2
#[test]
fn each_listed_user_gets_in_with_their_own_password_only() {
    let cases = [
        ("Rosa", "RPBqBno", true),
        ("Ana", "wxyz", true),
        ("Rosa", "wxyz", false),
        ("Ana", "RPBqBno", false),
    ];
    for (user, password, admitted) in cases {
        let users = vec![
            (Username::new("Rosa").unwrap(), "RPBqBno".into()),
            (Username::new("Ana").unwrap(), "wxyz".into()),
        ];
        let mut sim = Sim::new(
            host_with(Admission::Users(users.into())),
            Credentials::default().user(Username::new(user).unwrap(), password),
            session_config(),
        );
        sim.connect();
        sim.advance(millis(100));
        assert_eq!(
            sim.client.state() == session::State::EstablishedSession,
            admitted,
            "{user} {password}"
        );
    }
}

static USER_NONCE_CALLS: AtomicU8 = AtomicU8::new(0);

fn counting_user_nonce() -> Result<CryptoNonce, CryptoNonceError> {
    let n = USER_NONCE_CALLS.fetch_add(1, Ordering::SeqCst);
    Ok(CryptoNonce::new([b'a' + n; 16]).unwrap())
}

/// Spec: m2-124/6.8#5
#[test]
fn a_repeated_invitation_gets_the_same_user_nonce() {
    let users = vec![(Username::new("Rosa").unwrap(), "RPBqBno".into())];
    let mut host = Host::new(
        host_with(Admission::Users(users.into())),
        counting_user_nonce as NonceFn,
    );
    let invitation = Command::Invitation(Invitation {
        capabilities: Capabilities::USER_AUTHENTICATION,
        identity: identity("Laptop", "CLIENT-1"),
    });
    let now = Instant::from_micros(0);
    let first = host_replies(&mut host, GUESSER, &invitation, now);
    let second = host_replies(&mut host, GUESSER, &invitation, now + millis(500));
    assert!(matches!(
        first[..],
        [Command::InvitationReplyUserAuthenticationRequired(_)]
    ));
    assert_eq!(first, second);
    assert_eq!(USER_NONCE_CALLS.load(Ordering::SeqCst), 1);
}

/// Spec: m2-124/2.2#2
#[test]
fn connecting_again_opens_no_second_session_to_the_host() {
    let mut sim = Sim::new(
        host_with(Admission::Invitation),
        Credentials::default(),
        session_config(),
    );
    sim.connect();
    sim.connect();
    assert_eq!(count_sent(&sim, CommandCode::Invitation), 1);
    sim.host.accept(sim.now, client_addr());
    sim.flush();
    sim.connect();
    assert_eq!(count_sent(&sim, CommandCode::Invitation), 1);
    assert_eq!(sim.client.state(), session::State::EstablishedSession);
}

/// Replies and later data each go to the address and port their Client wrote from.
/// Spec: m2-124/6.4#7
#[test]
fn a_host_sends_to_the_address_and_port_each_client_wrote_from() {
    let mut host = host_with_fixed_nonce(host_with(Admission::Open));
    let now = Instant::from_micros(0);
    let invitation = udp_packet(&Command::Invitation(Invitation {
        capabilities: Capabilities::empty(),
        identity: identity("Laptop", "CLIENT-1"),
    }));
    for peer in [GUESSER, GUESSER_AGAIN, BYSTANDER] {
        let peer = peer.parse().unwrap();
        host.on_udp_packet(peer, &invitation, now);
        assert_eq!(host.next_transmit().unwrap().destination, peer);
        host.send(now, peer, &[note_on(60)]).unwrap();
        assert_eq!(host.next_transmit().unwrap().destination, peer);
        assert!(host.next_transmit().is_none());
    }
}

/// A Session Reset Reply nobody asked for draws a Session Reset.
/// Spec: m2-124/6.12#3
#[test]
fn an_unasked_session_reset_reply_starts_a_session_reset() {
    let mut sim = established();
    lose_client_packets(&mut sim);
    sim.client.on_udp_packet(
        host_addr(),
        &udp_packet(&Command::SessionResetReply),
        sim.now,
    );
    sim.flush();
    assert_eq!(
        sim.commands(Direction::ClientToHost),
        [Command::SessionReset]
    );
    assert_eq!(sim.client.state(), session::State::PendingSessionReset);
}

/// The peer's Ping with the id of ours is answered, and ours stays outstanding: its reply is
/// taken without a NAK.
/// Spec: m2-124/6.13#5
#[test]
fn a_peer_s_ping_with_the_same_id_does_not_consume_ours() {
    let mut sim = established();
    lose_client_packets(&mut sim);
    sim.advance(millis(2_000));
    assert_eq!(count_sent(&sim, CommandCode::Ping), 1);
    sim.log.clear();
    for command in [
        Command::Ping(PingId::new(0)),
        Command::PingReply(PingId::new(0)),
    ] {
        sim.client
            .on_udp_packet(host_addr(), &udp_packet(&command), sim.now);
    }
    sim.flush();
    assert_eq!(
        sim.commands(Direction::ClientToHost),
        [Command::PingReply(PingId::new(0))]
    );
}

// ---- Data integrity ----

/// With forward error correction and Retransmit on (both off by default), a network that loses,
/// doubles and reorders UDP packets delivers each UMP once, in order.
/// Spec: m2-124/2.4#3
#[test]
fn every_ump_arrives_once_in_order_through_loss_duplication_and_reordering() {
    let mut sim = established();
    let mut packets = Vec::new();
    for note in 0..60 {
        sim.client.send(sim.now, &[note_on(note)]).unwrap();
        while let Some(t) = sim.client.next_transmit() {
            packets.push(t.udp_packet);
        }
    }
    // xorshift, seeded: the same network every time.
    let mut state = 0x2545_F491_u32;
    let mut random = move |below: u32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state % below
    };
    for first in (0..packets.len() - 3).step_by(3) {
        packets.swap(first, first + random(3) as usize);
    }
    for (n, packet) in packets.iter().enumerate() {
        // Five in a row is past what the two repeats can rebuild.
        let copies = if (20..25).contains(&n) {
            0
        } else {
            [0, 1, 1, 2][random(4) as usize]
        };
        for _ in 0..copies {
            sim.host.on_udp_packet(client_addr(), packet, sim.now);
        }
    }
    sim.flush();
    sim.advance(millis(3_000));
    assert!(
        sim.commands(Direction::HostToClient)
            .iter()
            .any(|c| matches!(c, Command::RetransmitRequest(_)))
    );
    let expected: Vec<_> = (0..60).map(note_on).collect();
    assert_eq!(Sim::umps(&sim.host_events), expected);
}

// ---- Idle periods ----

/// Spec: m2-124/7.2.1#3, m2-124/7.2.1#5
#[test]
fn a_shorter_idle_interval_brings_the_first_empty_command_sooner() {
    let mut sim = Sim::new(
        host_config(identity("Studio", "HOST-1")),
        Credentials::default(),
        session_config().idle_interval(IdleInterval::new(millis(5)).unwrap()),
    );
    sim.connect();
    sim.log.clear();
    sim.client.send(sim.now, &[note_on(60)]).unwrap();
    sim.flush();
    sim.advance(millis(4));
    assert_eq!(count_zero_length_commands(&sim), 0);
    sim.advance(millis(1));
    assert_eq!(count_zero_length_commands(&sim), 1);
}

/// Each empty command past the two forward error correction repeats waits longer than the one
/// before.
/// Spec: m2-124/7.2.1#4
#[test]
fn later_empty_commands_come_at_growing_intervals() {
    let mut sim = established();
    sim.client.send(sim.now, &[note_on(60)]).unwrap();
    sim.flush();
    let (mut sent, mut at) = (0, Vec::new());
    for ms in 1..=1_000_u64 {
        sim.advance(millis(1));
        let now = data_commands(&sim, Direction::ClientToHost)
            .iter()
            .filter(|d| d.word_count() == 0)
            .map(|d| d.sequence())
            .fold(Vec::new(), |mut seen, sequence| {
                if !seen.contains(&sequence) {
                    seen.push(sequence);
                }
                seen
            })
            .len();
        if now > sent {
            sent = now;
            at.push(ms);
        }
    }
    let gaps: Vec<u64> = at.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.len() >= 6, "{gaps:?}");
    assert!(gaps[2..].windows(2).all(|w| w[1] > w[0]), "{gaps:?}");
}

/// The last data goes again in as many of the empty commands' packets as the repeat count, at
/// the first idle interval.
/// Spec: m2-124/7.2.2#4, m2-124/7.2.2#5, m2-124/7.2.2#2
#[test]
fn the_last_data_is_repeated_in_as_many_idle_packets_as_the_fec_count() {
    for repeats in [1_u8, 2] {
        let mut sim = Sim::new(
            host_config(identity("Studio", "HOST-1")),
            Credentials::default(),
            session_config().fec(Some(Fec::new(repeats).unwrap())),
        );
        sim.connect();
        sim.log.clear();
        sim.client.send(sim.now, &[note_on(60)]).unwrap();
        sim.flush();
        sim.log.clear();
        sim.advance(millis(10 * u64::from(repeats)));
        assert_eq!(sim.log.len(), usize::from(repeats));
        sim.advance(Duration::from_secs(10));
        let with_data = data_commands(&sim, Direction::ClientToHost)
            .iter()
            .filter(|d| d.word_count() > 0)
            .count();
        assert_eq!(with_data, usize::from(repeats));
    }
}
