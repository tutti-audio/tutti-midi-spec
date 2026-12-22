use super::*;
use crate::channel_mode;
use crate::mpe::{ControllerSupport, Features, PitchBendSupport, ZoneSet};
use tutti_midi1::U7;
use tutti_midi1::parameter_number::PitchBendSensitivity;
use tutti_mpe::{profile, zone::MemberCount};
use tutti_ump::midi2::BendValue;
use tutti_units::Semitones;

fn channel(n: u8) -> MidiChannel {
    MidiChannel::new(n).unwrap()
}

fn pzone(manager: u8, channels: u8) -> Zone {
    Zone::new(
        profile::Zone::new(channel(manager), MemberCount::new(channels - 1).unwrap())
            .expect("a layout that fits"),
        Zone::DEFAULT_RANGE,
    )
}

/// M2-120 section 4.8: a receiver that declared nothing is taken to use Pitch
/// Bend, Channel Pressure and Control Change 74, the three MPE uses by default.
/// Spec: m2-120/4.8#1
#[test]
fn a_zone_starts_with_the_default_features_and_takes_others() {
    let default = pzone(0, 4).features();
    assert_eq!(default.pitch_bend, PitchBendSupport::PitchBendSupported);
    assert_eq!(default.channel_pressure, ControllerSupport::CcOnlySupported);
    assert_eq!(
        default.third_dimension_of_control,
        ControllerSupport::CcOnlySupported
    );
    let features = Features {
        channel_pressure: ControllerSupport::BipolarControllerSupported,
        ..default
    };
    assert_eq!(pzone(0, 4).with_features(features).features(), features);
    assert_ne!(pzone(0, 4).with_features(features), pzone(0, 4));
}

/// M2-120 section 3.5: a Profile starts at 48 for the Manager and for every Member.
/// Spec: m2-120/3.5#4, m2-120/rx/shared-bend-range
#[test]
fn the_profile_defaults_the_manager_and_members_to_48() {
    assert_eq!(
        Zone::DEFAULT_RANGE,
        PitchBendSensitivity::from_semitones(U7::new(48).unwrap())
    );
    assert_eq!(pzone(0, 4).range(), Zone::DEFAULT_RANGE);
}

/// M2-120 appendix A: the Number of Channels counts the Manager and the
/// Members, and a zone is a Manager with at least one Member that fits in the
/// sixteen channels.
/// M2-120 section 2.2: the Manager is the zone's lowest channel, and the
/// Members are the channels above it, on any Manager.
/// Spec: m2-120/2.2#1
#[test]
fn the_manager_is_the_lowest_channel_and_the_members_follow_it() {
    let z = pzone(4, 5);
    assert_eq!(z.manager(), channel(4));
    assert_eq!(z.span().member_count().get(), 4);
    assert_eq!(
        z.span()
            .member_channels()
            .map(MidiChannel::get)
            .collect::<Vec<_>>(),
        [5, 6, 7, 8]
    );
    for c in MidiChannel::all() {
        let (manager, member) = (c.get() == 4, (5..=8).contains(&c.get()));
        assert_eq!(z.span().contains(c), manager || member, "channel {c:?}");
        assert_eq!(
            z.span().member_channels().any(|m| m == c),
            member,
            "channel {c:?}"
        );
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
        let bipolar = Features {
            channel_pressure: ControllerSupport::BipolarControllerSupported,
            third_dimension_of_control: ControllerSupport::NoSupport,
            ..Features::default()
        };
        let set = ZoneSet::single(
            pzone(0, 4)
                .with_response(ChannelResponse::Monophonic)
                .with_features(bipolar),
        )
        .with(Zone::new(
            profile::Zone::new(channel(8), MemberCount::new(7).unwrap()).unwrap(),
            PitchBendSensitivity::from_semitones(U7::new(24).unwrap()),
        ))
        .unwrap();
        let json = serde_json::to_string(&set).unwrap();
        let back = serde_json::from_str::<ZoneSet<Zone>>(&json).unwrap();
        assert_eq!(back, set);
        assert_eq!(back.zone_of(channel(0)).unwrap().features(), bipolar);

        let mut bad = serde_json::to_value(pzone(0, 4)).unwrap();
        bad["span"] = serde_json::json!([0, 0]);
        assert!(serde_json::from_value::<Zone>(bad).is_err());
        let mut bad = serde_json::to_value(pzone(0, 4)).unwrap();
        bad["span"] = serde_json::json!([15, 4]);
        assert!(serde_json::from_value::<Zone>(bad).is_err());
        assert_eq!(
            serde_json::to_value(pzone(0, 4)).unwrap()["span"],
            serde_json::json!([0, 3])
        );
        let overlapping = serde_json::to_value([pzone(0, 4), pzone(3, 2)]).unwrap();
        assert!(serde_json::from_value::<ZoneSet<Zone>>(overlapping).is_err());
    }

    /// A zone persisted before it carried features reads with the features of a
    /// receiver that answered nothing.
    #[test]
    fn a_persisted_zone_without_features_has_the_default() {
        let mut old = serde_json::to_value(pzone(0, 4)).unwrap();
        old.as_object_mut().unwrap().remove("features");
        let zone = serde_json::from_value::<Zone>(old).unwrap();
        assert_eq!(zone, pzone(0, 4));
        assert_eq!(zone.features(), Features::default());
    }
}

