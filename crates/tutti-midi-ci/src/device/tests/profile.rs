use super::*;
use crate::header::Destination;
use crate::header::DeviceId;
use crate::header::Header;
use crate::header::Muid;
use crate::message;
use crate::message::Decoded;
use crate::nak;
use crate::profile_configuration::Lists;
use crate::profile_configuration::SpecificData;
use crate::profile_configuration::details::InquiryTarget;
use crate::profile_configuration::initiator::Initiator;
use crate::profile_configuration::{State, initiator};
use crate::seven_bit::SevenBitData;
use crate::testing::REPLY_TIMEOUT;
use crate::{management, profile_configuration};

/// Spec: m2-101/7.3#1, m2-101/7.13#3, m2-102/2.4#9, m2-102/2.4#10, m2-102/2.4#13, m2-101/7.13#2,
/// m2-102/2.4#3
#[test]
fn a_profile_inquiry_to_us_is_answered_on_its_address_with_both_lists_empty() {
    // §7.13: a device with no Profiles replies with 0 enabled and 0 disabled; M2-102
    // §2.4: the Function Block's Reply reporting no Profiles ends the replies.
    for address in [
        DeviceId::FunctionBlock,
        DeviceId::Group,
        DeviceId::Channel(tutti_midi1::MidiChannel::new(5).unwrap()),
    ] {
        let (mut device, _, now) = device([OURS]);
        let inquiry = decoded_from(address, PEER, OURS, |header, destination| {
            message::Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
                profile_configuration::Inquiry {
                    header,
                    destination,
                },
            ))
        });
        let actions = collected(|out| device.on_message(&inquiry, now, out));
        let [
            message::Message::ProfileConfiguration(profile_configuration::Message::Reply(
                profile_configuration::Reply {
                    header,
                    destination,
                    profiles,
                },
            )),
        ] = sent(&actions)[..]
        else {
            panic!("one Reply, got {actions:?}");
        };
        assert_eq!(header.device_id, address);
        assert_eq!(header.source, Muid::new(OURS).unwrap());
        assert_eq!(*destination, Muid::new(PEER).unwrap());
        assert_eq!(*profiles, Lists::none());
    }
}

#[test]
fn a_profile_inquiry_for_another_muid_is_not_answered() {
    let (mut device, _, now) = device([OURS]);
    let inquiry = decoded_from(
        DeviceId::FunctionBlock,
        PEER,
        OTHER,
        |header, destination| {
            message::Message::ProfileConfiguration(profile_configuration::Message::Inquiry(
                profile_configuration::Inquiry {
                    header,
                    destination,
                },
            ))
        },
    );
    assert!(collected(|out| device.on_message(&inquiry, now, out)).is_empty());
}

/// Spec: m2-102/2.4#24, m2-102/2.6#6, m2-102/2.7#7
#[test]
fn a_set_on_set_off_or_details_inquiry_to_us_is_nakked_0x04_with_the_profile_id() {
    // M2-101 §5.11.3 (details are the Profile Id), M2-102 §2.4, §2.6, §2.7.
    let channel = DeviceId::Channel(tutti_midi1::MidiChannel::new(2).unwrap());
    let messages = [
        (
            0x22u8,
            decoded_from(channel, PEER, OURS, |header, destination| {
                message::Message::ProfileConfiguration(
                    profile_configuration::Message::SetProfileOn(
                        profile_configuration::SetProfileOn {
                            header: Header {
                                device_id: channel,
                                ..header
                            },
                            destination,
                            channels: Some(target_at(channel, 1).channels()),
                            profile: piano(),
                        },
                    ),
                )
            }),
        ),
        (
            0x23,
            decoded_from(channel, PEER, OURS, |header, destination| {
                message::Message::ProfileConfiguration(
                    profile_configuration::Message::SetProfileOff(
                        profile_configuration::SetProfileOff {
                            header,
                            destination,
                            profile: piano(),
                        },
                    ),
                )
            }),
        ),
        (
            0x28,
            decoded_from(channel, PEER, OURS, |header, destination| {
                message::Message::ProfileConfiguration(
                    profile_configuration::Message::DetailsInquiry(
                        profile_configuration::DetailsInquiry {
                            header,
                            destination,
                            profile: piano(),
                            target: InquiryTarget::NUMBER_OF_CHANNELS,
                        },
                    ),
                )
            }),
        ),
    ];
    for (sub, message) in messages {
        let (mut device, _, now) = device([OURS]);
        let actions = collected(|out| device.on_message(&message, now, out));
        let [
            message::Message::Management(management::Message::Nak(management::Nak {
                header,
                destination,
                nak,
            })),
        ] = sent(&actions)[..]
        else {
            panic!("a NAK, got {actions:?}");
        };
        assert_eq!(header.device_id, channel, "{sub:#x}");
        assert_eq!(*destination, Muid::new(PEER).unwrap());
        assert_eq!(nak.original_transaction_sub_id2, U7::new(sub).unwrap());
        assert_eq!(nak.status, nak::Status::ProfileNotSupported);
        assert_eq!(nak.details.get().map(U7::get), [0x7E, 1, 2, 3, 4]);
    }
}

