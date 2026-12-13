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
    for z in [Side::Lower, Side::Upper] {
        for n in 1..=15 {
            assert_eq!(zone(z, n).layout().member_count().get(), n);
        }
    }
}

/// RP-053's channel layout for every zone shape: which channel is the manager,
/// which span the members occupy, and that the two roles never overlap.
#[test]
fn zone_layout_places_manager_and_members_per_rp053() {
    // (zone, members, manager channel, inclusive member span)
    let cases = [
        (Side::Lower, 10, 0u8, (1u8, 10u8)),
        (Side::Upper, 5, 15, (10, 14)),
        // The maximum zone: 15 members leave exactly the manager channel out.
        (Side::Lower, 15, 0, (1, 15)),
        (Side::Upper, 15, 15, (0, 14)),
        (Side::Lower, 1, 0, (1, 1)),
        (Side::Upper, 1, 15, (14, 14)),
    ];
    for (z, n, manager, (first, last)) in cases {
        let config = zone(z, n);
        let label = format!("{z:?} x{n}");
        assert_eq!(
            config.layout().manager_channel(),
            ch(manager),
            "manager of {label}"
        );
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
                config.layout().contains(ch(c)),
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
        let lower = Layout::new(Side::Lower, count);
        assert_eq!(lower.manager_channel(), ch(0));
        assert_eq!(
            lower
                .member_channels()
                .map(MidiChannel::get)
                .collect::<Vec<_>>(),
            (1..=n).collect::<Vec<_>>()
        );
        let upper = Layout::new(Side::Upper, count);
        assert_eq!(upper.manager_channel(), ch(15));
        assert_eq!(
            upper
                .member_channels()
                .map(MidiChannel::get)
                .collect::<Vec<_>>(),
            (15 - n..=14).collect::<Vec<_>>()
        );
        assert_eq!((lower.side(), upper.side()), (Side::Lower, Side::Upper));
        for layout in [lower, upper] {
            assert_eq!(layout.member_count(), count);
            assert_eq!(layout.member_channels().len(), usize::from(n));
            assert_eq!(layout.member_channels().next(), Some(layout.first_member()));
            assert!(!layout.is_member_channel(layout.manager_channel()));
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
            let lower = Layout::new(Side::Lower, MemberCount::new(l).unwrap());
            let upper = Layout::new(Side::Upper, MemberCount::new(u).unwrap());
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
            let span = Span::new(MidiChannel::new(manager).unwrap(), member_count(members));
            assert_eq!(
                span.is_some(),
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
    let span = Span::new(MidiChannel::new(4).unwrap(), member_count(3)).unwrap();
    let members: Vec<u8> = span.member_channels().map(MidiChannel::get).collect();
    assert_eq!(members, [5, 6, 7]);
    for n in 0..=15u8 {
        assert_eq!(
            span.contains(MidiChannel::new(n).unwrap()),
            (4..=7).contains(&n)
        );
    }
}

/// Two Profile zones overlap when they share a channel, Manager or Member.
#[test]
fn two_profile_zones_overlap_when_they_share_a_channel() {
    let at = |manager, members| {
        Span::new(MidiChannel::new(manager).unwrap(), member_count(members)).unwrap()
    };
    assert!(at(0, 3).overlaps(at(3, 2)), "Channel 4 is in both");
    assert!(!at(0, 3).overlaps(at(4, 2)));
    assert!(at(4, 2).overlaps(at(0, 4)));
}

/// A zone is saved as its Manager Channel and Member count, and a pair that runs past channel 16
/// is refused when read back (M2-120 §3.1).
/// Spec: m2-120/3.1#1
#[cfg(feature = "serde")]
#[test]
fn a_saved_zone_past_channel_16_is_refused() {
    let span = Span::new(MidiChannel::new(14).unwrap(), member_count(1)).unwrap();
    let json = serde_json::to_string(&span).unwrap();
    assert_eq!(serde_json::from_str::<Span>(&json).unwrap(), span);
    let past = serde_json::to_value((MidiChannel::new(15).unwrap(), member_count(1))).unwrap();
    assert!(serde_json::from_value::<Span>(past).is_err());
}
