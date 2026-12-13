use std::sync::Arc;
use tutti_midi_ci::profile_configuration;
use tutti_midi_testing::collected;

use tutti_midi_ci::{
    CiAction, CiCategories, CiDevice, CiDeviceId, CiMessage, Decoded, MaxSysexSize, Muid,
    OfferError, ProfileChannels, ProfileFormat, ProfileId, ProfileInitiator, ProfileList,
    ProfileLists, ProfileOffer, ProfileOfferEntry, ProfileState,
};
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{MidiChannel, U7};
use tutti_midi1::{identity::DeviceIdentity, identity::SoftwareRevision};
use web_time::Instant;

use super::*;
use tutti_midi_ci::testing::{OURS, PEER, channel, header_from, sent, target_at};

/// M2-120 Table 4: the MPE Profile's five bytes.
/// Spec: m2-120/table-4#1
#[test]
fn the_mpe_profile_id_is_table_4_of_m2_120() {
    assert_eq!(
        ProfileZone::PROFILE.to_bytes(),
        [0x7E, 0x31, 0x00, 0x01, 0x01]
    );
    assert_eq!(
        ProfileId::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]),
        Some(ProfileZone::PROFILE)
    );
}

fn zone(manager: u8, channels: u8) -> MpeZoneSpan {
    MpeZoneSpan::new(
        MidiChannel::new(manager).unwrap(),
        MpeChannels::new(channels).unwrap(),
    )
    .unwrap()
}

/// An Initiator whose inquiry is over.
fn known() -> ProfileInitiator {
    let mut i = ProfileInitiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        Instant::now(),
        &mut Vec::new(),
    );
    collected(|out| {
        i.on_message(
            &Decoded::Message(CiMessage::ProfileConfiguration(
                profile_configuration::Message::ProfileReply(profile_configuration::ProfileReply {
                    header: header_from(PEER, CiDeviceId::FunctionBlock),
                    destination: Muid::new(OURS).unwrap(),
                    profiles: ProfileLists::default(),
                }),
            )),
            Instant::now(),
            out,
        )
    });
    i
}

fn reply(address: CiDeviceId, enabled: &[ProfileId], disabled: &[ProfileId]) -> Decoded {
    Decoded::Message(CiMessage::ProfileConfiguration(
        profile_configuration::Message::ProfileReply(profile_configuration::ProfileReply {
            header: header_from(PEER, address),
            destination: Muid::new(OURS).unwrap(),
            profiles: ProfileLists::new(
                ProfileList::try_from(enabled.to_vec()).unwrap(),
                ProfileList::try_from(disabled.to_vec()).unwrap(),
            ),
        }),
    ))
}

fn enabled(address: CiDeviceId, p: ProfileId, channels: u16) -> Decoded {
    Decoded::Message(CiMessage::ProfileConfiguration(
        profile_configuration::Message::ProfileEnabled(profile_configuration::ProfileEnabled {
            source: Muid::new(PEER).unwrap(),
            format: ProfileFormat::current(target_at(address, channels)),
            profile: p,
        }),
    ))
}

fn disabled(address: CiDeviceId, p: ProfileId, channels: u16) -> Decoded {
    Decoded::Message(CiMessage::ProfileConfiguration(
        profile_configuration::Message::ProfileDisabled(profile_configuration::ProfileDisabled {
            source: Muid::new(PEER).unwrap(),
            format: ProfileFormat::current(target_at(address, channels)),
            profile: p,
        }),
    ))
}

/// M2-120 §3.4: the zones of the Profile enabled share no Channel; each is
/// read from the Number of Channels of its Enabled Report.
/// Spec: m2-120/3.4#1
#[test]
fn the_enabled_mpe_zones_are_those_of_the_reported_channel_counts() {
    let mut i = known();
    collected(|out| {
        i.on_message(
            &enabled(channel(8), ProfileZone::PROFILE, 3),
            Instant::now(),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &enabled(channel(0), ProfileZone::PROFILE, 4),
            Instant::now(),
            out,
        )
    });
    let found = mpe_zones(i.table());
    let zones: Vec<_> = found.zones.unwrap().zones().collect();
    assert_eq!(zones, [zone(0, 4), zone(8, 3)]);
    assert!(found.refused.is_empty());
}

