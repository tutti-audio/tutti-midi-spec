use super::*;
use crate::Action;
use crate::device;
use crate::header::Muid;
use crate::management;
use crate::message;
use crate::message::Decoded;
use crate::process_inquiry::ReportScope;
use std::time::Duration;

/// The Responder shall NAK a Channel not in use, Status 0x03.
///
/// Spec: m2-101/9.5#1
#[test]
fn a_report_for_a_channel_not_in_use_is_refused_with_status_3_on_that_channel() {
    let (device, _, _) = device([OURS]);
    let peer = Muid::new(PEER).unwrap();
    let scope = ReportScope::empty(crate::testing::channel(4));
    let message::Message::Management(management::Message::Nak(management::Nak {
        header,
        destination,
        nak,
    })) = device.nak_message_report_inquiry(peer, scope)
    else {
        panic!("a NAK");
    };
    assert_eq!(header.device_id, crate::testing::channel(4));
    assert_eq!(header.source, Muid::new(OURS).unwrap());
    assert_eq!(destination, peer);
    assert_eq!(nak.original_transaction_sub_id2.get(), 0x42);
    assert_eq!(nak.status.code().get(), 0x03);
}

#[test]
fn replies_past_the_peer_limit_are_refused_and_counted() {
    let (mut device, _, now) = device_with([OURS], 2, |builder| builder);
    for from in [0x100, 0x101] {
        let actions = collected(|out| device.on_message(&reply(from, OURS, None), now, out));
        assert_eq!(
            actions,
            [Action::Event(device::Event::Discovered(
                Muid::new(from).unwrap()
            ))]
        );
    }
    assert_eq!(device.losses(), Losses::ZERO);
    for from in [0x102, 0x103] {
        assert!(collected(|out| device.on_message(&reply(from, OURS, None), now, out)).is_empty());
    }
    assert_eq!(device.peers().count(), 2);
    assert_eq!(device.losses(), Losses::lost(2));
    // A second Reply of a peer already kept is still a collision (§5.9.2).
    let actions = collected(|out| device.on_message(&reply(0x100, OURS, None), now, out));
    assert!(actions.contains(&Action::Event(device::Event::Invalidated(
        Muid::new(0x100).unwrap()
    ))));
}

#[test]
fn a_new_muid_is_never_the_old_one_a_peer_or_reserved() {
    // Draws: ours, then the same again, a reserved one, the broadcast value, the
    // peer's, and finally a good one.
    let (mut device, _, now) = device([
        OURS,
        OURS,
        0x0FFF_FF10,
        Muid::BROADCAST_RAW,
        PEER,
        0x0700_0007,
    ]);
    collected(|out| device.on_message(&reply(PEER, OURS, None), now, out));
    collected(|out| device.on_message(&invalidate(OTHER, OURS), now, out));
    assert_eq!(device.muid(), Muid::new(0x0700_0007).unwrap());
}

/// Appendix A.1.1: a Thru or merge loops this device's own Discovery back, under
/// its MUID and with the body it sent. That is an echo, not a collision: nothing
/// is sent, the MUID stays, and nothing is replies (it would answer itself).
#[test]
fn our_own_discovery_looped_back_is_an_echo_not_a_collision() {
    let (mut device, started, now) = device([OURS]);
    let [
        message::Message::Management(management::Message::Discovery(management::Discovery {
            ..
        })),
    ] = sent(&started)[..]
    else {
        panic!("a Discovery at start, got {started:?}");
    };
    let echo = Decoded::Message(sent(&started)[0].clone());
    let actions = collected(|out| device.on_message(&echo, now + Duration::from_millis(5), out));
    assert!(actions.is_empty(), "an echo is ignored, got {actions:?}");
    assert_eq!(device.muid(), Muid::new(OURS).unwrap());
}

/// The same echo of a Reply: this device's answer to a peer comes back addressed
/// to the peer, which is not a collision on us.
#[test]
fn our_own_reply_looped_back_is_an_echo_not_a_collision() {
    let (mut device, _, now) = device([OURS]);
    let replies = collected(|out| device.on_message(&discovery(PEER, 3), now, out));
    let [
        message::Message::Management(management::Message::ReplyToDiscovery(
            management::ReplyToDiscovery { .. },
        )),
    ] = sent(&replies)[..]
    else {
        panic!("a Reply to the peer, got {replies:?}");
    };
    let echo = Decoded::Message(sent(&replies)[0].clone());
    let actions = collected(|out| device.on_message(&echo, now + Duration::from_millis(5), out));
    assert!(actions.is_empty(), "an echo is ignored, got {actions:?}");
    assert_eq!(device.muid(), Muid::new(OURS).unwrap());
}
