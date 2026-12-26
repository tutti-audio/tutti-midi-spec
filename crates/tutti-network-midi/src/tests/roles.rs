//! Several Clients on one Host (M2-124 section 8) and one device in both
//! roles (section 9), over the simulated network.

use std::net::SocketAddr;
use std::num::NonZeroUsize;
use tutti_ump::Instant;

use crate::authentication::{Admission, Credentials, Digest, Username};
use crate::discovery::{identity_from_txt, txt_properties};
use crate::invitation::Capabilities;
use crate::session::EndedBy;
use crate::tests::sim::{
    client_addr, host_addr, host_config, host_config_admitting, host_with_fixed_nonce, identity,
    max_queued_events, session_config,
};
use crate::udp_payload::{Commands, MAX_RECEIVED_PACKET_SIZE, UdpPayloadBuilder};
use crate::{Bye, Client, Command, Endpoint, Event, Host, Invitation, PingId, bye, session};
use tutti_ump::reserved::MaybeReserved;
use tutti_units::Losses;

/// A Client and the address it sends from.
struct Peer {
    addr: SocketAddr,
    client: Client,
}

fn peer(port: u16, name: &str, id: &str, now: Instant) -> Peer {
    Peer {
        addr: SocketAddr::from(([10, 0, 0, 9], port)),
        client: Client::new(
            identity(name, id),
            Credentials::default(),
            session_config(),
            host_addr(),
            max_queued_events(),
            now,
        ),
    }
}

/// Moves UDP packets between the Host and its Clients until none is queued.
fn pump(host: &mut Host, peers: &mut [Peer], now: Instant) {
    loop {
        let mut moved = false;
        for p in peers.iter_mut() {
            while let Some(t) = p.client.next_transmit() {
                moved = true;
                host.on_udp_packet(p.addr, &t.udp_packet, now);
            }
        }
        while let Some(t) = host.next_transmit() {
            moved = true;
            if let Some(p) = peers.iter_mut().find(|p| p.addr == t.destination) {
                p.client.on_udp_packet(host_addr(), &t.udp_packet, now);
            }
        }
        if !moved {
            break;
        }
    }
}

fn host_taking(sessions: usize) -> Host {
    let mut config = host_config(identity("Studio", "HOST-1"));
    config = config.max_sessions(NonZeroUsize::new(sessions).unwrap());
    host_with_fixed_nonce(config)
}

fn udp_packet(command: &Command) -> Vec<u8> {
    let mut b = UdpPayloadBuilder::new();
    b.push(command);
    b.finish()
}

fn commands(bytes: &[u8]) -> Vec<Command> {
    Commands::new(bytes).unwrap().map(Result::unwrap).collect()
}

/// Spec: m2-124/8#1, m2-124/3.2#4
#[test]
fn several_clients_hold_sessions_with_one_host_each_known_by_its_address() {
    let now = Instant::from_micros(0);
    let mut host = host_taking(16);
    let mut peers: Vec<Peer> = (0..3)
        .map(|i| {
            let tag = format!("C-{i}");
            peer(50_000 + i, &tag, &tag, now)
        })
        .collect();
    for p in &mut peers {
        p.client.connect(now);
    }
    pump(&mut host, &mut peers, now);
    assert!(
        peers
            .iter()
            .all(|p| p.client.state() == session::State::EstablishedSession)
    );
    assert_eq!(host.session_count(), 3);
    // Data to one Client reaches that Client alone.
    let note = crate::tests::sim::note_on(60);
    host.send(now, peers[1].addr, &[note]).unwrap();
    pump(&mut host, &mut peers, now);
    let mut received = Vec::new();
    for p in &mut peers {
        let mut umps = 0;
        while let Some(e) = p.client.next_event().map(|arrival| arrival.event) {
            umps += usize::from(matches!(e, Event::Ump { .. }));
        }
        received.push(umps);
    }
    assert_eq!(received, [0, 1, 0]);
}

