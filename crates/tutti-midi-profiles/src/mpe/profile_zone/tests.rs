use super::*;
use crate::{ControllerSupport, MpeChannels, MpeFeatures, PitchBendSupport, ZoneSet};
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
        let set = ZoneSet::single(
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
        let back = serde_json::from_str::<ZoneSet<ProfileZone>>(&json).unwrap();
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
        assert!(serde_json::from_value::<ZoneSet<ProfileZone>>(overlapping).is_err());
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
