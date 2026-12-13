//! Several Clients on one Host (M2-124 section 8) and one device in both
//! roles (section 9), over the simulated network.

use std::net::SocketAddr;
use std::num::NonZeroUsize;
use tutti_ump::Instant;

use crate::{
    Admission, AuthMethods, Bye, ByeReason, Client, Command, Commands, Credentials,
    DatagramBuilder, Digest, Event, Host, Invitation, PingId, SessionState, Username,
    identity_from_txt, txt_properties,
};

use crate::tests::sim::{
    host_addr, host_config, host_of, identity, max_queued_events, session_config,
};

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

/// Moves datagrams between the Host and its Clients until none is queued.
fn pump(host: &mut Host, peers: &mut [Peer], now: Instant) {
    loop {
        let mut moved = false;
        for p in peers.iter_mut() {
            while let Some(t) = p.client.next_transmit() {
                moved = true;
                host.on_message(p.addr, &t.datagram, now);
            }
        }
        while let Some(t) = host.next_transmit() {
            moved = true;
            if let Some(p) = peers.iter_mut().find(|p| p.addr == t.to) {
                p.client.on_message(host_addr(), &t.datagram, now);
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
    host_of(config)
}

fn datagram(command: &Command) -> Vec<u8> {
    let mut b = DatagramBuilder::new();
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
            .all(|p| p.client.state() == SessionState::Established)
    );
    assert_eq!(host.session_count(), 3);
    // Data to one Client reaches that Client alone.
    let note = crate::tests::sim::note_on(60);
    host.send(now, peers[1].addr, &[note]).unwrap();
    pump(&mut host, &mut peers, now);
    let mut received = Vec::new();
    for p in &mut peers {
        let mut umps = 0;
        while let Some(e) = p.client.next_event() {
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
    let mut config = host_config(identity("Studio", "HOST-1"));
    config = config.admission(Admission::Confirm);
    let mut host = host_of(config);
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
    assert_eq!(peers[0].client.state(), SessionState::Established);
    assert_eq!(peers[1].client.state(), SessionState::PendingInvitation);
    assert_eq!(host.sessions().count(), 2, "one established, one pending");

    host.close(now, peers[0].addr, ByeReason::PowerDown);
    pump(&mut host, &mut peers, now);
    assert_eq!(host.sessions().collect::<Vec<_>>(), [peers[1].addr]);
}

/// Spec: m2-124/8#2, m2-124/8#3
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
            SessionState::Established,
            SessionState::Established,
            SessionState::Idle
        ]
    );
    assert_eq!(host.session_count(), 2);
    // The limit is on concurrent Sessions: one that ends makes room.
    peers[0].client.close(now, ByeReason::UserTerminatedSession);
    pump(&mut host, &mut peers, now);
    assert_eq!(host.session_count(), 1);
    peers[2].client.connect(now);
    pump(&mut host, &mut peers, now);
    assert_eq!(peers[2].client.state(), SessionState::Established);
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
    host.on_message(stranger, &datagram(&Command::Ping(PingId::new(7))), now);
    let reply = host.next_transmit().expect("the Ping is answered");
    assert_eq!(reply.to, stranger);
    assert_eq!(
        commands(&reply.datagram),
        [Command::PingReply(PingId::new(7))]
    );
    assert_eq!(host.session_count(), 1, "the Ping opens no Session");

    // The same Client's Invitation is refused: the Ping got no Session.
    let invitation = Command::Invitation(Invitation {
        methods: AuthMethods::empty(),
        identity: identity("Late", "LATE-1"),
    });
    host.on_message(stranger, &datagram(&invitation), now);
    let refusal = host.next_transmit().unwrap();
    assert_eq!(
        commands(&refusal.datagram),
        [Command::Bye(Box::new(Bye::new(
            ByeReason::TooManyOpenedSessions
        )))]
    );
    host.on_message(stranger, &datagram(&Command::Ping(PingId::new(8))), now);
    let again = host.next_transmit().unwrap();
    assert_eq!(
        commands(&again.datagram),
        [Command::PingReply(PingId::new(8))]
    );
}

/// A device that is a Host and a Client for one UMP Endpoint hands each role
/// the one identity; the TXT record, the Invitation and every Invitation Reply
/// carry it, and a Host that Client invites reads the Host's TXT identity back
/// from it.
/// Spec: m2-124/9#2, m2-124/9#3, m2-124/6.5#7, m2-124/6.5#9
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
    let invitation = commands(&client.next_transmit().unwrap().datagram);
    let [Command::Invitation(inv)] = invitation.as_slice() else {
        panic!("{invitation:?}")
    };
    seen.push(("Invitation", inv.identity));

    let admissions = [
        Admission::Open,
        Admission::Confirm,
        Admission::SharedSecret("pw".into()),
        Admission::Users(vec![(Username::new("Rosa").unwrap(), "pw".to_owned())].into()),
    ];
    let asker: SocketAddr = "10.0.0.5:5000".parse().unwrap();
    for admission in admissions {
        let mut config = host_config(device);
        config = config.admission(admission);
        let mut host = host_of(config);
        let secret_methods = AuthMethods::SHARED_SECRET | AuthMethods::USER;
        let invite = Command::Invitation(Invitation {
            methods: secret_methods,
            identity: identity("Other", "OTHER-1"),
        });
        host.on_message(asker, &datagram(&invite), now);
        let reply = commands(&host.next_transmit().unwrap().datagram);
        let who = match reply.as_slice() {
            [Command::Accepted(i) | Command::Pending(i)] => *i,
            [Command::AuthRequired(c)] => c.identity,
            [Command::UserAuthRequired(c)] => c.identity,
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
    let invite = datagram(&Command::Invitation(Invitation {
        methods: AuthMethods::empty(),
        identity: identity("Other", "OTHER-1"),
    }));
    let reply = |host: &mut Host, bytes: &[u8]| {
        host.on_message(PEER, bytes, now);
        let mut last = Vec::new();
        while let Some(t) = host.next_transmit() {
            last = commands(&t.datagram);
        }
        last
    };

    let mut open = host_of(host_config(device));
    open.on_message(PEER, &invite, now);
    while open.next_transmit().is_some() {}
    assert_eq!(reply(&mut open, &invite), [Command::Accepted(device)]);
    let auth = datagram(&Command::InvitationWithAuth(Digest::new([0; 32])));
    assert_eq!(reply(&mut open, &auth), [Command::Accepted(device)]);

    let mut config = host_config(device);
    config = config.admission(Admission::Confirm);
    let mut confirming = host_of(config);
    confirming.on_message(PEER, &invite, now);
    while confirming.next_transmit().is_some() {}
    assert_eq!(reply(&mut confirming, &invite), [Command::Pending(device)]);
}

const PEER: SocketAddr = SocketAddr::new(
    std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, 5)),
    5000,
);
