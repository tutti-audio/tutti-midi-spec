use super::*;
use crate::Action;
use crate::device;
use crate::discovery;
use crate::discovery::ReceivableMaximumSysExMessageSize;
use crate::discovery::ReplyVersion2;
use crate::header::Destination;
use crate::header::DeviceId;
use crate::header::Header;
use crate::header::Muid;
use crate::management;
use crate::message;
use std::time::Duration;

/// Spec: m2-101/4.1#1, m2-101/5.5#1, m2-101/5.5#3, m2-101/5.5.4#3
#[test]
fn a_new_device_sends_a_discovery_from_its_muid_to_everyone_on_output_path_0() {
    // §4.1, §5.5, §5.5.4.
    let (device, actions, now) = device([OURS]);
    assert_eq!(device.muid(), Muid::new(OURS).unwrap());
    let [
        message::Message::Management(management::Message::Discovery(management::Discovery {
            header,
            data,
        })),
    ] = sent(&actions)[..]
    else {
        panic!("one Discovery, got {actions:?}");
    };
    assert_eq!(header.source, Muid::new(OURS).unwrap());
    assert_eq!(header.device_id, DeviceId::FunctionBlock);
    assert_eq!(data.output_path_id, Some(U7::new(0).unwrap()));
    assert_eq!(
        data.receivable_maximum_sysex_message_size,
        ReceivableMaximumSysExMessageSize::new(512).unwrap()
    );
    assert_eq!(
        sent(&actions)[0].destination(),
        Destination::Broadcast,
        "§3.3.3"
    );
    assert_eq!(device.deadline(), Some(now + discovery::TIMEOUT));
}

/// Spec: m2-101/5.5.5#1
#[test]
fn the_discovery_window_is_three_seconds_and_closes_once() {
    // §5.5.5: at least 3 seconds.
    let (mut device, _, now) = device([OURS]);
    assert_eq!(discovery::TIMEOUT, Duration::from_secs(3));
    assert!(
        collected(|out| device.on_timeout(now + discovery::TIMEOUT - Duration::from_millis(1), out))
            .is_empty()
    );
    assert_eq!(
        collected(|out| device.on_timeout(now + discovery::TIMEOUT, out)),
        vec![Action::Event(device::Event::DiscoveryTimeout)]
    );
    assert!(collected(|out| device.on_timeout(now + 2 * discovery::TIMEOUT, out)).is_empty());
    assert_eq!(device.deadline(), None);
}

#[test]
fn a_reply_to_our_discovery_finds_the_peer() {
    let (mut device, _, now) = device([OURS]);
    let actions = collected(|out| device.on_message(&reply(PEER, OURS, None), now, out));
    assert_eq!(
        actions,
        vec![Action::Event(device::Event::Discovered(
            Muid::new(PEER).unwrap()
        ))]
    );
    let peer = device.peer(Muid::new(PEER).unwrap()).expect("found");
    assert_eq!(peer.discovery().function_block(), None);
    assert_eq!(peer.discovery().identity, identity());
    assert_eq!(peer.product_instance_id(), None);
}

#[test]
fn a_reply_to_another_muid_is_not_ours() {
    let (mut device, _, now) = device([OURS]);
    assert!(collected(|out| device.on_message(&reply(PEER, OTHER, None), now, out)).is_empty());
    assert_eq!(device.peers().count(), 0);
}

/// Spec: m2-101/5.9.2#1, m2-101/3.3.2#1
#[test]
fn two_replies_with_one_muid_in_a_round_are_a_collision_invalidated_and_dropped() {
    // §5.9.2.
    let (mut device, _, now) = device([OURS]);
    collected(|out| device.on_message(&reply(PEER, OURS, None), now, out));
    let actions = collected(|out| device.on_message(&reply(PEER, OURS, None), now, out));
    let [
        message::Message::Management(management::Message::InvalidateMuid(
            management::InvalidateMuid { header, target },
        )),
    ] = sent(&actions)[..]
    else {
        panic!("an Invalidate MUID, got {actions:?}");
    };
    assert_eq!(
        (header.source, *target),
        (Muid::new(OURS).unwrap(), Muid::new(PEER).unwrap())
    );
    assert!(actions.contains(&Action::Event(device::Event::Invalidated(
        Muid::new(PEER).unwrap()
    ))));
    assert!(device.peer(Muid::new(PEER).unwrap()).is_none());
    // A third one is still a collision, not a fresh find.
    let again = collected(|out| device.on_message(&reply(PEER, OURS, None), now, out));
    assert_eq!(sent(&again).len(), 1);
    assert!(device.peer(Muid::new(PEER).unwrap()).is_none());
}

