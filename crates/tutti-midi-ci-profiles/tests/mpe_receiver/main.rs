//! The MPE Profile's receiver (M2-120), with the figures of its examples, over MIDI 2.0.

use core::num::NonZeroUsize;

use tutti_midi_ci_profiles::mpe::{ChannelResponse, Zone, ZoneSet};
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{Cents, DataEntry, PitchBendSensitivity, Rpn};
use tutti_midi1::{MidiChannel, U7};
use tutti_mpe::profile;
use tutti_mpe::receiver::{Event, Receiver, Scope};
use tutti_mpe::zone::MemberCount;
use tutti_ump::Group;
use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue};

type Profiled = Receiver<u32, ZoneSet<Zone>>;

/// The channel the specification numbers `number`, 1 to 16.
fn channel(number: u8) -> MidiChannel {
    MidiChannel::new(number - 1).unwrap()
}

fn key(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

fn zone(manager: u8, members: u8) -> Zone {
    let span = profile::Zone::new(channel(manager), MemberCount::new(members).unwrap()).unwrap();
    Zone::new(span, Zone::DEFAULT_RANGE)
}

/// A receiver with the Profile enabled on channels 1 to `members + 1`, in `response`.
fn enabled(members: u8, response: ChannelResponse) -> Profiled {
    let mut receiver = Receiver::new(Group::MIN, NonZeroUsize::new(32).unwrap());
    receiver.set_layout(Some(ZoneSet::single(
        zone(1, members).with_response(response),
    )));
    receiver
}

fn polyphonic(members: u8) -> Profiled {
    enabled(members, ChannelResponse::Polyphonic)
}

fn take(receiver: &mut Profiled, on: u8, voice: ChannelVoice) -> (Option<Scope>, Vec<Event<u32>>) {
    let received = receiver.receive(channel(on), voice);
    (received.scope, received.events.to_vec())
}

fn start(receiver: &mut Profiled, on: u8, number: u8, id: u32) -> Vec<Event<u32>> {
    receiver
        .start(channel(on), key(number), Attribute::NoAttributeData, id)
        .events
        .to_vec()
}

fn bend(word: u32) -> ChannelVoice {
    ChannelVoice::PitchBend(BendValue::new(word))
}

fn pressure(value: u32) -> ChannelVoice {
    ChannelVoice::ChannelPressure(ControlValue::new(value))
}

fn control(controller: u8, value: u32) -> ChannelVoice {
    ChannelVoice::control_change(
        ControllerNumber::new(controller).unwrap(),
        ControlValue::new(value),
    )
}

fn sensitivity(semitones: u8) -> ChannelVoice {
    let data = DataEntry::new(U7::new(semitones).unwrap(), U7::MIN);
    ChannelVoice::RegisteredController {
        controller: Rpn::PITCH_BEND_SENSITIVITY,
        value: ControlValue::from(data),
    }
}

fn pitch(receiver: &Profiled, id: u32) -> f64 {
    receiver.expression(id).unwrap().pitch.to_semitones().get()
}

fn pressure_of(receiver: &Profiled, id: u32) -> u32 {
    receiver.expression(id).unwrap().pressure.get()
}

fn timbre_of(receiver: &Profiled, id: u32) -> u32 {
    receiver.expression(id).unwrap().timbre.get()
}

fn stopped(events: &[Event<u32>]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Stop(id) => Some(*id),
            _ => None,
        })
        .collect()
}

fn released(events: &[Event<u32>]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Release(id) => Some(*id),
            _ => None,
        })
        .collect()
}

