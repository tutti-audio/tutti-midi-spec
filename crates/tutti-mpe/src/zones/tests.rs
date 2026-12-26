use super::*;
use crate::testing::*;
use tutti_midi1::U7;
use tutti_midi1::{parameter_number::Cents, parameter_number::Rpn};

/// Spec: m1-100/rx/default-sensitivity
#[test]
fn the_bend_ranges_are_set_independently() {
    let config = ranged(
        Kind::Lower,
        5,
        PitchBendSensitivity::from_semitones(U7::new(96).unwrap()),
        MEMBER,
    );
    assert_eq!(
        config.pitch_bend_sensitivity(config.configuration().manager_channel()),
        PitchBendSensitivity::from_semitones(U7::new(96).unwrap())
    );
    assert_eq!(
        config.pitch_bend_sensitivity(channel(1)),
        PitchBendSensitivity::from_semitones(U7::new(48).unwrap()),
        "member range untouched"
    );
    assert_eq!(config.configuration().member_count().get(), 5);

    let config = ranged(
        Kind::Lower,
        5,
        MANAGER,
        PitchBendSensitivity::from_semitones(U7::new(12).unwrap()),
    );
    assert_eq!(
        config.pitch_bend_sensitivity(channel(1)),
        PitchBendSensitivity::from_semitones(U7::new(12).unwrap())
    );
    assert_eq!(
        config.pitch_bend_sensitivity(config.configuration().manager_channel()),
        PitchBendSensitivity::from_semitones(U7::new(2).unwrap()),
        "manager range untouched"
    );
}

/// **A zone starts at MPE's default ranges per role** (RP-053 / M1-100-UM,
/// Pitch Bend Sensitivity: the manager channel 2 semitones, every member 48,
/// what a receiver of an MCM resets to).
///
/// Spec: m1-100/rx/default-sensitivity
#[test]
fn zones_default_to_rp053_ranges_per_role() {
    for z in [Kind::Lower, Kind::Upper] {
        let config = zone(z, 7);
        assert_eq!(
            config.pitch_bend_sensitivity(config.configuration().manager_channel()),
            PitchBendSensitivity::from_semitones(U7::new(2).unwrap())
        );
        // Resolving by channel picks the right one for every member.
        for member in config.configuration().member_channels() {
            assert_eq!(
                config.pitch_bend_sensitivity(member),
                PitchBendSensitivity::from_semitones(U7::new(48).unwrap()),
                "member channel {member:?} must use the member range"
            );
        }
    }
}

/// Sixteen channels less two managers leave 14 to share: the lower zone takes
/// `1..=l` and the upper `15-u..=14`, disjoint exactly when `l + u <= 14`.
#[test]
fn two_zones_may_not_share_a_member_channel() {
    for l in 1..=15u8 {
        for u in 1..=15u8 {
            let zones = Zones::from_zone(zone(Kind::Lower, l)).with(zone(Kind::Upper, u));
            assert_eq!(zones.is_ok(), l + u <= 14, "lower {l}, upper {u}");
            if let Err(error) = zones {
                assert_eq!(error, zone::Error::Overlap);
            }
        }
    }
}

/// The MPE Configuration Message `[0xBn 0x65 0x00] [0xBn 0x64 0x06] [0xBn 0x06 <mm>]` of
/// M1-100 section 2.2.1 as a MIDI 2.0 Registered Controller, `mm` in the top 7 bits.
fn configuration_message(n: u8, mm: u8) -> mcm::Message {
    mcm::Message::try_from(
        triple_of(&registered(
            channel(n),
            Rpn::MPE_CONFIGURATION_MESSAGE,
            u32::from(mm) << 25,
        ))
        .unwrap(),
    )
    .unwrap()
}

/// What a receiver holds after each message in turn, from nothing.
fn receive(messages: &[mcm::Message]) -> Option<Zones> {
    messages
        .iter()
        .fold(None, |zones, &message| Zones::apply(zones, message))
}

/// The member channels of a zone, as the 1-based channel numbers the spec's figures label.
fn members_of(zone: &Zone) -> Vec<u8> {
    zone.configuration()
        .member_channels()
        .map(|channel| channel.get() + 1)
        .collect()
}