/// M2-120 §3.4: a zone that shares a Channel with a lower one is not held, and
/// the overlap names both.
/// Spec: m2-120/3.4#1
#[test]
fn an_mpe_zone_over_a_held_zone_is_refused_with_the_overlap() {
    let mut i = known();
    collected(|out| {
        i.on_message(
            &enabled(channel(0), ProfileZone::PROFILE, 4),
            Instant::now(),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &enabled(channel(2), ProfileZone::PROFILE, 3),
            Instant::now(),
            out,
        )
    });
    let found = mpe_zones(i.table());
    let zones: Vec<_> = found.zones.unwrap().zones().collect();
    assert_eq!(zones, [zone(0, 4)]);
    assert_eq!(
        found.refused,
        [MpeOverlapError {
            held: zone(0, 4),
            added: zone(2, 3)
        }]
    );
}

/// An MPE Profile that is not enabled with a count that makes a zone is no
/// zone: a count of one, a disabled Profile, one enabled on the Group, and one
/// a Version 1 peer lists with no count.
#[test]
fn an_mpe_profile_that_makes_no_zone_is_not_one() {
    let mut i = known();
    collected(|out| {
        i.on_message(
            &enabled(channel(0), ProfileZone::PROFILE, 1),
            Instant::now(),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &disabled(channel(4), ProfileZone::PROFILE, 4),
            Instant::now(),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &enabled(CiDeviceId::Group, ProfileZone::PROFILE, 4),
            Instant::now(),
            out,
        )
    });
    collected(|out| {
        i.on_message(
            &reply(channel(8), &[ProfileZone::PROFILE], &[]),
            Instant::now(),
            out,
        )
    });
    assert_eq!(mpe_zones(i.table()), EnabledMpeZones::default());
}

/// M2-120 §3.1, §3.4: the strict reading holds the zones of the reported counts, and refuses what
/// the lenient one skips: a count that makes no zone, a zone on the Group, a Profile listed with
/// no count, and a zone that shares a Channel.
/// Spec: m2-120/3.4#1
#[test]
fn the_strict_reading_refuses_what_the_lenient_one_skips() {
    let table_with = |messages: &[Decoded]| {
        let mut i = known();
        for message in messages {
            collected(|out| i.on_message(message, Instant::now(), out));
        }
        i
    };
    let held = table_with(&[
        enabled(channel(8), ProfileZone::PROFILE, 3),
        enabled(channel(0), ProfileZone::PROFILE, 4),
    ]);
    let zones = strict_mpe_zones(held.table()).unwrap().unwrap();
    assert_eq!(zones.zones().collect::<Vec<_>>(), [zone(0, 4), zone(8, 3)]);
    assert_eq!(strict_mpe_zones(known().table()), Ok(None));

    let one = table_with(&[enabled(channel(0), ProfileZone::PROFILE, 1)]);
    assert_eq!(
        strict_mpe_zones(one.table()),
        Err(MpeTableError::NotAZone {
            manager: MidiChannel::new(0).unwrap(),
            channels: ProfileChannels::new(1).unwrap(),
        })
    );
    let group = table_with(&[enabled(CiDeviceId::Group, ProfileZone::PROFILE, 4)]);
    assert_eq!(
        strict_mpe_zones(group.table()),
        Err(MpeTableError::NotOnChannel(CiDeviceId::Group))
    );
    let uncounted = table_with(&[Decoded::Message(CiMessage::ProfileConfiguration(
        profile_configuration::Message::ProfileEnabled(profile_configuration::ProfileEnabled {
            source: Muid::new(PEER).unwrap(),
            format: ProfileFormat::Version1 {
                address: channel(8),
            },
            profile: ProfileZone::PROFILE,
        }),
    ))]);
    assert_eq!(
        strict_mpe_zones(uncounted.table()),
        Err(MpeTableError::ChannelsUnknown(MidiChannel::new(8).unwrap()))
    );
    let overlap = table_with(&[
        enabled(channel(0), ProfileZone::PROFILE, 4),
        enabled(channel(2), ProfileZone::PROFILE, 3),
    ]);
    assert_eq!(
        strict_mpe_zones(overlap.table()),
        Err(MpeTableError::Overlap(MpeOverlapError {
            held: zone(0, 4),
            added: zone(2, 3)
        }))
    );
}

