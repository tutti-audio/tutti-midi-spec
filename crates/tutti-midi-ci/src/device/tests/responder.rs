use super::*;
use crate::Action;
use crate::device;
use crate::header::DeviceId;
use crate::header::Header;
use crate::message;
use crate::profile_configuration;

#[test]
fn an_offered_profile_is_answered_and_a_peers_switch_is_told_to_the_caller() {
    use crate::profile_configuration::responder::SupportedProfile;
    let channel = DeviceId::Channel(tutti_midi1::MidiChannel::new(2).unwrap());
    let (mut device, _, now) = device([OURS]);
    let offer = profile_configuration::responder::SupportedProfiles::try_from(vec![(
        channel,
        piano(),
        SupportedProfile::new(profile_configuration::NumberOfChannels::new(1).unwrap()),
    )])
    .unwrap();
    let added = collected(|out| device.set_supported_profiles(&offer, out));
    let [
        message::Message::ProfileConfiguration(profile_configuration::Message::AddedReport(
            profile_configuration::AddedReport { header, profile },
        )),
    ] = sent(&added)[..]
    else {
        panic!("an Added Report, got {added:?}");
    };
    assert_eq!((header.device_id, *profile), (channel, piano()));
    assert!(collected(|out| device.set_supported_profiles(&offer, out)).is_empty());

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
    let replies = collected(|out| device.on_message(&inquiry, now, out));
    assert_eq!(
        sent(&replies).len(),
        2,
        "Channel 2, then the Function Block"
    );

    let set = decoded_from(channel, PEER, OURS, |header, destination| {
        message::Message::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
            profile_configuration::SetProfileOn {
                header: Header {
                    device_id: channel,
                    ..header
                },
                destination,
                channels: Some(target_at(channel, 1).channels()),
                profile: piano(),
            },
        ))
    });
    let actions = collected(|out| device.on_message(&set, now, out));
    assert!(matches!(
        actions[..],
        [
            Action::Send(message::Message::ProfileConfiguration(
                profile_configuration::Message::EnabledReport(
                    profile_configuration::EnabledReport { .. }
                )
            )),
            Action::Event(device::Event::SetProfile {
                state: profile_configuration::State::Enabled,
                ..
            })
        ]
    ));
}