/// M1-100 Appendix B.1 to B.4: messages that share no channel configure each zone as stated:
/// the lower zone with 15 members (2 to 16); with 7 (2 to 8) and the upper off; the two
/// zones of 7 (2 to 8 and 9 to 15); the upper zone alone with 15 members (1 to 15).
///
/// Spec: m1-100/b.1, m1-100/b.2, m1-100/b.3, m1-100/b.4
#[test]
fn messages_that_share_no_channel_configure_each_zone_as_stated() {
    let zones = receive(&[configuration_message(0, 15)]).unwrap();
    assert_eq!(
        members_of(zones.zone(Kind::Lower).unwrap()),
        (2..=16).collect::<Vec<_>>()
    );
    assert!(zones.zone(Kind::Upper).is_none());

    let zones = receive(&[configuration_message(0, 7), configuration_message(15, 0)]).unwrap();
    assert_eq!(
        members_of(zones.zone(Kind::Lower).unwrap()),
        (2..=8).collect::<Vec<_>>()
    );
    assert!(zones.zone(Kind::Upper).is_none());

    let zones = receive(&[configuration_message(0, 7), configuration_message(15, 7)]).unwrap();
    assert_eq!(
        members_of(zones.zone(Kind::Lower).unwrap()),
        (2..=8).collect::<Vec<_>>()
    );
    assert_eq!(
        members_of(zones.zone(Kind::Upper).unwrap()),
        (9..=15).collect::<Vec<_>>()
    );

    let zones = receive(&[configuration_message(15, 15)]).unwrap();
    assert!(zones.zone(Kind::Lower).is_none());
    assert_eq!(
        members_of(zones.zone(Kind::Upper).unwrap()),
        (1..=15).collect::<Vec<_>>()
    );
}

/// M1-100 Appendix B.5: "the most recent MCM shall steal channels from the earlier MCM". The
/// lower zone of 7 members (channels 2 to 8) then an upper zone of `0x0B` = 11 members, which
/// by section 2.2.1 ("Member Channels assigned sequentially from Channel 15 downwards") are
/// channels 5 to 15: the lower zone keeps 2 to 4 (the counting of B.3).
///
/// Spec: m1-100/b.5, m1-100/2.2.1, m1-100/rx/configuration-message
#[test]
fn a_newer_zone_takes_the_channels_it_overlaps_from_the_older_one() {
    let zones = receive(&[configuration_message(0, 7), configuration_message(15, 11)]).unwrap();
    assert_eq!(members_of(zones.zone(Kind::Lower).unwrap()), vec![2, 3, 4]);
    assert_eq!(
        members_of(zones.zone(Kind::Upper).unwrap()),
        (5..=15).collect::<Vec<_>>()
    );

    // The same rule from the other kind: the upper zone first, the lower one newer.
    let zones = receive(&[configuration_message(15, 7), configuration_message(0, 11)]).unwrap();
    assert_eq!(
        members_of(zones.zone(Kind::Lower).unwrap()),
        (2..=12).collect::<Vec<_>>()
    );
    assert_eq!(
        members_of(zones.zone(Kind::Upper).unwrap()),
        vec![13, 14, 15]
    );
}

/// Figure 5 of M1-100 draws the upper zone as channels 6 to 15 (ten members) and the lower
/// zone as 2 to 5, while the message it illustrates sends `0x0B` = 11 members (the example
/// text's "11 Channels (6-15)" does not count to 11 either). This pins the drawing's figures
/// with the message that produces them, `0x0A`: the newer zone still takes what it overlaps.
///
/// Spec: m1-100/2.2.1
#[test]
fn a_newer_zone_of_ten_members_matches_figure_5_s_drawing() {
    let zones = receive(&[configuration_message(0, 7), configuration_message(15, 10)]).unwrap();
    assert_eq!(
        members_of(zones.zone(Kind::Lower).unwrap()),
        vec![2, 3, 4, 5]
    );
    assert_eq!(
        members_of(zones.zone(Kind::Upper).unwrap()),
        (6..=15).collect::<Vec<_>>()
    );
}

