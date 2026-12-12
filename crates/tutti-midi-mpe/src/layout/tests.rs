use super::*;
use crate::{Mpe11Zone, testing::*};

/// RP-053: a zone has 1 to 15 member channels (a count of 0 in an MCM disables
/// the zone and is not a zone), so no `MemberCount` is outside that range.
#[test]
fn a_zone_has_one_to_fifteen_members() {
    assert_eq!(MemberCount::new(0), None, "0 members is no zone");
    assert_eq!(MemberCount::new(16), None);
    assert_eq!(MemberCount::new(255), None);
    for z in [MpeZone::Lower, MpeZone::Upper] {
        for n in 1..=15 {
            assert_eq!(zone(z, n).member_count().get(), n);
        }
    }
    assert_eq!(
        Mpe11Zone::lower(MemberCount::new(7).unwrap(), MANAGER, MEMBER),
        Mpe11Zone::new(
            MpeZone::Lower,
            MemberCount::new(7).unwrap(),
            MANAGER,
            MEMBER
        )
    );
    assert_eq!(
        Mpe11Zone::upper(MemberCount::new(7).unwrap(), MANAGER, MEMBER),
        Mpe11Zone::new(
            MpeZone::Upper,
            MemberCount::new(7).unwrap(),
            MANAGER,
            MEMBER
        )
    );
}

/// RP-053's channel layout for every zone shape: which channel is the manager,
/// which span the members occupy, and that the two roles never overlap.
#[test]
fn zone_layout_places_manager_and_members_per_rp053() {
    // (zone, members, manager channel, inclusive member span)
    let cases = [
        (MpeZone::Lower, 10, 0u8, (1u8, 10u8)),
        (MpeZone::Upper, 5, 15, (10, 14)),
        // The maximum zone: 15 members leave exactly the manager channel out.
        (MpeZone::Lower, 15, 0, (1, 15)),
        (MpeZone::Upper, 15, 15, (0, 14)),
        (MpeZone::Lower, 1, 0, (1, 1)),
        (MpeZone::Upper, 1, 15, (14, 14)),
    ];
    for (z, n, manager, (first, last)) in cases {
        let config = zone(z, n);
        let label = format!("{z:?} x{n}");
        assert_eq!(config.manager_channel(), ch(manager), "manager of {label}");
        assert!(config.layout().is_manager_channel(ch(manager)), "{label}");

        let members: Vec<u8> = config
            .layout()
            .member_channels()
            .map(MidiChannel::get)
            .collect();
        assert_eq!(
            members,
            (first..=last).collect::<Vec<_>>(),
            "span of {label}, ascending"
        );
        assert_eq!(
            config.layout().first_member(),
            ch(first),
            "first member of {label}"
        );
        // Every channel has exactly the role the span says, and the manager is
        // never a member.
        for c in 0..16 {
            let is_member = (first..=last).contains(&c);
            assert_eq!(
                config.layout().is_member_channel(ch(c)),
                is_member,
                "{label} ch {c}"
            );
            assert_eq!(
                config.layout().is_manager_channel(ch(c)),
                c == manager,
                "{label} ch {c}"
            );
            assert_eq!(
                config.layout().handles_channel(ch(c)),
                is_member || c == manager,
                "{label} ch {c}"
            );
        }
    }
}
