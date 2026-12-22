use super::*;

fn member_count(n: u8) -> MemberCount {
    MemberCount::new(n).unwrap()
}

/// M2-120 §3.1: a Profile zone is its Manager Channel and the Member Channels above it, and
/// ends by Channel 16: the Manager at channel number `m` with `n` Members fits when `m + n <= 15`.
/// Spec: m2-120/3.1#1
#[test]
fn a_profile_zone_ends_by_channel_16() {
    for manager in 0..=15u8 {
        for members in 1..=15u8 {
            let zone = Zone::new(MidiChannel::new(manager).unwrap(), member_count(members));
            assert_eq!(
                zone.is_some(),
                manager + members <= 15,
                "{manager} + {members}"
            );
        }
    }
}

/// M2-120 §2.1: the Manager Channel is the lowest and the Members are contiguous above it.
/// Spec: m2-120/2.1#1
#[test]
fn a_profile_zone_has_its_manager_and_the_members_above() {
    let zone = Zone::new(MidiChannel::new(4).unwrap(), member_count(3)).unwrap();
    let members: Vec<u8> = zone.member_channels().map(MidiChannel::get).collect();
    assert_eq!(members, [5, 6, 7]);
    for n in 0..=15u8 {
        assert_eq!(
            zone.contains(MidiChannel::new(n).unwrap()),
            (4..=7).contains(&n)
        );
    }
}

/// Two Profile zones overlap when they share a channel, Manager or Member.
#[test]
fn two_profile_zones_overlap_when_they_share_a_channel() {
    let zone = |manager, members| {
        Zone::new(MidiChannel::new(manager).unwrap(), member_count(members)).unwrap()
    };
    assert!(zone(0, 3).overlaps(zone(3, 2)), "Channel 4 is in both");
    assert!(!zone(0, 3).overlaps(zone(4, 2)));
    assert!(zone(4, 2).overlaps(zone(0, 4)));
}

/// A zone is saved as its Manager Channel and Member count, and a pair that runs past channel 16
/// is refused when read back (M2-120 §3.1).
/// Spec: m2-120/3.1#1
#[cfg(feature = "serde")]
#[test]
fn a_saved_zone_past_channel_16_is_refused() {
    let zone = Zone::new(MidiChannel::new(14).unwrap(), member_count(1)).unwrap();
    let json = serde_json::to_string(&zone).unwrap();
    assert_eq!(serde_json::from_str::<Zone>(&json).unwrap(), zone);
    let past = serde_json::to_value((MidiChannel::new(15).unwrap(), member_count(1))).unwrap();
    assert!(serde_json::from_value::<Zone>(past).is_err());
}