/// M1-100 Appendix B.6: the lower zone of 7 then an upper zone of `0x0E` = 14 members
/// (channels 2 to 15) leaves the lower zone "no longer any member channels", and "it shall
/// become deactivated". The other way round, an upper zone of 7 then a lower zone of 14
/// deactivates the upper.
///
/// Spec: m1-100/b.6, m1-100/2.2.1, m1-100/rx/configuration-message
#[test]
fn a_zone_left_with_no_members_is_deactivated() {
    let zones = receive(&[configuration_message(0, 7), configuration_message(15, 14)]).unwrap();
    assert!(zones.zone(Kind::Lower).is_none());
    assert_eq!(
        members_of(zones.zone(Kind::Upper).unwrap()),
        (2..=15).collect::<Vec<_>>()
    );

    let zones = receive(&[configuration_message(15, 7), configuration_message(0, 14)]).unwrap();
    assert!(zones.zone(Kind::Upper).is_none());
    assert_eq!(
        members_of(zones.zone(Kind::Lower).unwrap()),
        (2..=15).collect::<Vec<_>>()
    );

    // A zone that takes the other's manager channel (a lower zone of 15 members reaches
    // channel 16) leaves it no zone either.
    let zones = receive(&[configuration_message(15, 3), configuration_message(0, 15)]).unwrap();
    assert!(zones.zone(Kind::Upper).is_none());
}

/// M1-100 section 2.2.1: "Setting both Zones on the Manager Channels to use no Channels,
/// shall deactivate the MPE Mode", and a message that disables a zone that is not configured
/// changes nothing.
///
/// Spec: m1-100/2.2.1, m1-100/2.2.1#mode
#[test]
fn disabling_the_last_zone_leaves_no_zones() {
    assert_eq!(
        receive(&[configuration_message(0, 7), configuration_message(0, 0)]),
        None
    );
    assert_eq!(
        receive(&[
            configuration_message(0, 7),
            configuration_message(15, 7),
            configuration_message(0, 0),
            configuration_message(15, 0)
        ]),
        None
    );
    assert_eq!(receive(&[configuration_message(15, 0)]), None);
    let lower = receive(&[configuration_message(0, 7)]);
    assert_eq!(
        receive(&[configuration_message(0, 7), configuration_message(15, 0)]),
        lower
    );
}

/// A zone that keeps channels keeps its ranges; the zone a message configures
/// starts from the defaults of section 2.2.5 (2 and 48 semitones), the ones it replaces
/// included.
///
/// Spec: m1-100/2.2.1, m1-100/2.2.5
#[test]
fn a_shrunk_zone_keeps_its_ranges_and_a_configured_one_takes_the_defaults() {
    let wide = PitchBendSensitivity::from_semitones(U7::new(24).unwrap());
    let old = ranged(Kind::Lower, 7, wide, wide);
    let zones = Zones::apply(Some(Zones::from_zone(old)), configuration_message(15, 11)).unwrap();
    let lower = zones.zone(Kind::Lower).unwrap();
    assert_eq!(sensitivities(*lower), (wide, wide));
    let upper = zones.zone(Kind::Upper).unwrap();
    assert_eq!(sensitivities(*upper), (MANAGER, MEMBER));

    let zones = Zones::apply(Some(Zones::from_zone(old)), configuration_message(0, 7)).unwrap();
    let lower = zones.zone(Kind::Lower).unwrap();
    assert_eq!(sensitivities(*lower), (MANAGER, MEMBER));
}

/// For every pair of counts, an upper zone configured after a lower one leaves the lower
/// zone the members below the upper zone's lowest channel (`min(l, 14 - u)`), the zones
/// never share a channel, and the newer zone is as stated.
///
/// Spec: m1-100/2.2.1
#[test]
fn the_older_zone_keeps_the_channels_the_newer_leaves_for_every_count() {
    for l in 1..=15u8 {
        for u in 1..=15u8 {
            let zones =
                receive(&[configuration_message(0, l), configuration_message(15, u)]).unwrap();
            let kept = i16::from(l).min(14 - i16::from(u));
            assert_eq!(
                zones
                    .zone(Kind::Lower)
                    .map(|z| i16::from(z.configuration().member_count().get())),
                (kept > 0).then_some(kept),
                "lower {l} then upper {u}"
            );
            assert_eq!(
                zones
                    .zone(Kind::Upper)
                    .unwrap()
                    .configuration()
                    .member_count()
                    .get(),
                u
            );
            let rebuilt = Vec::from(zones);
            assert_eq!(Zones::try_from(rebuilt).ok(), Some(zones));
        }
    }
}