/// Spec: m2-101/4.1#2, m2-101/5.6#1, m2-101/5.6.1#1, m2-101/1.5.1#1, m2-101/1.5.1#2, m2-101/2.2#1,
/// m2-101/5.6#2, m2-102/1.3.1#1, m2-102/1.3.1#2
#[test]
fn a_discovery_is_answered_to_its_sender_echoing_the_output_path_with_no_function_block() {
    // §4.1, §5.6, §5.6.1, §5.6.2.
    let (mut device, _, now) = device([OURS]);
    let actions = collected(|out| device.on_message(&discovery(PEER, 9), now, out));
    let [
        message::Message::Management(management::Message::ReplyToDiscovery(
            management::ReplyToDiscovery {
                header,
                destination,
                data,
            },
        )),
    ] = sent(&actions)[..]
    else {
        panic!("a reply, got {actions:?}");
    };
    assert_eq!(header.source, Muid::new(OURS).unwrap());
    assert_eq!(*destination, Muid::new(PEER).unwrap());
    assert_eq!(
        data.version_2,
        Some(ReplyVersion2 {
            output_path_id: U7::new(9).unwrap(),
            function_block: None
        })
    );
    assert_eq!(device.muid(), Muid::new(OURS).unwrap());
}

/// Spec: m2-101/5.9.1#1, m2-101/5.9.1#4, m2-101/5.9.1#5
#[test]
fn a_discovery_with_our_muid_is_answered_by_option_b() {
    // §5.9.1 Option B: Invalidate the duplicate, change our MUID, discover again.
    let (mut device, _, now) = device([OURS, 0x0500_0005]);
    let later = now + Duration::from_secs(1);
    let actions = collected(|out| device.on_message(&discovery(OURS, 0), later, out));
    assert_eq!(device.muid(), Muid::new(0x0500_0005).unwrap());
    assert_eq!(
        actions[0],
        Action::Event(device::Event::MuidChanged {
            old: Muid::new(OURS).unwrap(),
            new: Muid::new(0x0500_0005).unwrap()
        })
    );
    let sent = sent(&actions);
    let [
        message::Message::Management(management::Message::InvalidateMuid(
            management::InvalidateMuid { header, target },
        )),
        message::Message::Management(management::Message::Discovery(management::Discovery {
            header: Header { source, .. },
            ..
        })),
    ] = sent[..]
    else {
        panic!("an Invalidate then a Discovery, got {actions:?}");
    };
    assert_eq!(*target, Muid::new(OURS).unwrap());
    assert_eq!(header.source, Muid::new(0x0500_0005).unwrap());
    assert_eq!(*source, Muid::new(0x0500_0005).unwrap());
    assert!(
        !sent.iter().any(|m| matches!(
            m,
            message::Message::Management(management::Message::ReplyToDiscovery(
                management::ReplyToDiscovery { .. }
            ))
        )),
        "Option A's reply is not sent"
    );
    assert_eq!(device.deadline(), Some(later + discovery::TIMEOUT));
}

/// A Reply from our MUID to our MUID answers our Discovery from a device that
/// drew our MUID (§5.9.1): this device never answers itself.
/// Spec: m2-101/5.9.1#5
#[test]
fn a_reply_from_our_muid_to_us_is_a_collision_on_us() {
    let (mut device, _, now) = device([OURS]);
    let actions = collected(|out| device.on_message(&reply(OURS, OURS, None), now, out));
    assert!(
        matches!(actions[0], Action::Event(device::Event::MuidChanged { old, .. }) if old == Muid::new(OURS).unwrap())
    );
    assert_ne!(device.muid(), Muid::new(OURS).unwrap());
    assert_eq!(device.peers().count(), 0);
}

