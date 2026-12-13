use super::*;
use crate::{management, profile_configuration};

/// Spec: m2-101/7.3#1, m2-101/7.13#3, m2-102/2.4#9, m2-102/2.4#10, m2-102/2.4#13
#[test]
fn a_profile_inquiry_to_us_is_answered_on_its_address_with_both_lists_empty() {
    // §7.13: a device with no Profiles replies with 0 enabled and 0 disabled; M2-102
    // §2.4: the Function Block's Reply reporting no Profiles ends the replies.
    for address in [
        CiDeviceId::FunctionBlock,
        CiDeviceId::Group,
        CiDeviceId::Channel(tutti_midi1::MidiChannel::new(5).unwrap()),
    ] {
        let (mut device, _, now) = device([OURS]);
        let inquiry = on(address, PEER, OURS, |header, destination| {
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileInquiry(
                profile_configuration::ProfileInquiry {
                    header,
                    destination,
                },
            ))
        });
        let actions = collected(|out| device.on_message(&inquiry, now, out));
        let [
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileReply(
                profile_configuration::ProfileReply {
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
        assert_eq!(*profiles, ProfileLists::none());
    }
}

#[test]
fn a_profile_inquiry_for_another_muid_is_not_answered() {
    let (mut device, _, now) = device([OURS]);
    let inquiry = on(
        CiDeviceId::FunctionBlock,
        PEER,
        OTHER,
        |header, destination| {
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileInquiry(
                profile_configuration::ProfileInquiry {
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
    let channel = CiDeviceId::Channel(tutti_midi1::MidiChannel::new(2).unwrap());
    let messages = [
        (
            0x22u8,
            on(channel, PEER, OURS, |header, destination| {
                CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
                    profile_configuration::SetProfileOn {
                        source: header.source,
                        destination,
                        format: ProfileFormat::current(target_at(channel, 1)),
                        profile: piano(),
                    },
                ))
            }),
        ),
        (
            0x23,
            on(channel, PEER, OURS, |header, destination| {
                CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOff(
                    profile_configuration::SetProfileOff {
                        header,
                        destination,
                        profile: piano(),
                    },
                ))
            }),
        ),
        (
            0x28,
            on(channel, PEER, OURS, |header, destination| {
                CiMessage::ProfileConfiguration(
                    profile_configuration::Message::ProfileDetailsInquiry(
                        profile_configuration::ProfileDetailsInquiry {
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
            CiMessage::Management(management::Message::Nak(management::Nak {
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
        assert_eq!(nak.original_sub_id2, U7::new(sub).unwrap());
        assert_eq!(nak.status, NakStatus::ProfileNotSupported);
        assert_eq!(nak.details.get().map(U7::get), [0x7E, 1, 2, 3, 4]);
    }
}

#[test]
fn a_set_on_for_another_muid_is_not_nakked() {
    let (mut device, _, now) = device([OURS]);
    let set = on(CiDeviceId::Group, PEER, OTHER, |header, destination| {
        CiMessage::ProfileConfiguration(profile_configuration::Message::SetProfileOn(
            profile_configuration::SetProfileOn {
                source: header.source,
                destination,
                format: ProfileFormat::current(ProfileTarget::Group),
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
        on(
            CiDeviceId::FunctionBlock,
            PEER,
            OURS,
            |header, destination| {
                CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileReply(
                    profile_configuration::ProfileReply {
                        header,
                        destination,
                        profiles: ProfileLists::none(),
                    },
                ))
            },
        ),
        Decoded::Message(CiMessage::ProfileConfiguration(
            profile_configuration::Message::ProfileEnabled(profile_configuration::ProfileEnabled {
                source: Muid::new(PEER).unwrap(),
                format: ProfileFormat::current(ProfileTarget::FunctionBlock),
                profile: piano(),
            }),
        )),
        Decoded::Message(CiMessage::ProfileConfiguration(
            profile_configuration::Message::ProfileAdded(profile_configuration::ProfileAdded {
                header: CiHeader::new(Muid::new(PEER).unwrap()),
                profile: piano(),
            }),
        )),
        on(CiDeviceId::Group, PEER, OURS, |header, destination| {
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileDetailsReply(
                profile_configuration::ProfileDetailsReply {
                    header,
                    destination,
                    profile: piano(),
                    target: InquiryTarget::NUMBER_OF_CHANNELS,
                    data: SevenBitData::<U14>::default(),
                },
            ))
        }),
        Decoded::Message(CiMessage::ProfileConfiguration(
            profile_configuration::Message::ProfileSpecificData(
                ProfileSpecificData::new(
                    CiHeader::new(Muid::new(PEER).unwrap()),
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
