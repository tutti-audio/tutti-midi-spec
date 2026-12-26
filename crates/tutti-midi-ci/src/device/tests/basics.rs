use super::*;
use crate::device::{self, CategoriesError};
use crate::management;
use crate::message;
use tutti_midi_testing::collected;

fn block(n: u8) -> function_block::Number {
    function_block::Number::new(n).unwrap()
}

/// M2-101 §3.3.2: a Function Block that moves gives up its MUID, takes a new one and looks for
/// devices again, and the Endpoint then tells of the block (§3.3.1).
///
/// Spec: m2-101/3.3.2#2, m2-101/3.3.2#3, m2-101/3.3.1#5, m2-101/5.3#3
#[test]
fn invalidating_a_muid_sends_invalidate_then_discovers_under_a_new_one() {
    let (mut device, _, now) = device_with([OURS, 0x0700_0007], MAX_PEERS, |builder| {
        builder.function_block(block(2))
    });
    collected(|out| device.on_message(&reply(PEER, OURS, None), now, out));
    let actions = collected(|out| device.invalidate_muid(now, out));
    let old = Muid::new(OURS).unwrap();
    let new = Muid::new(0x0700_0007).unwrap();
    assert_eq!(
        actions[..3],
        [
            Action::Event(device::Event::MuidChanged { old, new }),
            Action::Event(device::Event::FunctionBlockInfoDue(block(2))),
            Action::Event(device::Event::Invalidated(Muid::new(PEER).unwrap())),
        ]
    );
    let sent: Vec<_> = actions.iter().filter_map(Action::message).collect();
    let [
        message::Message::Management(management::Message::InvalidateMuid(invalidate)),
        message::Message::Management(management::Message::Discovery(discovery)),
    ] = sent[..]
    else {
        panic!("an Invalidate MUID, then a Discovery: {sent:?}");
    };
    assert_eq!((invalidate.header.source, invalidate.target), (new, old));
    assert_eq!(discovery.header.source, new);
    assert_eq!(device.peers().count(), 0);
    assert!(device.deadline().is_some());
}

/// A device that speaks for no Function Block has no Function Block Info to send.
#[test]
fn a_device_with_no_function_block_has_no_block_information_to_send() {
    let (mut device, _, now) = device([OURS]);
    let actions = collected(|out| device.invalidate_muid(now, out));
    assert!(!actions.iter().any(|action| matches!(
        action,
        Action::Event(device::Event::FunctionBlockInfoDue(_))
    )));
}

fn path_of(actions: &[Action<device::Event>]) -> Option<U7> {
    actions
        .iter()
        .filter_map(Action::message)
        .find_map(|message| match message {
            message::Message::Management(management::Message::Discovery(discovery)) => {
                discovery.data.output_path_id
            }
            _ => None,
        })
}

/// M2-101 §5.5.4: each output has its own Output Path ID and keeps it.
///
/// Spec: m2-101/5.5.4#1, m2-101/5.5.4#2
#[test]
fn every_discovery_of_a_device_carries_the_output_path_it_was_given() {
    let seven = U7::new(7).unwrap();
    let (mut device, started, now) =
        device_with([OURS], MAX_PEERS, |builder| builder.output_path(seven));
    assert_eq!(path_of(&started), Some(seven));
    let later = device.deadline().unwrap();
    let again = collected(|out| device.discover(later, out).unwrap());
    assert_eq!(path_of(&again), Some(seven));
    let renewed = collected(|out| device.invalidate_muid(now, out));
    assert_eq!(path_of(&renewed), Some(seven));
}

/// M2-101 Appendix F: 128 bytes at least, 512 with Profile Configuration or Property Exchange;
/// every device answers Discovery and Invalidate MUID and can send a NAK.
///
/// Spec: m2-101/f#2, m2-101/5.5.3#2
#[test]
fn the_smallest_device_meets_the_general_requirements() {
    let size = |bytes| ReceivableMaximumSysExMessageSize::new(bytes).unwrap();
    let small = || Device::builder(identity(), size(128), MAX_PEERS);
    for categories in [
        Categories::PROFILE_CONFIGURATION,
        Categories::PROPERTY_EXCHANGE,
    ] {
        assert_eq!(
            small().categories(categories).unwrap_err(),
            CategoriesError::TooSmall { size: size(128) }
        );
        let large = Device::builder(identity(), size(512), MAX_PEERS);
        assert!(large.categories(categories).is_ok());
    }
    assert!(small().categories(Categories::PROCESS_INQUIRY).is_ok());

    let now = Instant::from_micros(0);
    let mut next_muid = OURS;
    let entropy = move || {
        next_muid += 1;
        next_muid
    };
    let mut device = small().start(entropy, now, &mut Vec::new());
    let own_muid = device.muid().get();
    let answered = collected(|out| device.on_message(&discovery(PEER, 0), now, out));
    assert!(matches!(
        answered[0].message(),
        Some(message::Message::Management(
            management::Message::ReplyToDiscovery(_)
        ))
    ));
    let endpoint = decoded_from(
        DeviceId::FunctionBlock,
        PEER,
        own_muid,
        |header, destination| {
            message::Message::Management(management::Message::EndpointInquiry(
                management::EndpointInquiry {
                    header,
                    destination,
                    status: management::endpoint::Status::ProductInstanceId,
                },
            ))
        },
    );
    let refused = collected(|out| device.on_message(&endpoint, now, out));
    assert!(matches!(
        refused[0].message(),
        Some(message::Message::Management(management::Message::Nak(_)))
    ));
    collected(|out| device.on_message(&invalidate(PEER, own_muid), now, out));
    assert_ne!(device.muid().get(), own_muid);
}

/// M2-105 §3.2: the ids other parts of a device report are those its Discovery sends.
///
/// Spec: m2-105/3.2#3
#[test]
fn the_identity_of_a_device_is_the_one_its_discovery_sends() {
    let (device, started, _) = device([OURS]);
    let Some(message::Message::Management(management::Message::Discovery(discovery))) =
        started[0].message()
    else {
        panic!("a Discovery");
    };
    assert_eq!(device.identity(), discovery.data.identity);
}