/// Pitch Bend Sensitivity on the Manager Channel is the range of the Manager and of every
/// Member, and a sounding note moves with it.
///
/// Spec: m2-120/3.5#3, m2-120/3.5#1, m2-120/rx/shared-bend-range, m2-120/rx/follow-bend-sensitivity
#[test]
fn the_sensitivity_on_the_manager_channel_moves_every_bent_note() {
    let mut receiver = polyphonic(3);
    take(&mut receiver, 2, bend(u32::MAX));
    start(&mut receiver, 2, 60, 1);
    assert!((pitch(&receiver, 1) - 108.0).abs() < 0.001);

    let (scope, events) = take(&mut receiver, 1, sensitivity(12));
    assert_eq!(scope, Some(Scope::Zone(channel(1))));
    assert_eq!(events.len(), 1);
    assert!((pitch(&receiver, 1) - 72.0).abs() < 0.001);
    take(&mut receiver, 1, bend(u32::MAX));
    assert!((pitch(&receiver, 1) - 84.0).abs() < 0.001);
    assert_eq!(
        receiver
            .layout()
            .and_then(|zones| zones.zone_of(channel(2)))
            .map(|zone| zone.range()),
        Some(PitchBendSensitivity::new(U7::new(12).unwrap(), Cents::ZERO))
    );

    // A Member Channel's is not taken, in either form.
    assert_eq!(take(&mut receiver, 2, sensitivity(2)).0, None);
    let down = ChannelVoice::RelativeRegisteredController {
        controller: Rpn::PITCH_BEND_SENSITIVITY,
        data: -(1 << 25),
    };
    assert_eq!(take(&mut receiver, 2, down).0, None);
    assert!((pitch(&receiver, 1) - 84.0).abs() < 0.001);
}

/// Sensitivities of 0 to 96 are followed.
///
/// Spec: m2-120/3.5#6, m2-120/rx/follow-bend-sensitivity
#[test]
fn sensitivities_from_0_to_96_are_followed() {
    let mut receiver = polyphonic(3);
    start(&mut receiver, 2, 12, 1);
    take(&mut receiver, 2, bend(u32::MAX));
    for semitones in [96, 1, 0] {
        take(&mut receiver, 1, sensitivity(semitones));
        assert!((pitch(&receiver, 1) - 12.0 - f64::from(semitones)).abs() < 0.001);
    }
}

/// The Manager Channel's and the Member Channel's Channel Pressure both reach a note, the
/// greater of the two.
///
/// Spec: m2-120/4.4#4, m2-120/4.4#2, m2-120/rx/combine-manager-and-member, m2-120/d#2
#[test]
fn manager_and_member_pressure_combine_for_each_note() {
    let mut receiver = polyphonic(3);
    start(&mut receiver, 2, 60, 1);
    start(&mut receiver, 3, 62, 2);
    take(&mut receiver, 2, pressure(0x9000_0000));
    take(&mut receiver, 3, pressure(0x1000_0000));
    let (scope, events) = take(&mut receiver, 1, pressure(0x4000_0000));
    assert_eq!(scope, Some(Scope::Zone(channel(1))));
    assert_eq!(events.len(), 2);
    assert_eq!(pressure_of(&receiver, 1), 0x9000_0000);
    assert_eq!(pressure_of(&receiver, 2), 0x4000_0000);
}

/// The Manager Channel's Control Change 74 offsets each note's own by its distance from the
/// centre.
///
/// Spec: m2-120/4.5#5, m2-120/4.5#3, m2-120/rx/combine-manager-and-member
#[test]
fn manager_and_member_third_dimension_combine_for_each_note() {
    let mut receiver = polyphonic(3);
    start(&mut receiver, 2, 60, 1);
    start(&mut receiver, 3, 62, 2);
    take(&mut receiver, 2, control(74, 0x9000_0000));
    take(&mut receiver, 1, control(74, 0xA000_0000));
    assert_eq!(timbre_of(&receiver, 1), 0xB000_0000);
    assert_eq!(timbre_of(&receiver, 2), 0xA000_0000);
    take(&mut receiver, 1, control(74, 0));
    assert_eq!(timbre_of(&receiver, 1), 0x1000_0000);
    assert_eq!(timbre_of(&receiver, 2), 0);
}