/// A set keeps one zone of each kind: a zone added of a kind takes the place of the
/// one there, unless it reaches the other kind's channels.
#[test]
fn a_set_has_one_zone_per_kind() {
    let (l, u) = (zone(Kind::Lower, 3), zone(Kind::Upper, 3));
    let both = Zones::from_zone(l).with(u).expect("a lower and an upper");
    assert_eq!(both, Zones::from_zone(u).with(l).unwrap(), "no order");
    assert_eq!(both.zones().count(), 2);
    for count in 1..=11 {
        let bigger = zone(Kind::Lower, count);
        let swapped = both.with(bigger).expect("fits below the upper zone");
        assert_eq!(swapped.zone(Kind::Lower), Some(&bigger), "lower {count}");
        assert_eq!(swapped.zone(Kind::Upper), Some(&u));
        assert_eq!(swapped.zones().count(), 2);
    }
    assert_eq!(
        both.with(zone(Kind::Lower, 12)),
        Err(zone::Error::Overlap),
        "12 + 3 > 14"
    );
    assert_eq!(
        both.with(zone(Kind::Upper, 12)),
        Err(zone::Error::Overlap),
        "3 + 12 > 14"
    );
    assert_eq!(
        Zones::from_zone(l).with(zone(Kind::Lower, 9)),
        Ok(Zones::from_zone(zone(Kind::Lower, 9)))
    );
}

#[test]
fn taking_a_zone_out_is_by_kind_and_the_last_leaves_no_set() {
    let (l, u) = (zone(Kind::Lower, 3), zone(Kind::Upper, 3));
    let both = Zones::from_zone(l).with(u).unwrap();
    assert_eq!(both.without(Kind::Lower), Some(Zones::from_zone(u)));
    assert_eq!(both.without(Kind::Upper), Some(Zones::from_zone(l)));
    let lower = Zones::from_zone(l);
    assert_eq!(lower.without(Kind::Upper), Some(lower), "no zone there");
    assert_eq!(lower.without(Kind::Lower), None);
}

#[test]
fn zones_answer_which_one_owns_a_channel() {
    let (l, u) = (zone(Kind::Lower, 5), zone(Kind::Upper, 4));
    let zones = Zones::from_zone(l).with(u).unwrap();
    assert_eq!(zones.zone(Kind::Lower), Some(&l));
    assert_eq!(zones.zone(Kind::Upper), Some(&u));
    assert_eq!(zones.zones().count(), 2);
    assert_eq!(zones.zone_of(channel(0)), Some(&l));
    assert_eq!(zones.zone_of(channel(5)), Some(&l));
    assert_eq!(zones.zone_of(channel(6)), None, "between the zones");
    assert_eq!(zones.zone_of(channel(11)), Some(&u));
    assert_eq!(zones.zone_of(channel(15)), Some(&u));

    let one = Zones::from_zone(l);
    assert_eq!(one.zone(Kind::Upper), None);
    assert_eq!(one.zone_of(channel(15)), None);
}

#[cfg(feature = "serde")]
mod serde_tests {
    use super::*;

    /// **An MPE setup survives being written and read back.**
    #[test]
    fn a_set_of_zones_round_trips_through_a_real_format() {
        let lower = zone(Kind::Lower, 10);
        let upper = zone(Kind::Upper, 4);
        for zones in [
            Zones::from_zone(lower),
            Zones::from_zone(upper),
            Zones::from_zone(lower).with(upper).unwrap(),
        ] {
            let json = serde_json::to_string(&zones).expect("serializes");
            let back: Zones = serde_json::from_str(&json).expect("deserializes");
            assert_eq!(back, zones, "round trip changed the zones: {json}");
        }
    }