#[test]
fn a_set_on_for_another_muid_is_not_nakked() {
    let (mut device, _, now) = device([OURS]);
    let set = decoded_from(DeviceId::Group, PEER, OTHER, |header, destination| {
        message::Message::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
            profile_configuration::SetProfileOn {
                header: Header {
                    device_id: DeviceId::Group,
                    ..header
                },
                destination,
                channels: Some(crate::profile_configuration::NumberOfChannels::BY_ADDRESS),
                profile: piano(),
            },
        ))
    });
    assert!(collected(|out| device.on_message(&set, now, out)).is_empty());
}

#[test]
fn what_an_initiator_reads_is_not_answered_by_the_management_core() {
    // Replies, reports, a Details Reply and Profile Specific Data are the
    // Initiator's; answering a reply would trade messages for ever.
    let (mut device, _, now) = device([OURS]);
    let messages = [
        decoded_from(
            DeviceId::FunctionBlock,
            PEER,
            OURS,
            |header, destination| {
                message::Message::ProfileConfiguration(profile_configuration::Message::Reply(
                    profile_configuration::Reply {
                        header,
                        destination,
                        profiles: Lists::none(),
                    },
                ))
            },
        ),
        Decoded::Message(message::Message::ProfileConfiguration(
            profile_configuration::Message::EnabledReport(profile_configuration::EnabledReport {
                header: header_from(
                    PEER,
                    (crate::profile_configuration::Destination::FunctionBlock).address(),
                ),
                channels: Some(
                    (crate::profile_configuration::Destination::FunctionBlock).channels(),
                ),
                profile: piano(),
            }),
        )),
        Decoded::Message(message::Message::ProfileConfiguration(
            profile_configuration::Message::AddedReport(profile_configuration::AddedReport {
                header: Header::new(Muid::new(PEER).unwrap()),
                profile: piano(),
            }),
        )),
        decoded_from(DeviceId::Group, PEER, OURS, |header, destination| {
            message::Message::ProfileConfiguration(profile_configuration::Message::DetailsReply(
                profile_configuration::DetailsReply {
                    header,
                    destination,
                    profile: piano(),
                    target: InquiryTarget::NUMBER_OF_CHANNELS,
                    data: SevenBitData::<U14>::default(),
                },
            ))
        }),
        Decoded::Message(message::Message::ProfileConfiguration(
            profile_configuration::Message::SpecificData(
                SpecificData::new(
                    Header::new(Muid::new(PEER).unwrap()),
                    Destination::Muid(Muid::new(OURS).unwrap()),
                    piano(),
                    SevenBitData::<U28>::default(),
                )
                .unwrap(),
            ),
        )),
    ];
    for message in messages {
        assert!(
            collected(|out| device.on_message(&message, now, out)).is_empty(),
            "{message:?}"
        );
    }
}

/// M2-102 §2.4: an Initiator and a device carry out the common Profile messages between them,
/// from the Profile Inquiry to turning a Profile on and off.
///
/// Spec: m2-102/2.4#1
#[test]
fn an_initiator_and_a_device_switch_a_profile_on_and_off() {
    let (mut device, _, now) = device([OURS]);
    let offer = SupportedProfiles::try_from(vec![(
        DeviceId::FunctionBlock,
        piano(),
        SupportedProfile::new(NumberOfChannels::BY_ADDRESS),
    )])
    .unwrap();
    device.set_supported_profiles(&offer, &mut Vec::new());
    let mut from_initiator = Vec::new();
    let mut initiator = Initiator::new(
        Muid::new(PEER).unwrap(),
        Muid::new(OURS).unwrap(),
        REPLY_TIMEOUT,
        now,
        &mut from_initiator,
    );
    let mut deliver = |initiator: &mut Initiator, asked: Vec<Action<initiator::Event>>| {
        for message in sent(&asked) {
            let answers = collected(|out| {
                device.on_message(&Decoded::Message(message.clone()), now, out);
            });
            for answer in sent(&answers) {
                initiator.on_message(&Decoded::Message(answer.clone()), now, &mut Vec::new());
            }
        }
    };
    deliver(&mut initiator, from_initiator);
    let state = |initiator: &Initiator| {
        initiator
            .table()
            .get(DeviceId::FunctionBlock, piano())
            .map(|entry| entry.state())
    };
    assert_eq!(state(&initiator), Some(State::Disabled));

    let destination = profile_configuration::Destination::from_parts(
        DeviceId::FunctionBlock,
        NumberOfChannels::BY_ADDRESS,
    );
    let mut asked = Vec::new();
    initiator
        .set_profile_on(destination, piano(), now, &mut asked)
        .unwrap();
    deliver(&mut initiator, asked);
    assert_eq!(state(&initiator), Some(State::Enabled));

    let mut asked = Vec::new();
    initiator
        .set_profile_off(DeviceId::FunctionBlock, piano(), now, &mut asked)
        .unwrap();
    deliver(&mut initiator, asked);
    assert_eq!(state(&initiator), Some(State::Disabled));
}
