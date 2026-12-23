use tutti_midi_ci::profile_configuration;
use tutti_midi_testing::collected;
use tutti_midi1::U14;
use tutti_mpe::{profile, zone::MemberCount};

use tutti_midi_ci::Action;
use tutti_midi_ci::Muid;
use tutti_midi_ci::device as ci_device;
use tutti_midi_ci::device::Device;
use tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
use tutti_midi_ci::header::DeviceId;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::message::Decoded;
use tutti_midi_ci::profile_configuration as ci_profile;
use tutti_midi_ci::profile_configuration::Lists;
use tutti_midi_ci::profile_configuration::id;
use tutti_midi_ci::profile_configuration::initiator as ci_profile_initiator;
use tutti_midi_ci::profile_configuration::responder as ci_profile_responder;
use tutti_midi_ci::profile_configuration::responder::SupportedProfile;
use tutti_midi_ci::profile_configuration::responder::SupportedProfilesError;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{MidiChannel, U7};
use tutti_midi1::{device_inquiry::IdentityReply, device_inquiry::SoftwareRevisionLevel};
use tutti_ump::Instant;

use super::*;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_ci::testing::channel;
use tutti_midi_ci::testing::header_from;
use tutti_midi_ci::testing::sent;
use tutti_midi_ci::testing::target_at;

/// M2-120 Table 4: the MPE Profile's five bytes.
/// Spec: m2-120/table-4#1
#[test]
fn the_mpe_profile_id_is_table_4_of_m2_120() {
    assert_eq!(
        mpe::Zone::PROFILE_ID.to_bytes(),
        [0x7E, 0x31, 0x00, 0x01, 0x01]
    );
    assert_eq!(
        id::Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]),
        Some(mpe::Zone::PROFILE_ID)
    );
}

fn zone(manager: u8, channels: u8) -> profile::Zone {
    profile::Zone::new(
        MidiChannel::new(manager).unwrap(),
        MemberCount::new(channels - 1).unwrap(),
    )
    .unwrap()
}

/// An Initiator whose inquiry is over.
fn initiator_with_profiles() -> ci_profile_initiator::Initiator {
    let mut i = ci_profile_initiator::Initiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        tutti_midi_ci::testing::REPLY_TIMEOUT,
        Instant::from_micros(0),
        &mut Vec::new(),
    );
    collected(|out| {
        i.on_message(
            &Decoded::Message(ci_message::Message::ProfileConfiguration(
                profile_configuration::Message::Reply(profile_configuration::Reply {
                    header: header_from(PEER, DeviceId::FunctionBlock),
                    destination: Muid::new(OURS).unwrap(),
                    profiles: Lists::default(),
                }),
            )),
            Instant::from_micros(0),
            out,
        )
    });
    i
}

fn reply(address: DeviceId, enabled: &[id::Id], disabled: &[id::Id]) -> Decoded {
    Decoded::Message(ci_message::Message::ProfileConfiguration(
        profile_configuration::Message::Reply(profile_configuration::Reply {
            header: header_from(PEER, address),
            destination: Muid::new(OURS).unwrap(),
            profiles: Lists::new(
                ci_profile::List::try_from(enabled.to_vec()).unwrap(),
                ci_profile::List::try_from(disabled.to_vec()).unwrap(),
            ),
        }),
    ))
}

fn enabled(address: DeviceId, p: id::Id, channels: u16) -> Decoded {
    Decoded::Message(ci_message::Message::ProfileConfiguration(
        profile_configuration::Message::EnabledReport(profile_configuration::EnabledReport {
            header: header_from(PEER, (target_at(address, channels)).address()),
            channels: Some((target_at(address, channels)).channels()),
            profile: p,
        }),
    ))
}

fn disabled(address: DeviceId, p: id::Id, channels: u16) -> Decoded {
    Decoded::Message(ci_message::Message::ProfileConfiguration(
        profile_configuration::Message::DisabledReport(profile_configuration::DisabledReport {
            header: header_from(PEER, (target_at(address, channels)).address()),
            channels: Some((target_at(address, channels)).channels()),
            profile: p,
        }),
    ))
}