/// A polyphonic zone's Member Channel plays a new note beside the old one; a monophonic one's
/// stops the old one.
///
/// Spec: m2-120/rx/channel-response, m2-120/1.4.1#2, m2-120/1.4.1#4
#[test]
fn a_member_channel_answers_by_the_channel_response() {
    for (response, stops) in [
        (ChannelResponse::Polyphonic, vec![]),
        (ChannelResponse::Monophonic, vec![1]),
    ] {
        let mut receiver = enabled(3, response);
        start(&mut receiver, 2, 60, 1);
        assert_eq!(stopped(&start(&mut receiver, 2, 64, 2)), stops);
        assert!(receiver.expression(2).is_some());
    }
}

/// In a monophonic response the older note is stopped, released or not, and notes on other
/// Member Channels are left.
///
/// Spec: m2-120/rx/mono-response, m2-120/3.6.2#1
#[test]
fn a_new_note_stops_the_older_one_on_a_monophonic_channel() {
    let mut receiver = enabled(3, ChannelResponse::Monophonic);
    start(&mut receiver, 2, 60, 1);
    start(&mut receiver, 3, 62, 2);
    receiver.note_off(channel(2), key(60));
    assert_eq!(stopped(&start(&mut receiver, 2, 64, 3)), [1]);
    assert!(receiver.expression(2).is_some());
}

/// Entering or leaving the Profile stops the notes and resets the controls of the Channels
/// that move.
///
/// Spec: m2-120/rx/profile-change-stops-notes, m2-120/3.3#1
#[test]
fn enabling_and_disabling_the_profile_stops_notes_and_resets_channels() {
    let mut receiver = polyphonic(3);
    take(&mut receiver, 2, pressure(0x9000_0000));
    start(&mut receiver, 2, 60, 1);
    start(&mut receiver, 4, 62, 2);

    let fewer = ZoneSet::single(zone(1, 1));
    let events = receiver.set_layout(Some(fewer)).to_vec();
    assert_eq!(stopped(&events), [2]);
    assert_eq!(
        events,
        [
            Event::ResetControls(channel(3)),
            Event::Stop(2),
            Event::ResetControls(channel(4)),
        ]
    );

    let events = receiver.set_layout(None).to_vec();
    assert_eq!(stopped(&events), [1]);
    assert!(receiver.expression(1).is_none());

    receiver.set_layout(Some(fewer));
    start(&mut receiver, 2, 60, 3);
    assert_eq!(pressure_of(&receiver, 3), 0);
}

/// A Manager Channel message that arrives on a Member Channel is ignored.
///
/// Spec: m2-120/rx/manager-message-on-member, m2-120/4.1#2
#[test]
fn a_manager_message_on_a_member_channel_is_ignored() {
    let mut receiver = polyphonic(3);
    start(&mut receiver, 2, 60, 1);
    for voice in [
        control(64, u32::MAX),
        ChannelVoice::RegisteredController {
            controller: Rpn::CHANNEL_FINE_TUNING,
            value: ControlValue::CENTER,
        },
        ChannelVoice::RegisteredController {
            controller: Rpn::CHANNEL_COARSE_TUNING,
            value: ControlValue::CENTER,
        },
    ] {
        assert_eq!(take(&mut receiver, 2, voice).0, None);
        assert_eq!(
            take(&mut receiver, 1, voice).0,
            Some(Scope::Zone(channel(1)))
        );
    }
}

/// After its Note Off a note keeps its Member Channel's bend, pressure and third dimension as
/// they were, and follows the Manager Channel's (the example of section C.4: 2 and 7 make 9).
///
/// Spec: m2-120/rx/released-note, m2-120/4.3#4, m2-120/rx/combine-manager-and-member
#[test]
fn a_released_note_ignores_its_member_channel() {
    let mut receiver = polyphonic(3);
    // Section C.2's words for +7 of 48 and +2 of 48.
    take(&mut receiver, 2, bend(0x92AA_AAAB));
    start(&mut receiver, 2, 60, 1);
    assert_eq!(receiver.note_off(channel(2), key(60)), Some(1));
    for voice in [bend(u32::MAX), pressure(u32::MAX), control(74, u32::MAX)] {
        assert!(take(&mut receiver, 2, voice).1.is_empty());
    }
    assert!((pitch(&receiver, 1) - 67.0).abs() < 0.001);
    assert_eq!(pressure_of(&receiver, 1), 0);
    assert_eq!(timbre_of(&receiver, 1), 0x8000_0000);
    take(&mut receiver, 1, bend(0x8555_5555));
    assert!((pitch(&receiver, 1) - 69.0).abs() < 0.001);
}