/// Spec: m2-124/3.2#4, m2-124/8#1
#[test]
fn a_host_lists_the_peers_of_its_pending_and_established_sessions_and_drops_a_closed_one() {
    let now = Instant::from_micros(0);
    let config = host_config_admitting(identity("Studio", "HOST-1"), Admission::Invitation);
    let mut host = host_with_fixed_nonce(config);
    let mut peers = vec![peer(50_000, "A", "A-1", now), peer(50_001, "B", "B-1", now)];
    for p in &mut peers {
        p.client.connect(now);
    }
    pump(&mut host, &mut peers, now);
    let mut listed: Vec<SocketAddr> = host.sessions().collect();
    listed.sort();
    assert_eq!(
        listed,
        [peers[0].addr, peers[1].addr],
        "both Invitations are pending"
    );

    host.accept(now, peers[0].addr);
    pump(&mut host, &mut peers, now);
    assert_eq!(peers[0].client.state(), session::State::EstablishedSession);
    assert_eq!(peers[1].client.state(), session::State::PendingInvitation);
    assert_eq!(host.sessions().count(), 2, "one established, one pending");

    host.close(now, peers[0].addr, bye::Reason::PowerDown);
    pump(&mut host, &mut peers, now);
    assert_eq!(host.sessions().collect::<Vec<_>>(), [peers[1].addr]);
}

/// Spec: m2-124/8#2, m2-124/8#3, m2-124/2.1#2
#[test]
fn a_host_with_a_session_limit_refuses_the_client_past_it_until_a_session_ends() {
    let now = Instant::from_micros(0);
    let mut host = host_taking(2);
    let mut peers = vec![
        peer(50_000, "A", "A-1", now),
        peer(50_001, "B", "B-1", now),
        peer(50_002, "C", "C-1", now),
    ];
    for i in 0..peers.len() {
        peers[i].client.connect(now);
        pump(&mut host, &mut peers, now);
    }
    let states: Vec<_> = peers.iter().map(|p| p.client.state()).collect();
    assert_eq!(
        states,
        [
            session::State::EstablishedSession,
            session::State::EstablishedSession,
            session::State::Idle
        ]
    );
    assert_eq!(host.session_count(), 2);
    // The limit is on concurrent Sessions: one that ends makes room.
    peers[0]
        .client
        .close(now, bye::Reason::UserTerminatedSession);
    pump(&mut host, &mut peers, now);
    assert_eq!(host.session_count(), 1);
    peers[2].client.connect(now);
    pump(&mut host, &mut peers, now);
    assert_eq!(peers[2].client.state(), session::State::EstablishedSession);
    assert_eq!(host.session_count(), 2);
}

/// Spec: m2-124/8#5
#[test]
fn a_host_that_takes_no_more_sessions_still_answers_a_ping_from_a_stranger() {
    let now = Instant::from_micros(0);
    let mut host = host_taking(1);
    let mut peers = vec![peer(50_000, "A", "A-1", now)];
    peers[0].client.connect(now);
    pump(&mut host, &mut peers, now);
    assert_eq!(host.session_count(), 1);

    // A Client that is not in a Session pings the full Host.
    let stranger: SocketAddr = "10.0.0.77:6000".parse().unwrap();
    host.on_udp_packet(stranger, &udp_packet(&Command::Ping(PingId::new(7))), now);
    let reply = host.next_transmit().expect("the Ping is answered");
    assert_eq!(reply.destination, stranger);
    assert_eq!(
        commands(&reply.udp_packet),
        [Command::PingReply(PingId::new(7))]
    );
    assert_eq!(host.session_count(), 1, "the Ping opens no Session");

    // The same Client's Invitation is refused: the Ping got no Session.
    let invitation = Command::Invitation(Invitation {
        capabilities: Capabilities::empty(),
        identity: identity("Late", "LATE-1"),
    });
    host.on_udp_packet(stranger, &udp_packet(&invitation), now);
    let refusal = host.next_transmit().unwrap();
    assert_eq!(
        commands(&refusal.udp_packet),
        [Command::Bye(Box::new(Bye::new(
            bye::Reason::TooManyOpenedSessions
        )))]
    );
    host.on_udp_packet(stranger, &udp_packet(&Command::Ping(PingId::new(8))), now);
    let again = host.next_transmit().unwrap();
    assert_eq!(
        commands(&again.udp_packet),
        [Command::PingReply(PingId::new(8))]
    );
}

