use super::*;
use crate::Action;
use crate::profile_configuration;

#[test]
fn an_offered_profile_is_answered_and_a_peers_switch_is_told_to_the_caller() {
    use super::super::super::{ProfileChannels, ProfileOffer, ProfileOfferEntry};
    let channel = CiDeviceId::Channel(tutti_midi1::MidiChannel::new(2).unwrap());
    let (mut device, _, now) = device([OURS]);
    let offer = ProfileOffer::try_from(vec![(
        channel,
        piano(),
        ProfileOfferEntry::new(ProfileChannels::new(1).unwrap()),
    )])
    .unwrap();
    let added = collected(|out| device.offer_profiles(&offer, out));
    let [
        CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileAdded(
            profile_configuration::ProfileAdded { header, profile },
        )),
    ] = sent(&added)[..]
    else {
        panic!("an Added Report, got {added:?}");
    };
    assert_eq!((header.device_id, *profile), (channel, piano()));
    assert!(collected(|out| device.offer_profiles(&offer, out)).is_empty());

    let inquiry = on(
        CiDeviceId::FunctionBlock,
        PEER,
        OURS,
        |header, destination| {
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileInquiry(
                profile_configuration::ProfileInquiry {
                    header,
                    destination,
                },
            ))
        },
    );
    let replies = collected(|out| device.on_message(&inquiry, now, out));
    assert_eq!(
        sent(&replies).len(),
        2,
        "Channel 2, then the Function Block"
    );

    let set = on(channel, PEER, OURS, |header, destination| {
        CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
            profile_configuration::SetProfileOn {
                source: header.source,
                destination,
                format: ProfileFormat::current(target_at(channel, 1)),
                profile: piano(),
            },
        ))
    });
    let actions = collected(|out| device.on_message(&set, now, out));
    assert!(matches!(
        actions[..],
        [
            Action::Send(CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileEnabled(
                    profile_configuration::ProfileEnabled { .. }
                )
            )),
            Action::Event(CiEvent::ProfileSwitched {
                state: ProfileState::Enabled,
                ..
            })
        ]
    ));
}
