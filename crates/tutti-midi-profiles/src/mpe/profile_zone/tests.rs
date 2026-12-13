use super::*;
use crate::{ControllerSupport, MpeChannels, MpeFeatures, PitchBendSupport};
use tutti_ump::U7;

fn ch(n: u8) -> MidiChannel {
    MidiChannel::new(n).unwrap()
}

fn pzone(manager: u8, channels: u8) -> ProfileZone {
    ProfileZone::new(
        MpeZoneSpan::new(ch(manager), MpeChannels::new(channels).unwrap())
            .expect("a layout that fits"),
        ProfileZone::DEFAULT_RANGE,
    )
}

/// M2-120 section 4.8: a receiver that declared nothing is taken to use Pitch
/// Bend, Channel Pressure and Control Change 74, the three MPE uses by default.
#[test]
fn a_zone_starts_with_the_default_features_and_takes_others() {
    let default = pzone(0, 4).features();
    assert_eq!(default.pitch_bend, PitchBendSupport::Supported);
    assert_eq!(default.channel_pressure, ControllerSupport::ControlChange);
    assert_eq!(default.third_dimension, ControllerSupport::ControlChange);
    let declared = MpeFeatures {
        channel_pressure: ControllerSupport::Bipolar,
        ..default
    };
    assert_eq!(pzone(0, 4).with_features(declared).features(), declared);
    assert_ne!(pzone(0, 4).with_features(declared), pzone(0, 4));
}

/// M2-120 section 3.5: a Profile starts at 48 for the Manager and for every Member.
/// Spec: m2-120/3.5#4
#[test]
fn the_profile_defaults_the_manager_and_members_to_48() {
    assert_eq!(
        ProfileZone::DEFAULT_RANGE,
        PitchBendSensitivity::from_semitones(U7::new(48).unwrap())
    );
    assert_eq!(pzone(0, 4).range(), ProfileZone::DEFAULT_RANGE);
}

/// M2-120 appendix A: the Number of Channels counts the Manager and the
/// Members, and a zone is a Manager with at least one Member that fits in the
/// sixteen channels.
/// M2-120 section 2.2: the Manager is the zone's lowest channel, and the
/// Members are the channels above it, on any Manager.
#[test]
fn the_manager_is_the_lowest_channel_and_the_members_follow_it() {
    let z = pzone(4, 5);
    assert_eq!(z.manager(), ch(4));
    assert_eq!(z.span().channels().get(), 5);
    assert_eq!(
        z.span().members().map(MidiChannel::get).collect::<Vec<_>>(),
        [5, 6, 7, 8]
    );
    for c in MidiChannel::all() {
        let (manager, member) = (c.get() == 4, (5..=8).contains(&c.get()));
        assert_eq!(z.span().contains(c), manager || member, "channel {c:?}");
        assert_eq!(z.span().members().any(|m| m == c), member, "channel {c:?}");
    }
}

/// M2-120 section 3.4: zones never share a channel; a set refuses one that does,
/// and is the same set whichever order its zones were added.
/// Spec: m2-120/3.4#1
#[test]
fn profile_zones_never_share_a_channel_and_a_set_has_no_order() {
    let low = pzone(0, 4);
    let mid = pzone(4, 4);
    let high = pzone(8, 8);
    assert_eq!(ProfileZones::single(low).with(pzone(3, 2)), None);
    assert_eq!(ProfileZones::single(low).with(low), None);
    assert_eq!(ProfileZones::single(high).with(pzone(7, 2)), None);
    let a = ProfileZones::single(low)
        .with(mid)
        .and_then(|s| s.with(high))
        .expect("disjoint zones");
    let b = ProfileZones::single(high)
        .with(low)
        .and_then(|s| s.with(mid))
        .expect("disjoint zones");
    assert_eq!(a, b);
    assert_eq!(
        a.zones().map(|z| z.manager().get()).collect::<Vec<_>>(),
        [0, 4, 8]
    );
    assert_eq!(a.zone_of(ch(6)), Some(&mid));
    assert_eq!(a.zone_of(ch(8)), Some(&high));
}

