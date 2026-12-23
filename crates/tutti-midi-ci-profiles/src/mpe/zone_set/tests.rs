use super::*;
use tutti_mpe::{profile, zone::MemberCount};

fn channel(n: u8) -> MidiChannel {
    MidiChannel::new(n).unwrap()
}

fn span(manager: u8, channels: u8) -> profile::Zone {
    profile::Zone::new(channel(manager), MemberCount::new(channels - 1).unwrap())
        .expect("a layout that fits")
}

fn profile_zone(manager: u8, channels: u8) -> Zone {
    Zone::new(span(manager, channels), Zone::DEFAULT_RANGE)
}

/// M2-120 section 3.4: zones never share a channel; a set refuses one that does, naming both, and
/// is the same set whichever order its zones were added.
/// Spec: m2-120/3.4#1
#[test]
fn zones_never_share_a_channel_and_a_set_has_no_order() {
    let (low, mid, high) = (profile_zone(0, 4), profile_zone(4, 4), profile_zone(8, 8));
    assert_eq!(
        ZoneSet::single(low).with(profile_zone(3, 2)),
        Err(OverlapError {
            existing: span(0, 4),
            added: span(3, 2)
        })
    );
    assert!(ZoneSet::single(low).with(low).is_err());
    assert!(ZoneSet::single(high).with(profile_zone(7, 2)).is_err());
    let a = ZoneSet::single(low)
        .with(mid)
        .and_then(|s| s.with(high))
        .expect("disjoint zones");
    let b = ZoneSet::single(high)
        .with(low)
        .and_then(|s| s.with(mid))
        .expect("disjoint zones");
    assert_eq!(a, b);
    assert_eq!(
        a.zones().map(|z| z.manager().get()).collect::<Vec<_>>(),
        [0, 4, 8]
    );
    assert_eq!(a.zone_of(channel(6)), Some(mid));
    assert_eq!(a.zone_of(channel(8)), Some(high));
}

/// Two channels is the least a zone has, so eight zones fill the sixteen channels and a ninth
/// cannot be added, of spans as of Profile zones.
#[test]
fn eight_zones_fill_the_channels_and_a_ninth_is_refused() {
    let mut zones = ZoneSet::single(profile_zone(0, 2));
    let mut spans = ZoneSet::single(span(0, 2));
    for manager in (2..16).step_by(2) {
        zones = zones.with(profile_zone(manager, 2)).expect("fits");
        spans = spans.with(span(manager, 2)).expect("fits");
    }
    assert_eq!(zones.zones().count(), ZoneSet::<Zone>::MAX);
    assert_eq!(spans.zones().count(), ZoneSet::<profile::Zone>::MAX);
    assert!(MidiChannel::all().all(|c| zones.zone_of(c).is_some()));
    for manager in 0..15 {
        assert!(
            zones.with(profile_zone(manager, 2)).is_err(),
            "manager {manager}"
        );
        assert!(spans.with(span(manager, 2)).is_err(), "manager {manager}");
    }
}

/// A list of zones is a set only when it holds one and none shares a channel with an earlier.
#[test]
fn a_list_of_zones_is_a_set_when_it_has_one_and_they_share_no_channel() {
    assert_eq!(
        ZoneSet::try_from(vec![
            profile_zone(8, 4),
            profile_zone(10, 4),
            profile_zone(0, 4)
        ]),
        Err(ZoneSetError::Overlap(OverlapError {
            existing: span(8, 4),
            added: span(10, 4)
        }))
    );
    assert_eq!(
        ZoneSet::try_from(vec![profile_zone(8, 4), profile_zone(0, 4)]),
        Ok(ZoneSet::single(profile_zone(0, 4))
            .with(profile_zone(8, 4))
            .unwrap())
    );
    assert_eq!(
        ZoneSet::<Zone>::try_from(Vec::new()),
        Err(ZoneSetError::Empty)
    );
}
