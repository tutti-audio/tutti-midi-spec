//! M2-120 §2.1, §3.1 and §3.4: the channels of a Profile zone, and zones that
//! share none.

use tutti_midi_ci::profile_configuration::NumberOfChannels;
use tutti_midi_ci_profiles::mpe::{self, ZoneSet};
use tutti_midi1::MidiChannel;
use tutti_mpe::{profile, zone::MemberCount};

fn channel(n: u8) -> MidiChannel {
    MidiChannel::new(n).unwrap()
}

/// The zone of `channels` Number of NumberOfChannels from `manager`.
fn span(manager: u8, channels: u16) -> profile::Zone {
    mpe::zone_from_number_of_channels(channel(manager), NumberOfChannels::new(channels).unwrap())
        .unwrap()
}

/// Spec: m2-120/2.1#1
#[test]
fn a_zone_has_a_manager_and_one_to_fifteen_members() {
    // §2.1: a Manager Channel and one or more Member NumberOfChannels; the Number of NumberOfChannels counts both.
    for count in [0, 1, 17] {
        assert_eq!(
            mpe::zone_from_number_of_channels(channel(0), NumberOfChannels::new(count).unwrap()),
            None,
            "{count}"
        );
    }
    for count in [2u16, 16] {
        let zone = span(0, count);
        assert_eq!(u16::from(zone.member_count().get()) + 1, count);
        assert_eq!(
            mpe::number_of_channels(zone),
            NumberOfChannels::new(count).unwrap()
        );
    }
}

#[test]
fn a_zone_past_channel_16_is_refused() {
    let members = MemberCount::new(1).unwrap();
    assert_eq!(profile::Zone::new(channel(15), members), None);
    assert_eq!(profile::Zone::new(channel(14), members), Some(span(14, 2)));
}

#[test]
fn a_zone_ends_by_channel_16() {
    for (manager, count, fits) in [(0, 16, true), (14, 2, true), (15, 2, false), (4, 13, false)] {
        let zone = mpe::zone_from_number_of_channels(
            channel(manager),
            NumberOfChannels::new(count).unwrap(),
        );
        assert_eq!(zone.is_some(), fits, "{count} channels from {manager}");
    }
}

#[test]
fn the_members_are_the_channels_above_the_manager() {
    let zone = span(2, 6);
    assert!(zone.member_channels().eq((3..8).map(channel)));
    assert!(zone.contains(channel(2)) && zone.contains(channel(7)));
    assert!(!zone.contains(channel(1)) && !zone.contains(channel(8)));
}

#[test]
fn zones_overlap_when_they_share_a_channel_and_not_when_they_touch() {
    // §3.4.
    assert!(span(0, 4).overlaps(span(3, 4)));
    assert!(span(3, 4).overlaps(span(0, 4)));
    assert!(span(0, 8).overlaps(span(2, 2)));
    assert!(!span(0, 4).overlaps(span(4, 4)));
}

#[test]
fn a_set_is_ordered_by_manager_whatever_the_order_added() {
    let set = ZoneSet::single(span(8, 8)).with(span(0, 8)).unwrap();
    let managers: Vec<u8> = set.zones().map(|z| z.manager_channel().get()).collect();
    assert_eq!(managers, [0, 8]);
    assert_eq!(set.zone_of(channel(7)), Some(span(0, 8)));
    assert_eq!(set.zone_of(channel(8)), Some(span(8, 8)));
}

#[test]
fn a_zone_that_shares_a_channel_is_refused_with_both() {
    let kept = span(0, 4);
    let added = span(3, 4);
    assert_eq!(
        ZoneSet::single(kept).with(added),
        Err(mpe::OverlapError {
            existing: kept,
            added
        })
    );
}

#[test]
fn sixteen_channels_hold_eight_zones_and_no_ninth() {
    let mut set = ZoneSet::single(span(0, 2));
    for manager in (2..16).step_by(2) {
        set = set.with(span(manager, 2)).unwrap();
    }
    assert_eq!(set.zones().count(), ZoneSet::<profile::Zone>::MAX);
    assert!((0..15).all(|m| set.with(span(m, 2)).is_err()));
}