/// Spec: m2-101/5.9#1, m2-101/5.9#2, m2-101/5.9#4, m2-101/5.9.1#6, m2-101/5.9.2#2, m2-101/5.5#5
#[test]
fn an_invalidate_of_our_muid_ends_everything_changes_it_and_discovers_again_without_replying() {
    // §5.9: terminate transactions, new MUID, no reply, new Discovery.
    let (mut device, _, now) = device([OURS]);
    collected(|out| device.on_message(&reply(PEER, OURS, None), now, out));
    let actions = collected(|out| device.on_message(&invalidate(OTHER, OURS), now, out));
    assert!(
        matches!(actions[0], Action::Event(device::Event::MuidChanged { old, new }) if old == Muid::new(OURS).unwrap() && new != old)
    );
    assert!(actions.contains(&Action::Event(device::Event::Invalidated(
        Muid::new(PEER).unwrap()
    ))));
    let sent = sent(&actions);
    assert_eq!(sent.len(), 1, "only the new Discovery: {actions:?}");
    assert!(
        matches!(sent[0], message::Message::Management(management::Message::Discovery(management::Discovery { header, .. })) if header.source == device.muid())
    );
    assert_eq!(device.peers().count(), 0);
}

/// Spec: m2-101/5.9#3
#[test]
fn an_invalidate_of_a_peer_discards_it_and_sends_nothing() {
    let (mut device, _, now) = device([OURS]);
    collected(|out| device.on_message(&reply(PEER, OURS, None), now, out));
    let actions = collected(|out| device.on_message(&invalidate(OTHER, PEER), now, out));
    assert_eq!(
        actions,
        vec![Action::Event(device::Event::Invalidated(
            Muid::new(PEER).unwrap()
        ))]
    );
    assert!(device.peer(Muid::new(PEER).unwrap()).is_none());
    // A MUID nobody here knows changes nothing.
    assert!(
        collected(|out| device.on_message(&invalidate(OTHER, 0x0600_0006), now, out)).is_empty()
    );
    assert_eq!(device.muid(), Muid::new(OURS).unwrap());
}

/// M2-101 §5.5 p.27: Discovery may be sent on various events, among them the user selecting
/// MIDI-CI Start.
///
/// Spec: m2-101/5.5#2, m2-101/5.5#4, m2-101/5.9.1#7, m2-101/5.9.2#3
#[test]
fn discovery_is_sent_again_when_the_application_asks() {
    let (mut device, first, now) = device([OURS]);
    device.on_message(&reply(PEER, OURS, None), now, &mut Vec::new());
    let later = now + discovery::TIMEOUT;
    device.on_timeout(later, &mut Vec::new());

    let mut actions = Vec::new();
    assert_eq!(device.discover(later, &mut actions), Ok(()));
    assert_eq!(
        sent(&actions),
        sent(&first),
        "the same Discovery, same MUID"
    );
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(device.deadline(), Some(later + discovery::TIMEOUT));
    assert_eq!(device.peers().count(), 1, "a found peer is kept");

    // Its Reply to the new Discovery is not a second one of the first: no collision.
    let actions = collected(|out| device.on_message(&reply(PEER, OURS, None), later, out));
    assert_eq!(
        actions,
        vec![Action::Event(device::Event::Discovered(
            Muid::new(PEER).unwrap()
        ))]
    );
}

#[test]
fn discovery_is_not_sent_again_while_its_window_is_open() {
    let (mut device, _, now) = device([OURS]);
    let early = now + discovery::TIMEOUT - Duration::from_millis(1);
    let mut actions = Vec::new();
    assert_eq!(
        device.discover(early, &mut actions),
        Err(DiscoveryPendingError)
    );
    assert!(actions.is_empty(), "{actions:?}");
    assert_eq!(device.deadline(), Some(now + discovery::TIMEOUT));
    // At the end of the window the old round ends, whether or not `on_timeout` was
    // called, and the new one begins.
    assert_eq!(
        device.discover(now + discovery::TIMEOUT, &mut actions),
        Ok(())
    );
    assert_eq!(
        actions[0],
        Action::Event(device::Event::DiscoveryTimeout),
        "{actions:?}"
    );
    assert_eq!(sent(&actions).len(), 1);
}

#[test]
fn the_peers_of_an_earlier_round_count_towards_the_bound() {
    let (mut device, _, now) = device_with([OURS], 1, |builder| builder);
    device.on_message(&reply(PEER, OURS, None), now, &mut Vec::new());
    let later = now + discovery::TIMEOUT;
    device.discover(later, &mut Vec::new()).unwrap();
    let actions = collected(|out| device.on_message(&reply(OTHER, OURS, None), later, out));
    assert!(actions.is_empty(), "{actions:?}");
    assert_eq!(device.peers().count(), 1);
    assert_eq!(device.losses(), Losses::lost(1));
}