fn is_near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// M2-120 Appendix C.2 and C.4: at a range of 48, a Member bend of +7 and a Manager bend of +2
/// Hundred Cent Units are the words `0x92AAAAAB` and `0x85555555`, which a receiver reads back as
/// 7 and 2, and 9 together.
/// Spec: m2-120/c.3#1
#[test]
fn the_appendix_c_examples_send_and_receive_as_the_specification_computes_them() {
    let zone = pzone(0, 4);
    let member = zone.bend_value(Semitones::new(7.0));
    let manager = zone.bend_value(Semitones::new(2.0));
    assert_eq!(member.get(), 0x92AA_AAAB);
    assert_eq!(manager.get(), 0x8555_5555);
    assert!(is_near(zone.bend_semitones(member).get(), 7.0));
    assert!(is_near(zone.bend_semitones(manager).get(), 2.0));
    assert!(is_near(zone.pitch_bend_total(manager, member).get(), 9.0));
}

/// M2-120 §4.3: Pitch Bend is linear across the sensitivity range, whose centre is no bend and
/// whose bottom is the whole range down.
/// Spec: m2-120/4.3#5
#[test]
fn pitch_bend_is_linear_across_the_range() {
    let zone = pzone(0, 4);
    assert_eq!(zone.bend_semitones(BendValue::CENTER).get(), 0.0);
    assert_eq!(zone.bend_semitones(BendValue::MIN).get(), -48.0);
    assert!(is_near(zone.bend_semitones(BendValue::MAX).get(), 48.0));
    let quarter = BendValue::new(0xA000_0000);
    let three_quarters = BendValue::new(0xE000_0000);
    let up = zone.bend_semitones(quarter).get();
    assert!(is_near(zone.bend_semitones(three_quarters).get(), 3.0 * up));
    // The sender equation's ends: the bottom, and the top it caps.
    assert_eq!(zone.bend_value(Semitones::new(-48.0)), BendValue::MIN);
    assert_eq!(zone.bend_value(Semitones::new(-96.0)), BendValue::MIN);
    assert_eq!(zone.bend_value(Semitones::new(48.0)), BendValue::MAX);
    assert_eq!(zone.bend_value(Semitones::new(0.0)), BendValue::CENTER);
}

/// M2-120 §3.6.1 and Appendix B: a note takes an unoccupied Member Channel, and when none is
/// free it shares the one with the fewest active notes.
/// Spec: m2-120/3.6.1#1, m2-120/3.6.1#2
#[test]
fn a_new_note_takes_a_free_member_channel_and_otherwise_the_least_busy_one() {
    let span = pzone(0, 4).span();
    let pick = |counts: [usize; 16]| {
        crate::mpe::assign_member(span, |c| counts[usize::from(c.get())]).get()
    };
    let mut counts = [0; 16];
    assert_eq!(pick(counts), 1);
    counts[1] = 1;
    assert_eq!(pick(counts), 2);
    counts[2] = 1;
    assert_eq!(pick(counts), 3);
    counts[3] = 1;
    // None is free: the lowest of the least busy.
    assert_eq!(pick(counts), 1);
    counts[1] = 2;
    assert_eq!(pick(counts), 2);
    // A zone elsewhere stays in its own Channels.
    let high = pzone(12, 4).span();
    assert_eq!(crate::mpe::assign_member(high, |_| 0).get(), 13);
}

/// M2-120 §3.3: entering or leaving MPE stops the notes and resets the controls on each Channel
/// of the zone, Manager and Members.
/// Spec: m2-120/3.3#1
#[test]
fn entering_or_leaving_the_profile_stops_notes_and_resets_controls_on_every_channel() {
    let reset: Vec<(u8, channel_mode::Message)> =
        crate::mpe::reset_on_enter_or_leave(pzone(2, 3).span())
            .map(|(channel, effect)| (channel.get(), effect))
            .collect();
    assert_eq!(
        reset,
        [
            (2, channel_mode::Message::AllSoundOff),
            (2, channel_mode::Message::ResetAllControllers),
            (3, channel_mode::Message::AllSoundOff),
            (3, channel_mode::Message::ResetAllControllers),
            (4, channel_mode::Message::AllSoundOff),
            (4, channel_mode::Message::ResetAllControllers),
        ]
    );
}