/// All Sound Off stops the notes of its Channel, or of the zone from the Manager Channel.
/// Reset All Controllers and All Notes Off act on the zone from the Manager Channel and are
/// ignored on a Member Channel.
///
/// Spec: m2-120/rx/sound-and-notes-off-scope, m2-120/4.7#2, m2-120/4.7#4
#[test]
fn sound_off_and_notes_off_reach_the_notes_of_their_scope() {
    let mut receiver = polyphonic(3);
    take(&mut receiver, 2, pressure(0x9000_0000));
    start(&mut receiver, 2, 60, 1);
    start(&mut receiver, 3, 62, 2);
    start(&mut receiver, 4, 64, 3);
    receiver.note_off(channel(2), key(60));

    for member in [control(121, 0), control(123, 0)] {
        assert_eq!(take(&mut receiver, 2, member).0, None);
    }
    assert_eq!(stopped(&take(&mut receiver, 2, control(120, 0)).1), [1]);

    assert_eq!(released(&take(&mut receiver, 1, control(123, 0)).1), [2, 3]);
    take(&mut receiver, 3, pressure(0x9000_0000));
    start(&mut receiver, 3, 65, 4);
    take(&mut receiver, 1, control(121, 0));
    assert_eq!(pressure_of(&receiver, 4), 0);
    assert_eq!(
        stopped(&take(&mut receiver, 1, control(120, 0)).1),
        [2, 3, 4]
    );
}

/// A bipolar Registered Controller is the Channel Pressure or third dimension it replaces
/// (the upper half of its range for pressure).
///
/// Spec: m2-120/4.4#5, m2-120/4.5#6
#[test]
fn a_bipolar_controller_moves_the_note_as_the_control_it_replaces() {
    let mut receiver = polyphonic(3);
    start(&mut receiver, 2, 60, 1);
    for (index, value) in [(0x20, 0xC000_0000), (0x21, 0x4000_0000)] {
        let voice = ChannelVoice::RegisteredController {
            controller: Rpn::new(U7::new(0x20).unwrap(), U7::new(index).unwrap()),
            value: ControlValue::new(value),
        };
        take(&mut receiver, 2, voice);
    }
    assert_eq!(pressure_of(&receiver, 1), 0x8000_0000);
    assert_eq!(timbre_of(&receiver, 1), 0x4000_0000);
}

/// A zone that turns on starts at 48, whatever range it was given, and a zone that stays keeps
/// the range its Manager Channel last set.
///
/// Spec: m2-120/3.5#4, m2-120/rx/shared-bend-range
#[test]
fn the_range_is_48_when_the_profile_turns_on() {
    let narrow = PitchBendSensitivity::new(U7::new(12).unwrap(), Cents::ZERO);
    let span = zone(1, 3).span();
    let first = ZoneSet::single(Zone::new(span, narrow));
    let mut receiver = Profiled::new(Group::MIN, NonZeroUsize::new(32).unwrap());
    receiver.set_layout(Some(first));
    take(&mut receiver, 2, bend(u32::MAX));
    start(&mut receiver, 2, 60, 1);
    assert!((pitch(&receiver, 1) - 108.0).abs() < 0.001);

    // A second zone turns on; the first keeps what was set on its Manager Channel.
    take(&mut receiver, 1, sensitivity(24));
    let both = ZoneSet::single(Zone::new(span, narrow))
        .with(zone(9, 3))
        .unwrap();
    receiver.set_layout(Some(both));
    assert!((pitch(&receiver, 1) - 84.0).abs() < 0.001);

    // Off and on again.
    receiver.set_layout(None);
    receiver.set_layout(Some(first));
    take(&mut receiver, 2, bend(u32::MAX));
    start(&mut receiver, 2, 60, 2);
    assert!((pitch(&receiver, 2) - 108.0).abs() < 0.001);
}