/// A Host that is going away takes no new peer: of a stranger's UDP packet it answers the Bye and
/// the Ping and nothing else, in whatever order they come, and the Session it has goes on.
///
/// Spec: m2-124/8#5
#[test]
fn a_host_that_stopped_inviting_answers_a_stranger_s_bye_and_ping_alone() {
    let now = Instant::from_micros(0);
    let mut host = host_taking(4);
    let mut peers = vec![peer(50_000, "A", "A-1", now)];
    peers[0].client.connect(now);
    pump(&mut host, &mut peers, now);
    host.stop_inviting(now);

    let stranger: SocketAddr = "10.0.0.77:6000".parse().unwrap();
    let invitation = Command::Invitation(Invitation {
        capabilities: Capabilities::empty(),
        identity: identity("Late", "LATE-1"),
    });
    host.on_udp_packet(stranger, &udp_packet(&invitation), now);
    assert_eq!(host.next_transmit(), None, "the Invitation is ignored");
    host.on_udp_packet(stranger, b"MIDI\x01\xFF\x00\x00", now);
    assert_eq!(host.next_transmit(), None, "so is a Command cut short");

    let mut mixed = UdpPayloadBuilder::new();
    mixed.push(&Command::Ping(PingId::new(7)));
    mixed.push(&invitation);
    mixed.push(&Command::Bye(Box::new(Bye::new(
        bye::Reason::UserTerminatedSession,
    ))));
    host.on_udp_packet(stranger, &mixed.finish(), now);
    assert_eq!(
        sent(&mut host),
        [Command::PingReply(PingId::new(7)), Command::ByeReply],
        "the Ping and the Bye are answered"
    );
    assert!(host.sessions().eq([peers[0].addr]));
    assert_eq!(
        host.state(peers[0].addr),
        session::State::EstablishedSession
    );
}

/// The commands of every UDP packet the Host has queued.
fn sent(host: &mut Host) -> Vec<Command> {
    let mut all = Vec::new();
    while let Some(t) = host.next_transmit() {
        all.extend(commands(&t.udp_packet));
    }
    all
}

/// Whether the Host reported a Session Established since it was last asked.
fn is_established(host: &mut Host) -> bool {
    let mut seen = false;
    while let Some(arrival) = host.next_event() {
        seen |= matches!(arrival.event, Event::Established { .. });
    }
    seen
}

fn power_down_bye() -> Command {
    Command::Bye(Box::new(Bye::new(bye::Reason::PowerDown)))
}

/// Spec: m2-124/6.16#1, m2-124/6.4#2, m2-124/6.10#6
#[test]
fn a_host_that_stopped_inviting_ends_a_pending_authentication_and_its_answer_opens_nothing() {
    let now = Instant::from_micros(0);
    let mut host = host_with_fixed_nonce(host_config_admitting(
        identity("Studio", "HOST-1"),
        Admission::SharedSecret("pw".into()),
    ));
    let mut client = Client::new(
        identity("Laptop", "C-1"),
        Credentials::default().secret("pw"),
        session_config(),
        host_addr(),
        max_queued_events(),
        now,
    );
    client.connect(now);
    host.on_udp_packet(PEER, &client.next_transmit().unwrap().udp_packet, now);
    client.on_udp_packet(host_addr(), &host.next_transmit().unwrap().udp_packet, now);
    let answer = client.next_transmit().unwrap().udp_packet;
    assert!(matches!(
        commands(&answer).as_slice(),
        [Command::InvitationWithAuthentication(_)]
    ));

    host.stop_inviting(now);
    assert_eq!(sent(&mut host), [power_down_bye()]);
    host.on_udp_packet(PEER, &answer, now);
    assert_eq!(sent(&mut host), []);
    assert!(!is_established(&mut host));
    assert_eq!(host.state(PEER), session::State::PendingBye);

    host.on_udp_packet(PEER, &udp_packet(&Command::ByeReply), now);
    assert_eq!(host.session_count(), 0);
    host.on_udp_packet(PEER, &answer, now);
    assert_eq!(sent(&mut host), []);
    assert!(!is_established(&mut host));
}

