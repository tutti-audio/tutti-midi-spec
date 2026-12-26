use super::*;
use crate::discovery::Categories;
use crate::header::Muid;
use crate::message;
use crate::profile_configuration::Lists;
use crate::{management, profile_configuration};

fn discovery_of(actions: &[Action<device::Event>]) -> &management::Discovery {
    let [
        message::Message::Management(management::Message::Discovery(discovery)),
        ..,
    ] = sent(actions)[..]
    else {
        panic!("a Discovery first, got {actions:?}");
    };
    discovery
}

/// M2-101 §3.1, §3.3.1: every Function Block or Group Terminal Block is its own device with its
/// own MUID, made new at each start from the entropy given, so it does not come back at a
/// restart, and kept until an Invalidate MUID names it.
///
/// Spec: m2-101/3.1#2, m2-101/3.1.1#1, m2-101/3.3.1#1, m2-101/3.3.1#2, m2-101/3.3.1#4
#[test]
fn each_start_draws_its_own_muid_and_keeps_it() {
    // Two blocks of one product, then the first again after a restart.
    let (mut first, _, now) = device([OURS]);
    let (second, _, _) = device([OTHER]);
    let (restarted, _, _) = device([PEER]);
    assert_eq!(first.muid(), Muid::new(OURS).unwrap());
    assert_eq!(second.muid(), Muid::new(OTHER).unwrap());
    assert_eq!(restarted.muid(), Muid::new(PEER).unwrap());

    let messages = [discovery(PEER, 0), reply(PEER, OURS, None)];
    for message in messages {
        first.on_message(&message, now, &mut Vec::new());
    }
    first.on_timeout(now + crate::discovery::TIMEOUT, &mut Vec::new());
    assert_eq!(first.muid(), Muid::new(OURS).unwrap());
    first.on_message(&invalidate(PEER, OURS), now, &mut Vec::new());
    assert_ne!(first.muid(), Muid::new(OURS).unwrap());
}

/// M2-101 §5.5.2: a device that declares no Category at all still answers the Management
/// Messages.
///
/// Spec: m2-101/5.5.2#1
#[test]
fn a_device_of_no_category_answers_the_management_messages() {
    let (mut device, actions, now) = device([OURS]);
    assert_eq!(discovery_of(&actions).data.categories, Categories::empty());
    let actions = collected(|out| device.on_message(&discovery(PEER, 0), now, out));
    assert!(matches!(
        sent(&actions)[..],
        [message::Message::Management(
            management::Message::ReplyToDiscovery(_)
        )]
    ));
    let actions = collected(|out| device.on_message(&invalidate(PEER, OURS), now, out));
    assert_ne!(discovery_of(&actions).header.source.get(), OURS);
}

/// M2-101 §7.13: a device with no Profiles does not declare Profile Configuration, and one that
/// has, for now, none replies with two empty lists.
///
/// Spec: m2-101/7.13#1, m2-101/7.13#4
#[test]
fn a_device_with_no_profiles_says_so() {
    let (mut device, actions, now) = device([OURS]);
    assert!(
        !discovery_of(&actions)
            .data
            .categories
            .contains(Categories::PROFILE_CONFIGURATION)
    );

    let offer = SupportedProfiles::try_from(vec![(
        DeviceId::FunctionBlock,
        piano(),
        SupportedProfile::new(NumberOfChannels::BY_ADDRESS),
    )])
    .unwrap();
    device.set_supported_profiles(&offer, &mut Vec::new());
    device.set_supported_profiles(&SupportedProfiles::default(), &mut Vec::new());
    let inquiry = decoded_from(
        DeviceId::FunctionBlock,
        PEER,
        OURS,
        |header, destination| {
            message::Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
                profile_configuration::Inquiry {
                    header,
                    destination,
                },
            ))
        },
    );
    let actions = collected(|out| device.on_message(&inquiry, now, out));
    let [message::Message::ProfileConfiguration(profile_configuration::Message::Reply(reply))] =
        sent(&actions)[..]
    else {
        panic!("one Reply, got {actions:?}");
    };
    assert_eq!(reply.profiles, Lists::none());
}
