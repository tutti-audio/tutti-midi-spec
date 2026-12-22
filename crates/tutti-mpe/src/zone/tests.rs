use super::*;
use crate::testing::*;
use tutti_midi1::U7;

/// RP-053: a zone has 1 to 15 member channels (a count of 0 in an MCM disables
/// the zone and is not a zone), so no `MemberCount` is outside that range.
#[test]
fn a_zone_has_one_to_fifteen_members() {
    assert_eq!(MemberCount::new(0), None, "0 members is no zone");
    assert_eq!(MemberCount::new(16), None);
    assert_eq!(MemberCount::new(255), None);
    for z in [Kind::Lower, Kind::Upper] {
        for n in 1..=15 {
            assert_eq!(zone(z, n).configuration().member_count().get(), n);
        }
    }
}

/// RP-053's channel configuration for every zone shape: which channel is the manager,
/// which span the members occupy, and that the two roles never overlap.
#[test]
fn zone_configuration_places_manager_and_members_per_rp053() {
    // (zone, members, manager channel, inclusive member span)
    let cases = [
        (Kind::Lower, 10, 0u8, (1u8, 10u8)),
        (Kind::Upper, 5, 15, (10, 14)),
        // The maximum zone: 15 members leave exactly the manager channel out.
        (Kind::Lower, 15, 0, (1, 15)),
        (Kind::Upper, 15, 15, (0, 14)),
        (Kind::Lower, 1, 0, (1, 1)),
        (Kind::Upper, 1, 15, (14, 14)),
    ];
    for (z, n, manager, (first, last)) in cases {
        let config = zone(z, n);
        let label = format!("{z:?} x{n}");
        assert_eq!(
            config.configuration().manager_channel(),
            channel(manager),
            "manager of {label}"
        );
        assert!(
            config.configuration().is_manager_channel(channel(manager)),
            "{label}"
        );

        let members: Vec<u8> = config
            .configuration()
            .member_channels()
            .map(MidiChannel::get)
            .collect();
        assert_eq!(
            members,
            (first..=last).collect::<Vec<_>>(),
            "span of {label}, ascending"
        );
        assert_eq!(
            config.configuration().lowest_member_channel(),
            channel(first),
            "first member of {label}"
        );
        // Every channel has exactly the role the span says, and the manager is
        // never a member.
        for c in 0..16 {
            let is_member = (first..=last).contains(&c);
            assert_eq!(
                config.configuration().is_member_channel(channel(c)),
                is_member,
                "{label} ch {c}"
            );
            assert_eq!(
                config.configuration().is_manager_channel(channel(c)),
                c == manager,
                "{label} ch {c}"
            );
            assert_eq!(
                config.configuration().contains(channel(c)),
                is_member || c == manager,
                "{label} ch {c}"
            );
        }
    }
}

/// M1-100 section 2.2.1: a zone is its Manager Channel and the Member Channels beside it, from
/// Channel 2 up for the Lower Zone and from Channel 15 down for the Upper one, and every count of
/// 1 to 15 fits the sixteen channels.
/// Spec: m1-100/2.2.1
#[test]
fn a_zone_occupies_its_end_of_the_sixteen_channels() {
    for n in 1..=15u8 {
        let count = MemberCount::new(n).unwrap();
        let lower = Configuration::new(Kind::Lower, count);
        assert_eq!(lower.manager_channel(), channel(0));
        assert_eq!(
            lower
                .member_channels()
                .map(MidiChannel::get)
                .collect::<Vec<_>>(),
            (1..=n).collect::<Vec<_>>()
        );
        let upper = Configuration::new(Kind::Upper, count);
        assert_eq!(upper.manager_channel(), channel(15));
        assert_eq!(
            upper
                .member_channels()
                .map(MidiChannel::get)
                .collect::<Vec<_>>(),
            (15 - n..=14).collect::<Vec<_>>()
        );
        assert_eq!((lower.kind(), upper.kind()), (Kind::Lower, Kind::Upper));
        for configuration in [lower, upper] {
            assert_eq!(configuration.member_count(), count);
            assert_eq!(configuration.member_channels().len(), usize::from(n));
            assert_eq!(
                configuration.member_channels().next(),
                Some(configuration.lowest_member_channel())
            );
            assert!(!configuration.is_member_channel(configuration.manager_channel()));
        }
    }
}

/// Two zones overlap exactly when a channel is in both, where the Lower Zone is Channels 1 to n + 1
/// and the Upper Zone Channels 16 - m to 16 (M1-100 section 2.2.1: the Manager Channel of one
/// zone may be a Member Channel of the other).
/// Spec: m1-100/2.2.1
#[test]
fn two_zones_overlap_when_they_share_a_channel() {
    for l in 1..=15u8 {
        for u in 1..=15u8 {
            let lower = Configuration::new(Kind::Lower, MemberCount::new(l).unwrap());
            let upper = Configuration::new(Kind::Upper, MemberCount::new(u).unwrap());
            let share = (0..=l).any(|c| c >= 15 - u);
            assert_eq!(lower.overlaps(upper), share, "lower {l}, upper {u}");
            assert_eq!(upper.overlaps(lower), share, "lower {l}, upper {u}");
            assert!(lower.overlaps(lower) && upper.overlaps(upper));
        }
    }
}

/// A member count is the data an MPE Configuration Message carries.
#[test]
fn a_member_count_is_a_seven_bit_data_value() {
    for n in 1..=15u8 {
        assert_eq!(U7::from(MemberCount::new(n).unwrap()).get(), n);
    }
}