/// Spec: m2-124/6.16#1
#[test]
fn a_host_that_stopped_inviting_ends_an_unanswered_invitation_and_accept_opens_nothing() {
    let now = Instant::from_micros(0);
    let mut host = host_with_fixed_nonce(host_config_admitting(
        identity("Studio", "HOST-1"),
        Admission::Invitation,
    ));
    let mut peers = vec![peer(50_000, "A", "A-1", now)];
    peers[0].client.connect(now);
    pump(&mut host, &mut peers, now);
    let addr = peers[0].addr;

    host.stop_inviting(now);
    host.accept(now, addr);
    assert_eq!(host.state(addr), session::State::PendingBye);
    assert!(!is_established(&mut host));
    pump(&mut host, &mut peers, now);
    assert_eq!(peers[0].client.state(), session::State::Idle);
    assert_eq!(host.session_count(), 0);
    let mut ended = None;
    while let Some(arrival) = peers[0].client.next_event() {
        if let Event::Closed { reason, .. } = arrival.event {
            ended = Some(reason);
        }
    }
    assert_eq!(ended, Some(bye::Reason::PowerDown.into()));
}

/// The Bye that ends a Session, or a pending Invitation, leaves its peer a stranger for the rest
/// of the UDP packet and after it.
///
/// Spec: m2-124/6.16#1
#[test]
fn a_host_that_stopped_inviting_takes_no_invitation_after_its_peer_s_bye() {
    let now = Instant::from_micros(0);
    let invitation = Command::Invitation(Invitation {
        capabilities: Capabilities::empty(),
        identity: identity("Other", "OTHER-1"),
    });
    let mut again = UdpPayloadBuilder::new();
    again.push(&Command::Bye(Box::new(Bye::new(
        bye::Reason::UserTerminatedSession,
    ))));
    again.push(&invitation);
    again.push(&Command::InvitationWithAuthentication(Digest::new([0; 32])));
    let mut again = again.finish();
    // An Invitation with no payload, which cannot be read.
    again.extend_from_slice(&[0x01, 0, 0, 0]);

    for admission in [Admission::Open, Admission::Invitation] {
        let mut host = host_with_fixed_nonce(host_config_admitting(
            identity("Studio", "HOST-1"),
            admission,
        ));
        host.on_udp_packet(PEER, &udp_packet(&invitation), now);
        host.stop_inviting(now);
        sent(&mut host);
        is_established(&mut host);

        host.on_udp_packet(PEER, &again, now);
        assert_eq!(sent(&mut host), [Command::ByeReply]);
        host.on_udp_packet(PEER, &udp_packet(&invitation), now);
        assert_eq!(sent(&mut host), []);
        assert_eq!(host.session_count(), 0);
        assert!(!is_established(&mut host));
    }
}