    /// The two bend ranges keep their cents and stay distinct.
    #[test]
    fn the_bend_ranges_keep_their_cents() {
        // 2.5 semitones is not a whole-semitone range, so a semitone round trip would lose it.
        let fractional = PitchBendSensitivity::new(U7::new(2).unwrap(), Cents::new(50).unwrap());
        let config = ranged(Kind::Lower, 4, MANAGER, fractional);
        let back: Zone = serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        let (manager, member) = (channel(0), channel(1));
        assert_eq!(back.pitch_bend_sensitivity(member), fractional);
        assert_eq!(back, config);
        assert_ne!(
            back.pitch_bend_sensitivity(manager),
            back.pitch_bend_sensitivity(member)
        );
    }

    /// A document is read back through the constructor's check: a member count
    /// RP-053 refuses, or zones that overlap, never become a value.
    #[test]
    fn persisted_values_are_read_back_through_the_check() {
        let json = |count: u8| {
            let mut v = serde_json::to_value(zone(Kind::Lower, 3)).unwrap();
            v["configuration"]["member_count"] = count.into();
            v
        };
        assert!(serde_json::from_value::<Zone>(json(3)).is_ok());
        for bad in [0, 16, 200] {
            assert!(
                serde_json::from_value::<Zone>(json(bad)).is_err(),
                "{bad} members"
            );
        }
        // The same zones, written by hand past the constructor.
        let zones = |zones: &[Zone]| serde_json::to_value(zones).unwrap();
        let overlapping = zones(&[zone(Kind::Lower, 8), zone(Kind::Upper, 7)]);
        assert!(serde_json::from_value::<Zones>(overlapping).is_err());
        let twice = zones(&[zone(Kind::Lower, 2), zone(Kind::Lower, 3)]);
        assert!(serde_json::from_value::<Zones>(twice).is_err());
        assert!(serde_json::from_value::<Zones>(zones(&[])).is_err());
    }
}

/// A list of zones names why it is no set: none, or a shared channel (two zones of one kind share
/// their Manager Channel).
#[test]
fn a_list_of_zones_that_is_no_set_is_refused_by_name() {
    let (l, u) = (zone(Kind::Lower, 8), zone(Kind::Upper, 7));
    assert_eq!(Zones::try_from(Vec::new()), Err(zone::Error::Empty));
    assert_eq!(
        Zones::try_from(vec![l, zone(Kind::Lower, 2)]),
        Err(zone::Error::Overlap)
    );
    assert_eq!(
        Zones::try_from(vec![u, zone(Kind::Upper, 2)]),
        Err(zone::Error::Overlap)
    );
    assert_eq!(Zones::try_from(vec![l, u]), Err(zone::Error::Overlap));
    assert_eq!(
        Zones::try_from(vec![u, zone(Kind::Lower, 7)]),
        Ok(Zones::from_zone(u).with(zone(Kind::Lower, 7)).unwrap())
    );
}

/// **A zone starts at M1-100's defaults, set by role** (section 2.2.5): 2 semitones for the
/// Manager Channel and 48 for the Member Channels, and each setter changes its own role only.
/// Spec: m1-100/2.2.5#1
#[test]
fn a_zone_is_built_at_the_defaults_and_set_by_role() {
    let two = PitchBendSensitivity::from_semitones(U7::new(2).unwrap());
    let forty_eight = PitchBendSensitivity::from_semitones(U7::new(48).unwrap());
    assert_eq!(Zone::MANAGER_CHANNEL_DEFAULT, two);
    assert_eq!(Zone::MEMBER_CHANNEL_DEFAULT, forty_eight);
    let base = zone(Kind::Upper, 3);
    assert_eq!(sensitivities(base), (two, forty_eight));
    let wide = PitchBendSensitivity::from_semitones(U7::new(96).unwrap());
    let manager = base.with_manager_channel_pitch_bend_sensitivity(wide);
    assert_eq!(sensitivities(manager), (wide, forty_eight));
    let member = base.with_member_channel_pitch_bend_sensitivity(wide);
    assert_eq!(sensitivities(member), (two, wide));
}
