use super::*;
use crate::Action;
use crate::header::Destination;
use crate::header::DeviceId;
use crate::header::Muid;
use crate::management::InquiryError;
use crate::message;
use crate::message::Decoded;
use crate::nak;
use crate::profile_configuration;
use crate::profile_configuration::SpecificData;
use crate::profile_configuration::details;
use crate::profile_configuration::details::InquiryTarget;
use crate::profile_configuration::initiator::Event;
use crate::profile_configuration::initiator::Reply;
use crate::profile_configuration::initiator::Request;
use crate::seven_bit::SevenBitData;
use tutti_midi1::data_types::U28;
use tutti_ump::Instant;

#[test]
fn details_resolves_on_the_reply_that_echoes_the_profile_and_target() {
    let (mut i, now) = initiator_with_profiles();
    let target = InquiryTarget::NUMBER_OF_CHANNELS;
    let actions =
        collected(|out| i.inquire_profile_details(channel(2), profile(1), target, now, out))
            .map(|((), v)| v)
            .unwrap();
    let [
        Action::Send(message::Message::ProfileConfiguration(
            profile_configuration::Message::DetailsInquiry(profile_configuration::DetailsInquiry {
                header,
                destination,
                profile: p,
                target: t,
            }),
        )),
    ] = &actions[..]
    else {
        panic!("a Details Inquiry, got {actions:?}");
    };
    assert_eq!(
        (header.device_id, *destination, *p, *t),
        (channel(2), Muid::new(PEER).unwrap(), profile(1), target)
    );

    let data = details::NumberOfMidiChannels {
        in_use: profile_configuration::NumberOfChannels::new(0).unwrap(),
        maximum: profile_configuration::NumberOfChannels::new(6).unwrap(),
    }
    .to_data();
    let reply = |address, p, target, destination| {
        Decoded::Message(message::Message::ProfileConfiguration(
            profile_configuration::Message::DetailsReply(profile_configuration::DetailsReply {
                header: from_peer(address),
                destination: Muid::new(destination).unwrap(),
                profile: p,
                target,
                data: data.clone(),
            }),
        ))
    };
    // Another target, Profile, address or destination is not the reply.
    for wrong in [
        reply(
            channel(2),
            profile(1),
            InquiryTarget::new(U7::new(0x40).unwrap()),
            OURS,
        ),
        reply(channel(2), profile(2), target, OURS),
        reply(channel(3), profile(1), target, OURS),
        reply(channel(2), profile(1), target, OTHER),
    ] {
        assert!(collected(|out| i.on_message(&wrong, now, out)).is_empty());
    }
    let actions =
        collected(|out| i.on_message(&reply(channel(2), profile(1), target, OURS), now, out));
    assert_eq!(
        actions,
        [Action::Event(Event::Resolved {
            request: Request::ProfileDetailsInquiry {
                device_id: channel(2),
                profile: profile(1),
                target
            },
            result: Ok(Reply::DetailsReply(data)),
        })]
    );
    assert_eq!(i.deadline(), None);
}

#[test]
fn details_is_refused_by_a_nak_0x04_and_times_out() {
    let (mut i, now) = initiator_with_profiles();
    let target = InquiryTarget::NUMBER_OF_CHANNELS;
    collected(|out| i.inquire_profile_details(channel(2), profile(1), target, now, out))
        .map(|((), v)| v)
        .unwrap();
    let actions = collected(|out| {
        i.on_message(
            &nak_with(
                channel(2),
                profile_configuration::DetailsInquiry::SUB_ID_2,
                nak::Status::ProfileNotSupported,
                profile(1).to_bytes(),
            ),
            now,
            out,
        )
    });
    assert!(matches!(
        &actions[..],
        [Action::Event(Event::Resolved { result: Err(InquiryError::Nak(n)), .. })] if n.status == nak::Status::ProfileNotSupported
    ));
    collected(|out| i.inquire_profile_details(channel(2), profile(1), target, now, out))
        .map(|((), v)| v)
        .unwrap();
    assert!(matches!(
        &collected(|out| i.on_timeout(now + REPLY_TIMEOUT, out))[..],
        [Action::Event(Event::Resolved {
            result: Err(InquiryError::Timeout),
            request: Request::ProfileDetailsInquiry { .. }
        })]
    ));
}

#[test]
fn profile_specific_data_from_the_peer_is_handed_out_whole() {
    let (mut i, _, _) = start();
    let data = SevenBitData::<U28>::try_from(vec![1, 2, 3]).unwrap();
    for destination in [
        Destination::Broadcast,
        Destination::Muid(Muid::new(OURS).unwrap()),
    ] {
        let message = Decoded::Message(message::Message::ProfileConfiguration(
            profile_configuration::Message::SpecificData(
                SpecificData::new(
                    header_from(PEER, channel(9)),
                    destination,
                    profile(1),
                    data.clone(),
                )
                .unwrap(),
            ),
        ));
        assert_eq!(
            collected(|out| i.on_message(&message, Instant::from_micros(0), out)),
            [Action::Event(Event::SpecificData {
                address: channel(9),
                profile: profile(1),
                data: data.clone()
            })]
        );
    }
}

#[test]
fn profile_specific_data_for_another_muid_or_from_another_source_is_not_ours() {
    let (mut i, _, _) = start();
    for (source, destination) in [(PEER, OTHER), (OTHER, OURS)] {
        let message = Decoded::Message(message::Message::ProfileConfiguration(
            profile_configuration::Message::SpecificData(
                SpecificData::new(
                    header_from(source, channel(0)),
                    Destination::Muid(Muid::new(destination).unwrap()),
                    profile(1),
                    SevenBitData::<U28>::default(),
                )
                .unwrap(),
            ),
        ));
        assert!(collected(|out| i.on_message(&message, Instant::from_micros(0), out)).is_empty());
    }
}

/// Spec: m2-101/2.2#3, m2-101/7.9#1
#[test]
fn the_wire_of_what_it_sends_decodes_back() {
    // The messages it sends are messages a peer's decoder reads.
    let (mut i, first, now) = start();
    let mut sent: Vec<message::Message> = first
        .into_iter()
        .map(|a| match a {
            Action::Send(m) => m,
            other => panic!("{other:?}"),
        })
        .collect();
    for actions in [
        collected(|out| {
            i.set_profile_on(
                profile_configuration::Destination::Channel {
                    channel: MidiChannel::new(1).unwrap(),
                    channels: profile_configuration::NumberOfChannels::new(2).unwrap(),
                },
                profile(1),
                now,
                out,
            )
        })
        .map(|((), v)| v)
        .unwrap(),
        collected(|out| i.set_profile_off(DeviceId::Group, profile(2), now, out))
            .map(|((), v)| v)
            .unwrap(),
        collected(|out| {
            i.inquire_profile_details(
                channel(0),
                profile(3),
                InquiryTarget::NUMBER_OF_CHANNELS,
                now,
                out,
            )
        })
        .map(|((), v)| v)
        .unwrap(),
    ] {
        sent.extend(actions.into_iter().filter_map(|a| match a {
            Action::Send(m) => Some(m),
            _ => None,
        }));
    }
    for message in sent {
        assert_eq!(
            message::Message::decode(payload(message.encode().as_bytes())),
            Decoded::Message(message)
        );
    }
}