fn identity() -> DeviceIdentity {
    DeviceIdentity {
        manufacturer: ManufacturerId::try_from([
            U7::new(0).unwrap(),
            U7::new(0x21).unwrap(),
            U7::new(0x09).unwrap(),
        ])
        .unwrap(),
        family: [U7::new(1).unwrap(), U7::new(2).unwrap()],
        model: [U7::new(3).unwrap(), U7::new(4).unwrap()],
        revision: SoftwareRevision::from([
            U7::new(5).unwrap(),
            U7::new(6).unwrap(),
            U7::new(7).unwrap(),
            U7::new(8).unwrap(),
        ]),
    }
}

/// A device that asks the MPE rule and offers `offer`.
fn device(offer: &ProfileOffer) -> (CiDevice<impl FnMut() -> u32>, Muid) {
    let device = CiDevice::new(
        identity(),
        CiCategories::empty(),
        MaxSysexSize::new(512).unwrap(),
        || OURS,
        Instant::now(),
        &mut Vec::new(),
    );
    let mut device = device.profile_rule(Arc::new(MpeProfileRule));
    let _ = collected(|out| device.offer_profiles(offer, out));
    let own = device.muid();
    (device, own)
}

fn set_on(own: Muid, address: CiDeviceId, channels: u16, profile: ProfileId) -> Decoded {
    Decoded::Message(CiMessage::ProfileConfiguration(
        profile_configuration::Message::SetProfileOn(profile_configuration::SetProfileOn {
            source: Muid::new(PEER).unwrap(),
            format: ProfileFormat::current(target_at(address, channels)),
            destination: own,
            profile,
        }),
    ))
}

/// What a Report says: its state, address, Profile and count.
fn reports(actions: &[CiAction]) -> Vec<(ProfileState, CiDeviceId, ProfileId, ProfileChannels)> {
    sent(actions)
        .into_iter()
        .filter_map(|message| match message {
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileEnabled(
                profile_configuration::ProfileEnabled {
                    format, profile, ..
                },
            )) => Some((
                ProfileState::Enabled,
                format.address(),
                *profile,
                format.channels()?,
            )),
            CiMessage::ProfileConfiguration(profile_configuration::Message::ProfileDisabled(
                profile_configuration::ProfileDisabled {
                    format, profile, ..
                },
            )) => Some((
                ProfileState::Disabled,
                format.address(),
                *profile,
                format.channels()?,
            )),
            _ => None,
        })
        .collect()
}

fn mpe() -> ProfileOfferEntry {
    ProfileOfferEntry::new(ProfileChannels::new(15).unwrap())
}