/// Two channels is the least a Profile zone has, so eight zones fill the sixteen
/// channels and a ninth cannot be added.
#[test]
fn eight_profile_zones_fill_the_channels_and_a_ninth_is_refused() {
    let mut set = ProfileZones::single(pzone(0, 2));
    for manager in (2..16).step_by(2) {
        set = set.with(pzone(manager, 2)).expect("fits");
    }
    assert_eq!(set.zones().count(), ProfileZones::MAX);
    assert!(MidiChannel::all().all(|c| set.zone_of(c).is_some()));
    for manager in 0..15 {
        assert_eq!(set.with(pzone(manager, 2)), None, "manager {manager}");
    }
}

/// A zone sharing a channel with an earlier one is refused, whole (M2-120
/// section 3.4), and a list of no zone is no set.
#[test]
fn a_profile_zone_sharing_a_channel_with_an_earlier_one_is_refused() {
    let set = ProfileZones::single(pzone(8, 4));
    assert_eq!(set.with(pzone(10, 4)), None);
    assert_eq!(set.with(pzone(8, 4)), None);
    assert_eq!(
        set.with(pzone(0, 4)),
        Some(ProfileZones::single(pzone(0, 4)).with(pzone(8, 4)).unwrap())
    );
    assert_eq!(
        ProfileZones::try_from(vec![pzone(8, 4), pzone(10, 4), pzone(0, 4)]),
        Err(ProfileZonesError::Overlap)
    );
    assert_eq!(
        ProfileZones::try_from(vec![pzone(8, 4), pzone(0, 4)]),
        Ok(ProfileZones::single(pzone(0, 4)).with(pzone(8, 4)).unwrap())
    );
    assert_eq!(
        ProfileZones::try_from(Vec::new()),
        Err(ProfileZonesError::Empty)
    );
}

/// A Profile zone starts with a polyphonic Channel Response and keeps the one it is given.
#[test]
fn a_zone_keeps_its_channel_response() {
    let profile = pzone(0, 4);
    assert_eq!(profile.response(), ChannelResponse::Polyphonic);
    assert_eq!(
        profile
            .with_response(ChannelResponse::Monophonic)
            .response(),
        ChannelResponse::Monophonic
    );
}

#[cfg(feature = "serde")]
mod serde_tests {
    use super::*;

    /// A persisted Profile zone and set are read back through the check too.
    #[test]
    fn a_persisted_profile_zone_is_read_back_through_its_check() {
        let bipolar = MpeFeatures {
            channel_pressure: ControllerSupport::Bipolar,
            third_dimension: ControllerSupport::Unsupported,
            ..MpeFeatures::default()
        };
        let set = ProfileZones::single(
            pzone(0, 4)
                .with_response(ChannelResponse::Monophonic)
                .with_features(bipolar),
        )
        .with(ProfileZone::new(
            MpeZoneSpan::new(ch(8), MpeChannels::new(8).unwrap()).unwrap(),
            PitchBendSensitivity::from_semitones(U7::new(24).unwrap()),
        ))
        .unwrap();
        let json = serde_json::to_string(&set).unwrap();
        let back = serde_json::from_str::<ProfileZones>(&json).unwrap();
        assert_eq!(back, set);
        assert_eq!(back.zone_of(ch(0)).unwrap().features(), bipolar);

        let mut bad = serde_json::to_value(pzone(0, 4)).unwrap();
        bad["span"] = serde_json::json!([0, 1]);
        assert!(serde_json::from_value::<ProfileZone>(bad).is_err());
        let mut bad = serde_json::to_value(pzone(0, 4)).unwrap();
        bad["span"] = serde_json::json!([15, 4]);
        assert!(serde_json::from_value::<ProfileZone>(bad).is_err());
        assert_eq!(
            serde_json::to_value(pzone(0, 4)).unwrap()["span"],
            serde_json::json!([0, 4])
        );
        let overlapping = serde_json::to_value([pzone(0, 4), pzone(3, 2)]).unwrap();
        assert!(serde_json::from_value::<ProfileZones>(overlapping).is_err());
    }

    /// A zone persisted before it carried features reads with the features of a
    /// receiver that answered nothing.
    #[test]
    fn a_persisted_zone_without_features_has_the_default() {
        let mut old = serde_json::to_value(pzone(0, 4)).unwrap();
        old.as_object_mut().unwrap().remove("features");
        let zone = serde_json::from_value::<ProfileZone>(old).unwrap();
        assert_eq!(zone, pzone(0, 4));
        assert_eq!(zone.features(), MpeFeatures::default());
    }
}