/// M2-120 §3.4: the zones of the Profile enabled share no Channel; each is
/// read from the Number of Channels of its Enabled Report.
/// Spec: m2-120/3.4#1
#[test]
fn the_enabled_mpe_zones_are_those_of_the_reported_channel_counts() {
    let mut i = initiator_with_profiles();
    collected(|out| {
        i.on_message(
            &enabled(channel(8), mpe::Zone::PROFILE_ID, 3),
            Instant::from_micros(0),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &enabled(channel(0), mpe::Zone::PROFILE_ID, 4),
            Instant::from_micros(0),
            out,
        )
    });
    let found = enabled_zones(i.table());
    let zones: Vec<_> = found.zones.unwrap().zones().collect();
    assert_eq!(zones, [zone(0, 4), zone(8, 3)]);
    assert!(found.refused.is_empty());
}

/// M2-120 §3.4: a zone that shares a Channel with a lower one is not kept, and
/// the overlap names both.
/// Spec: m2-120/3.4#1
#[test]
fn an_mpe_zone_over_an_existing_zone_is_refused_with_the_overlap() {
    let mut i = initiator_with_profiles();
    collected(|out| {
        i.on_message(
            &enabled(channel(0), mpe::Zone::PROFILE_ID, 4),
            Instant::from_micros(0),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &enabled(channel(2), mpe::Zone::PROFILE_ID, 3),
            Instant::from_micros(0),
            out,
        )
    });
    let found = enabled_zones(i.table());
    let zones: Vec<_> = found.zones.unwrap().zones().collect();
    assert_eq!(zones, [zone(0, 4)]);
    assert_eq!(
        found.refused,
        [mpe::OverlapError {
            existing: zone(0, 4),
            added: zone(2, 3)
        }]
    );
}

/// An MPE Profile that is not enabled with a count that makes a zone is no
/// zone: a count of one, a disabled Profile, one enabled on the Group, and one
/// a Version 1 peer lists with no count.
#[test]
fn an_mpe_profile_that_makes_no_zone_is_not_one() {
    let mut i = initiator_with_profiles();
    collected(|out| {
        i.on_message(
            &enabled(channel(0), mpe::Zone::PROFILE_ID, 1),
            Instant::from_micros(0),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &disabled(channel(4), mpe::Zone::PROFILE_ID, 4),
            Instant::from_micros(0),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &enabled(DeviceId::Group, mpe::Zone::PROFILE_ID, 4),
            Instant::from_micros(0),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &reply(channel(8), &[mpe::Zone::PROFILE_ID], &[]),
            Instant::from_micros(0),
            out,
        )
    });
    assert_eq!(enabled_zones(i.table()), EnabledZones::default());
}

/// M2-120 §3.1, §3.4: the strict reading holds the zones of the reported counts, and refuses what
/// the lenient one skips: a count that makes no zone, a zone on the Group, a Profile listed with
/// no count, and a zone that shares a Channel.
/// Spec: m2-120/3.4#1
#[test]
fn the_strict_reading_refuses_what_the_lenient_one_skips() {
    let table_with = |messages: &[Decoded]| {
        let mut i = initiator_with_profiles();
        for message in messages {
            collected(|out| i.on_message(message, Instant::from_micros(0), out));
        }
        i
    };
    let kept = table_with(&[
        enabled(channel(8), mpe::Zone::PROFILE_ID, 3),
        enabled(channel(0), mpe::Zone::PROFILE_ID, 4),
    ]);
    let zones = strict_enabled_zones(kept.table()).unwrap().unwrap();
    assert_eq!(zones.zones().collect::<Vec<_>>(), [zone(0, 4), zone(8, 3)]);
    assert_eq!(
        strict_enabled_zones(initiator_with_profiles().table()),
        Ok(None)
    );

    let one = table_with(&[enabled(channel(0), mpe::Zone::PROFILE_ID, 1)]);
    assert_eq!(
        strict_enabled_zones(one.table()),
        Err(TableError::NotAZone {
            manager: MidiChannel::new(0).unwrap(),
            channels: ci_profile::NumberOfChannels::new(1).unwrap(),
        })
    );
    let group = table_with(&[enabled(DeviceId::Group, mpe::Zone::PROFILE_ID, 4)]);
    assert_eq!(
        strict_enabled_zones(group.table()),
        Err(TableError::NotOnChannel(DeviceId::Group))
    );
    let uncounted = table_with(
        &[Decoded::Message(ci_message::Message::ProfileConfiguration(
            profile_configuration::Message::EnabledReport(profile_configuration::EnabledReport {
                header: tutti_midi_ci::header::Header {
                    message_format_version: tutti_ump::function_block::MidiCiVersion::new(1)
                        .unwrap(),
                    ..header_from(PEER, channel(8))
                },
                channels: None,
                profile: mpe::Zone::PROFILE_ID,
            }),
        ))],
    );
    assert_eq!(
        strict_enabled_zones(uncounted.table()),
        Err(TableError::ChannelsUnknown(MidiChannel::new(8).unwrap()))
    );
    let overlap = table_with(&[
        enabled(channel(0), mpe::Zone::PROFILE_ID, 4),
        enabled(channel(2), mpe::Zone::PROFILE_ID, 3),
    ]);
    assert_eq!(
        strict_enabled_zones(overlap.table()),
        Err(TableError::Overlap(mpe::OverlapError {
            existing: zone(0, 4),
            added: zone(2, 3)
        }))
    );
}