/// Spec: m2-124/6.4#8
#[test]
fn a_host_that_stopped_inviting_keeps_an_established_session_working() {
    let now = Instant::from_micros(0);
    let device = identity("Studio", "HOST-1");
    let mut host = host_with_fixed_nonce(host_config(device));
    let mut peers = vec![peer(50_000, "A", "A-1", now)];
    peers[0].client.connect(now);
    pump(&mut host, &mut peers, now);
    let addr = peers[0].addr;
    host.stop_inviting(now);
    assert_eq!(host.next_transmit(), None, "the Session is not ended");
    assert_eq!(host.state(addr), session::State::EstablishedSession);

    // The Client that missed the reply asks again: it is the same Session.
    let invitation = Command::Invitation(Invitation {
        capabilities: Capabilities::empty(),
        identity: identity("A", "A-1"),
    });
    host.on_udp_packet(addr, &udp_packet(&invitation), now);
    assert_eq!(sent(&mut host), [Command::InvitationReplyAccepted(device)]);
    host.on_udp_packet(addr, &udp_packet(&Command::Ping(PingId::new(3))), now);
    assert_eq!(sent(&mut host), [Command::PingReply(PingId::new(3))]);

    peers[0]
        .client
        .send(now, &[crate::tests::sim::note_on(60)])
        .unwrap();
    pump(&mut host, &mut peers, now);
    let mut umps = 0;
    while let Some(arrival) = host.next_event() {
        umps += usize::from(matches!(arrival.event, Event::Ump { .. }));
    }
    assert_eq!(umps, 1);

    peers[0]
        .client
        .close(now, bye::Reason::UserTerminatedSession);
    pump(&mut host, &mut peers, now);
    assert_eq!(peers[0].client.state(), session::State::Idle);
    assert_eq!(host.session_count(), 0);
}

/// A device that is a Host and a Client for one UMP Endpoint hands each role
/// the one identity; the TXT record, the Invitation and every Invitation Reply
/// carry it, and a Host that Client invites reads the Host's TXT identity back
/// from it.
/// Spec: m2-124/9#2, m2-124/9#3, m2-124/6.5#7, m2-124/6.5#9, m2-124/2.2#4, m2-124/9#1
#[test]
fn a_device_in_both_roles_presents_one_identity_in_the_txt_record_and_every_command() {
    let now = Instant::from_micros(0);
    let device = identity("Workbench", "DEV-1");
    let mut seen = Vec::new();

    // Its Host's TXT record, as another device's Browser would read it.
    let [(_, name), (_, id)] = txt_properties(&device);
    let published = identity_from_txt(&name, &id).unwrap();
    seen.push(("TXT", published));

    // Its Client's Invitation, and the replies of its Host in each admission.
    let mut client = Client::new(
        device,
        Credentials::default(),
        session_config(),
        host_addr(),
        max_queued_events(),
        now,
    );
    client.connect(now);
    let invitation = commands(&client.next_transmit().unwrap().udp_packet);
    let [Command::Invitation(invitation)] = invitation.as_slice() else {
        panic!("{invitation:?}")
    };
    seen.push(("Invitation", invitation.identity));

    let admissions = [
        Admission::Open,
        Admission::Invitation,
        Admission::SharedSecret("pw".into()),
        Admission::Users(vec![(Username::new("Rosa").unwrap(), "pw".to_owned())].into()),
    ];
    let asker: SocketAddr = "10.0.0.5:5000".parse().unwrap();
    for admission in admissions {
        let config = host_config_admitting(device, admission);
        let mut host = host_with_fixed_nonce(config);
        let secret_methods = Capabilities::AUTHENTICATION | Capabilities::USER_AUTHENTICATION;
        let invite = Command::Invitation(Invitation {
            capabilities: secret_methods,
            identity: identity("Other", "OTHER-1"),
        });
        host.on_udp_packet(asker, &udp_packet(&invite), now);
        let reply = commands(&host.next_transmit().unwrap().udp_packet);
        let who = match reply.as_slice() {
            [Command::InvitationReplyAccepted(i) | Command::InvitationReplyPending(i)] => *i,
            [Command::InvitationReplyAuthenticationRequired(c)] => c.identity,
            [Command::InvitationReplyUserAuthenticationRequired(c)] => c.identity,
            other => panic!("{other:?}"),
        };
        seen.push(("Reply", who));
    }
    assert_eq!(seen.len(), 6);
    for (what, who) in seen {
        assert_eq!(who, device, "{what} carries the device's identity");
    }
}

