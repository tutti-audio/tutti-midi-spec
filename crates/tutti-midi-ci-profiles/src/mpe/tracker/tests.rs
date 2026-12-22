use super::*;
use tutti_midi1::control_change::ControllerNumber;
use tutti_mpe::{profile, zone::MemberCount};
use tutti_ump::midi2;

fn channel(n: u8) -> MidiChannel {
    MidiChannel::new(n).unwrap()
}

/// A zone of four Channels from Channel 1: the Manager and Members on 2 to 4.
fn tracker() -> ControlTracker {
    ControlTracker::new(Zone::new(
        profile::Zone::new(channel(0), MemberCount::new(3).unwrap()).unwrap(),
        Zone::DEFAULT_RANGE,
    ))
}

fn pressure(value: u32) -> midi2::ChannelVoice {
    midi2::ChannelVoice::ChannelPressure(ControlValue::new(value))
}

fn timbre(value: u32) -> midi2::ChannelVoice {
    midi2::ChannelVoice::control_change(
        ControllerNumber::SOUND_CONTROLLER_5,
        ControlValue::new(value),
    )
}

/// M2-120 §4.3, §4.4, §4.5: a value received while no note plays is the one a note starts from,
/// on the Manager Channel and on the note's own Channel.
/// Spec: m2-120/4.3#3, m2-120/4.4#3, m2-120/4.5#4, m2-120/rx/track-with-no-note
#[test]
fn a_value_is_tracked_with_no_note_playing_and_a_note_starts_from_it() {
    let mut t = tracker();
    assert!(t.update(
        channel(0),
        midi2::ChannelVoice::PitchBend(BendValue::new(0x9000_0000))
    ));
    assert!(t.update(channel(2), pressure(5)));
    assert!(t.update(channel(2), timbre(7)));
    assert!(t.update(channel(2), midi2::ChannelVoice::PitchBend(BendValue::MAX)));
    let note = t.note_controls(channel(2)).unwrap();
    assert_eq!(note.manager.pitch_bend, Some(BendValue::new(0x9000_0000)));
    assert_eq!(note.manager.pressure, None);
    assert_eq!(note.member.pressure, Some(ControlValue::new(5)));
    assert_eq!(
        note.member.third_dimension_of_control,
        Some(ControlValue::new(7))
    );
    assert_eq!(note.member.pitch_bend, Some(BendValue::MAX));
    // Another Member Channel has only the Manager's values.
    let other = t.note_controls(channel(3)).unwrap();
    assert_eq!(other.manager, note.manager);
    assert_eq!(other.member, ControlValues::default());
}

/// M2-120 §4.4, §4.5, §4.8: the bipolar Registered Controllers are the same controls, read as the
/// Control Change form they replace.
/// Spec: m2-120/4.4#5, m2-120/4.5#6
#[test]
fn a_bipolar_value_is_tracked_as_the_control_it_replaces() {
    let mut t = tracker();
    let bipolar = ExpressionController::ThirdDimensionOfControl
        .form(
            crate::mpe::ControllerSupport::BipolarControllerSupported,
            ControlValue::new(0x1234_5678),
        )
        .unwrap();
    assert!(t.update(channel(1), bipolar));
    assert_eq!(
        t.values(channel(1)).unwrap().third_dimension_of_control,
        Some(ControlValue::new(0x1234_5678))
    );
}

/// M2-120 Appendix C.3: the total is the sum of the latest Manager and Member bends, and a
/// Channel with no bend is at the centre.
/// Spec: m2-120/c.3#1, m2-120/4.2#1, m2-120/4.3#2, m2-120/rx/combine-manager-and-member
#[test]
fn the_pitch_bend_of_a_note_is_the_sum_of_the_latest_manager_and_member_bends() {
    let mut t = tracker();
    let zone = Zone::new(
        profile::Zone::new(channel(0), MemberCount::new(3).unwrap()).unwrap(),
        Zone::DEFAULT_RANGE,
    );
    assert_eq!(t.pitch_bend_total(channel(1)).unwrap().get(), 0.0);
    t.update(
        channel(0),
        midi2::ChannelVoice::PitchBend(zone.bend_value(Semitones::new(2.0))),
    );
    t.update(
        channel(1),
        midi2::ChannelVoice::PitchBend(zone.bend_value(Semitones::new(7.0))),
    );
    assert!((t.pitch_bend_total(channel(1)).unwrap().get() - 9.0).abs() < 1e-6);
    // A later Manager bend replaces the earlier one: the variables are state, not a running sum.
    t.update(
        channel(0),
        midi2::ChannelVoice::PitchBend(zone.bend_value(Semitones::new(-1.0))),
    );
    assert!((t.pitch_bend_total(channel(1)).unwrap().get() - 6.0).abs() < 1e-6);
}

#[test]
fn a_channel_outside_the_zone_or_a_message_that_is_no_expression_is_not_recorded() {
    let mut t = tracker();
    assert!(!t.update(channel(5), pressure(1)));
    assert!(!t.update(
        channel(1),
        midi2::ChannelVoice::control_change(ControllerNumber::CHANNEL_VOLUME, ControlValue::MAX)
    ));
    assert_eq!(t.values(channel(5)), None);
    assert_eq!(
        t.note_controls(channel(0)),
        None,
        "the Manager is no Member"
    );
    assert_eq!(t.note_controls(channel(5)), None);
    assert_eq!(t.pitch_bend_total(channel(0)), None);
}