fn identity() -> IdentityReply {
    IdentityReply {
        manufacturer: ManufacturerId::try_from([
            U7::new(0).unwrap(),
            U7::new(0x21).unwrap(),
            U7::new(0x09).unwrap(),
        ])
        .unwrap(),
        family_code: U14::from_le_bytes([1, 2]).unwrap(),
        family_member_code: U14::from_le_bytes([3, 4]).unwrap(),
        software_revision_level: SoftwareRevisionLevel::from([
            U7::new(5).unwrap(),
            U7::new(6).unwrap(),
            U7::new(7).unwrap(),
            U7::new(8).unwrap(),
        ]),
    }
}

/// A device that asks the MPE rule and offers `offer`.
fn device(offer: &ci_profile_responder::SupportedProfiles) -> (Device<impl FnMut() -> u32>, Muid) {
    let mut device = Device::builder(
        identity(),
        ReceivableMaximumSysExMessageSize::new(512).unwrap(),
        tutti_midi_ci::testing::MAX_PEERS,
    )
    .profile_rule(OverlappingChannels)
    .start(|| OURS, Instant::from_micros(0), &mut Vec::new());
    let _ = collected(|out| device.set_supported_profiles(offer, out));
    let own = device.muid();
    (device, own)
}

fn set_on(own: Muid, address: DeviceId, channels: u16, profile: id::Id) -> Decoded {
    Decoded::Message(ci_message::Message::ProfileConfiguration(
        profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
            header: header_from(PEER, (target_at(address, channels)).address()),
            channels: Some((target_at(address, channels)).channels()),
            destination: own,
            profile,
        }),
    ))
}

/// What a Report says: its state, address, Profile and count.
fn reports(
    actions: &[Action<ci_device::Event>],
) -> Vec<(
    ci_profile::State,
    DeviceId,
    id::Id,
    ci_profile::NumberOfChannels,
)> {
    sent(actions)
        .into_iter()
        .filter_map(|message| match message {
            ci_message::Message::ProfileConfiguration(
                profile_configuration::Message::EnabledReport(
                    profile_configuration::EnabledReport {
                        header,
                        profile,
                        channels,
                    },
                ),
            ) => Some((
                ci_profile::State::Enabled,
                header.device_id,
                *profile,
                (*channels)?,
            )),
            ci_message::Message::ProfileConfiguration(
                profile_configuration::Message::DisabledReport(
                    profile_configuration::DisabledReport {
                        header,
                        profile,
                        channels,
                    },
                ),
            ) => Some((
                ci_profile::State::Disabled,
                header.device_id,
                *profile,
                (*channels)?,
            )),
            _ => None,
        })
        .collect()
}

fn mpe() -> SupportedProfile {
    SupportedProfile::new(ci_profile::NumberOfChannels::new(15).unwrap())
}

/// Spec: m2-120/3.4#2, m2-120/rx/overlapping-set-profile-on
#[test]
fn an_mpe_zone_that_shares_a_channel_with_an_enabled_zone_is_refused() {
    let offer = ci_profile_responder::SupportedProfiles::try_from(vec![
        (channel(0), mpe::Zone::PROFILE_ID, mpe()),
        (channel(7), mpe::Zone::PROFILE_ID, mpe()),
        (channel(8), mpe::Zone::PROFILE_ID, mpe()),
    ])
    .unwrap();
    let (mut device, own) = device(&offer);
    let now = Instant::from_micros(0);
    let first = collected(|out| {
        device.on_message(&set_on(own, channel(0), 8, mpe::Zone::PROFILE_ID), now, out)
    });
    assert_eq!(reports(&first)[0].0, ci_profile::State::Enabled);
    // Channels 8..=15 follow Manager 0's zone of 8 Channels: a zone from Channel 7 is shared.
    let second = collected(|out| {
        device.on_message(&set_on(own, channel(7), 4, mpe::Zone::PROFILE_ID), now, out)
    });
    assert_eq!(
        reports(&second),
        [(
            ci_profile::State::Disabled,
            channel(7),
            mpe::Zone::PROFILE_ID,
            ci_profile::NumberOfChannels::new(15).unwrap()
        )]
    );
    assert_eq!(second.len(), 1);
    // A zone clear of the first is accepted, and the two are kept together.
    let clear = collected(|out| {
        device.on_message(&set_on(own, channel(8), 8, mpe::Zone::PROFILE_ID), now, out)
    });
    assert_eq!(
        reports(&clear)[0].0,
        ci_profile::State::Enabled,
        "Channels 8 to 15 are free"
    );
    let zones = enabled_zones(device.profiles());
    assert!(zones.refused.is_empty());
    assert_eq!(zones.zones.map(|set| set.zones().count()), Some(2));
}