/// A Host that is asked again by a peer it already holds answers with its own
/// identity: a repeated Invitation, a repeated Invitation with Authentication
/// in a Session, and a repeated Invitation while the user is deciding.
/// Spec: m2-124/9#2
#[test]
fn a_repeated_invitation_is_answered_with_the_hosts_own_identity() {
    let now = Instant::from_micros(0);
    let device = identity("Workbench", "DEV-1");
    let invite = udp_packet(&Command::Invitation(Invitation {
        capabilities: Capabilities::empty(),
        identity: identity("Other", "OTHER-1"),
    }));
    let reply = |host: &mut Host, bytes: &[u8]| {
        host.on_udp_packet(PEER, bytes, now);
        let mut last = Vec::new();
        while let Some(t) = host.next_transmit() {
            last = commands(&t.udp_packet);
        }
        last
    };

    let mut open = host_with_fixed_nonce(host_config(device));
    open.on_udp_packet(PEER, &invite, now);
    while open.next_transmit().is_some() {}
    assert_eq!(
        reply(&mut open, &invite),
        [Command::InvitationReplyAccepted(device)]
    );
    let auth = udp_packet(&Command::InvitationWithAuthentication(Digest::new([0; 32])));
    assert_eq!(
        reply(&mut open, &auth),
        [Command::InvitationReplyAccepted(device)]
    );

    let config = host_config_admitting(device, Admission::Invitation);
    let mut confirming = host_with_fixed_nonce(config);
    confirming.on_udp_packet(PEER, &invite, now);
    while confirming.next_transmit().is_some() {}
    assert_eq!(
        reply(&mut confirming, &invite),
        [Command::InvitationReplyPending(device)]
    );
}

const PEER: SocketAddr = SocketAddr::new(
    std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, 5)),
    5000,
);

#[test]
fn a_host_takes_its_peers_in_ascending_address_order() {
    let now = Instant::from_micros(0);
    let mut host = host_taking(16);
    let mut peers: Vec<Peer> = [5, 2, 7, 0, 3, 6, 1, 4]
        .into_iter()
        .map(|i| {
            let tag = format!("C-{i}");
            peer(50_000 + i, &tag, &tag, now)
        })
        .collect();
    for p in &mut peers {
        p.client.connect(now);
    }
    pump(&mut host, &mut peers, now);
    let ascending: Vec<SocketAddr> = (0..8)
        .map(|i| SocketAddr::from(([10, 0, 0, 9], 50_000 + i)))
        .collect();
    assert_eq!(host.sessions().collect::<Vec<_>>(), ascending);
    // Every Session is due at once: one call sends to the peers in that order.
    let later = host.deadline().unwrap();
    host.on_timeout(later);
    let sent: Vec<SocketAddr> =
        std::iter::from_fn(|| host.next_transmit().map(|t| t.destination)).collect();
    assert_eq!(sent, ascending);
}

/// A Host going away ends the connection it has and the invitation it holds, each with a Bye for
/// Power Down, and takes no more.
///
/// Spec: m2-124/6.16#1
#[test]
fn a_host_powering_down_says_bye_to_every_peer() {
    let now = Instant::from_micros(0);
    let mut host = host_taking(4);
    let mut peers = [
        peer(50_001, "Laptop", "C-1", now),
        peer(50_002, "Tablet", "C-2", now),
    ];
    for peer in &mut peers {
        peer.client.connect(now);
    }
    pump(&mut host, &mut peers, now);
    assert_eq!(host.session_count(), 2);

    host.power_down(now);
    assert_eq!(sent(&mut host), [power_down_bye(), power_down_bye()]);
    for peer in &peers {
        assert_eq!(host.state(peer.addr), session::State::PendingBye);
    }
    // A later stranger is not taken.
    let mut late = self::peer(50_003, "Phone", "C-3", now);
    late.client.connect(now);
    host.on_udp_packet(
        late.addr,
        &late.client.next_transmit().unwrap().udp_packet,
        now,
    );
    assert_eq!(sent(&mut host), []);
    assert_eq!(host.session_count(), 2);
}