/// Spec: m2-120/3.4#2
#[test]
fn an_mpe_zone_that_shares_a_channel_with_an_enabled_zone_is_refused() {
    let offer = ProfileOffer::try_from(vec![
        (channel(0), ProfileZone::PROFILE, mpe()),
        (channel(7), ProfileZone::PROFILE, mpe()),
        (channel(8), ProfileZone::PROFILE, mpe()),
    ])
    .unwrap();
    let (mut device, own) = device(&offer);
    let now = Instant::now();
    let first = collected(|out| {
        device.on_message(&set_on(own, channel(0), 8, ProfileZone::PROFILE), now, out)
    });
    assert_eq!(reports(&first)[0].0, ProfileState::Enabled);
    // Channels 8..=15 follow Manager 0's zone of 8 Channels: a zone from Channel 7 is shared.
    let second = collected(|out| {
        device.on_message(&set_on(own, channel(7), 4, ProfileZone::PROFILE), now, out)
    });
    assert_eq!(
        reports(&second),
        [(
            ProfileState::Disabled,
            channel(7),
            ProfileZone::PROFILE,
            ProfileChannels::new(15).unwrap()
        )]
    );
    assert_eq!(second.len(), 1);
    // A zone clear of the first is accepted, and the two are held together.
    let clear = collected(|out| {
        device.on_message(&set_on(own, channel(8), 8, ProfileZone::PROFILE), now, out)
    });
    assert_eq!(
        reports(&clear)[0].0,
        ProfileState::Enabled,
        "Channels 8 to 15 are free"
    );
    let zones = mpe_zones(device.profiles());
    assert!(zones.refused.is_empty());
    assert_eq!(zones.zones.map(|set| set.zones().count()), Some(2));
}

#[test]
fn an_mpe_count_that_is_no_zone_is_refused() {
    let offer = ProfileOffer::try_from(vec![(channel(0), ProfileZone::PROFILE, mpe())]).unwrap();
    let (mut device, own) = device(&offer);
    let actions = collected(|out| {
        device.on_message(
            &set_on(own, channel(0), 1, ProfileZone::PROFILE),
            Instant::now(),
            out,
        )
    });
    assert_eq!(reports(&actions)[0].0, ProfileState::Disabled);
}

/// Spec: m2-120/3.4#1
#[test]
fn an_offer_refuses_an_mpe_zone_that_is_no_zone_or_overlaps_an_enabled_one() {
    let mpe = |n| mpe().enabled(ProfileChannels::new(n).unwrap());
    let mpe_at = |zones: &[(u8, u16)]| {
        ProfileOffer::try_from(
            zones
                .iter()
                .map(|&(at, n)| (channel(at), ProfileZone::PROFILE, mpe(n)))
                .collect::<Vec<_>>(),
        )
        .and_then(|offer| offer.admitted(&MpeProfileRule))
    };
    let refused = |at: u8| OfferError::NotAdmitted {
        address: channel(at),
        profile: ProfileZone::PROFILE,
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
        ProfileOffer::try_from(vec![
            (channel(0), ProfileZone::PROFILE, mpe(8)),
            (
                channel(7),
                ProfileZone::PROFILE,
                ProfileOfferEntry::new(ProfileChannels::new(15).unwrap())
            ),
        ])
        .and_then(|offer| offer.admitted(&MpeProfileRule))
        .is_ok()
    );
}

#[test]
fn a_refusal_the_table_already_holds_never_blocks_a_zone_that_is_clear() {
    // Two enabled zones that share Channels, which an admitted offer cannot make.
    let mpe_enabled = |count| mpe().enabled(ProfileChannels::new(count).unwrap());
    let offer = ProfileOffer::try_from(vec![
        (channel(0), ProfileZone::PROFILE, mpe_enabled(8)),
        (channel(4), ProfileZone::PROFILE, mpe_enabled(4)),
        (channel(12), ProfileZone::PROFILE, mpe()),
    ])
    .unwrap();
    let (mut device, own) = device(&offer);
    assert!(!mpe_zones(device.profiles()).refused.is_empty());
    let actions = collected(|out| {
        device.on_message(
            &set_on(own, channel(12), 2, ProfileZone::PROFILE),
            Instant::now(),
            out,
        )
    });
    assert_eq!(reports(&actions)[0].0, ProfileState::Enabled);
}