#[test]
fn an_mpe_count_that_is_no_zone_is_refused() {
    let offer = ci_profile_responder::SupportedProfiles::try_from(vec![(
        channel(0),
        mpe::Zone::PROFILE_ID,
        mpe(),
    )])
    .unwrap();
    let (mut device, own) = device(&offer);
    let actions = collected(|out| {
        device.on_message(
            &set_on(own, channel(0), 1, mpe::Zone::PROFILE_ID),
            Instant::from_micros(0),
            out,
        )
    });
    assert_eq!(reports(&actions)[0].0, ci_profile::State::Disabled);
}

/// Spec: m2-120/3.4#1
#[test]
fn an_offer_refuses_an_mpe_zone_that_is_no_zone_or_overlaps_an_enabled_one() {
    let mpe = |n| mpe().enabled(ci_profile::NumberOfChannels::new(n).unwrap());
    let mpe_at = |zones: &[(u8, u16)]| {
        ci_profile_responder::SupportedProfiles::try_from(
            zones
                .iter()
                .map(|&(at, n)| (channel(at), mpe::Zone::PROFILE_ID, mpe(n)))
                .collect::<Vec<_>>(),
        )
        .and_then(|offer| offer.admitted(&OverlappingChannels))
    };
    let refused = |at: u8| SupportedProfilesError::NotAdmitted {
        address: channel(at),
        profile: mpe::Zone::PROFILE_ID,
    };
    // One Channel is a Manager alone; Channel 15 with two runs past Channel 16.
    assert_eq!(mpe_at(&[(0, 1)]), Err(refused(0)));
    assert_eq!(mpe_at(&[(15, 2)]), Err(refused(15)));
    assert_eq!(mpe_at(&[(0, 8), (7, 2)]), Err(refused(7)));
    // A clear zone is accepted, a disabled entry is no zone, and a later entry for the same
    // Channel replaces the earlier one, not overlapping it.
    assert!(mpe_at(&[(0, 8), (8, 8)]).is_ok());
    assert!(mpe_at(&[(0, 8), (0, 4)]).is_ok());
    assert!(
        ci_profile_responder::SupportedProfiles::try_from(vec![
            (channel(0), mpe::Zone::PROFILE_ID, mpe(8)),
            (
                channel(7),
                mpe::Zone::PROFILE_ID,
                SupportedProfile::new(ci_profile::NumberOfChannels::new(15).unwrap())
            ),
        ])
        .and_then(|offer| offer.admitted(&OverlappingChannels))
        .is_ok()
    );
}

#[test]
fn a_refusal_the_table_already_holds_never_blocks_a_zone_that_is_clear() {
    // Two enabled zones that share Channels, which an admitted offer cannot make.
    let mpe_enabled = |count| mpe().enabled(ci_profile::NumberOfChannels::new(count).unwrap());
    let offer = ci_profile_responder::SupportedProfiles::try_from(vec![
        (channel(0), mpe::Zone::PROFILE_ID, mpe_enabled(8)),
        (channel(4), mpe::Zone::PROFILE_ID, mpe_enabled(4)),
        (channel(12), mpe::Zone::PROFILE_ID, mpe()),
    ])
    .unwrap();
    let (mut device, own) = device(&offer);
    assert!(!enabled_zones(device.profiles()).refused.is_empty());
    let actions = collected(|out| {
        device.on_message(
            &set_on(own, channel(12), 2, mpe::Zone::PROFILE_ID),
            Instant::from_micros(0),
            out,
        )
    });
    assert_eq!(reports(&actions)[0].0, ci_profile::State::Enabled);
}