/// A driver written against [`Endpoint`] alone runs a Client and a Host: the connection opens,
/// and after `power_down` the other side is told Power Down (M2-124 section 6.16) and both ends
/// come to rest.
#[test]
fn a_driver_of_the_endpoint_trait_runs_and_powers_down_either_role() {
    fn carry(from: &mut impl Endpoint, to: &mut impl Endpoint, source: SocketAddr, now: Instant) {
        while let Some(sent) = from.next_transmit() {
            to.on_udp_packet(source, &sent.udp_packet, now);
        }
    }
    fn events(endpoint: &mut impl Endpoint) -> Vec<Event> {
        core::iter::from_fn(|| endpoint.next_event())
            .map(|arrival| arrival.event)
            .collect()
    }
    fn exchange(client: &mut impl Endpoint, host: &mut impl Endpoint, now: Instant) {
        for _ in 0..4 {
            carry(client, host, client_addr(), now);
            carry(host, client, host_addr(), now);
        }
    }
    let now = Instant::from_micros(0);
    let (client_down, host_down) = (false, true);
    for from_host in [client_down, host_down] {
        let mut host = host_with_fixed_nonce(host_config(identity("Studio", "HOST-1")));
        let mut client = peer(50000, "Laptop", "CLIENT-1", now).client;
        client.connect(now);
        exchange(&mut client, &mut host, now);
        assert!(!Endpoint::is_idle(&client) && !Endpoint::is_idle(&host));
        assert!(Endpoint::deadline(&client).is_some() && Endpoint::deadline(&host).is_some());
        assert_eq!(Endpoint::losses(&host), Losses::ZERO);
        events(&mut client);
        events(&mut host);
        let told = if from_host {
            Endpoint::power_down(&mut host, now);
            exchange(&mut client, &mut host, now);
            events(&mut client)
        } else {
            Endpoint::power_down(&mut client, now);
            exchange(&mut client, &mut host, now);
            events(&mut host)
        };
        assert!(matches!(
            told.as_slice(),
            [Event::Closed {
                ended_by: EndedBy::Remote,
                reason: MaybeReserved::Value(bye::Reason::PowerDown),
                ..
            }]
        ));
        assert!(Endpoint::is_idle(&client) && Endpoint::is_idle(&host));
    }
}

/// M2-124 section 5.1.1 recommends that a sender stay within 1400 bytes, and an endpoint takes
/// twice that. At 2800 bytes a packet is read, so its Ping is answered; one byte longer it is
/// refused whole and counted, by a Client and a Host alike.
/// Spec: m2-124/5.1.1#1
#[test]
fn a_udp_packet_past_the_size_an_endpoint_takes_is_refused_and_counted() {
    fn answers_and_refuses(endpoint: &mut impl Endpoint, from: SocketAddr) {
        let now = Instant::from_micros(0);
        let ping = |len: usize| {
            let mut payload = UdpPayloadBuilder::new();
            payload.push(&Command::Ping(PingId::new(7)));
            let mut udp_packet = payload.finish();
            udp_packet.resize(len, 0);
            udp_packet
        };
        endpoint.on_udp_packet(from, &ping(MAX_RECEIVED_PACKET_SIZE), now);
        assert!(endpoint.next_transmit().is_some());
        while endpoint.next_transmit().is_some() {}
        assert_eq!(endpoint.losses(), Losses::ZERO);
        endpoint.on_udp_packet(from, &ping(MAX_RECEIVED_PACKET_SIZE + 1), now);
        assert!(endpoint.next_transmit().is_none());
        assert_eq!(endpoint.losses(), Losses::refused(1));
    }
    assert_eq!(MAX_RECEIVED_PACKET_SIZE, 2800);
    answers_and_refuses(&mut host_taking(1), client_addr());
    answers_and_refuses(
        &mut peer(50000, "Laptop", "CLIENT-1", Instant::from_micros(0)).client,
        host_addr(),
    );
}
