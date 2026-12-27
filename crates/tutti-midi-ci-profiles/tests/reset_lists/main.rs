//! What a receiver does on Reset All Controllers with the lists of the Profiles on.

use core::num::NonZeroUsize;

use tutti_midi_ci_profiles::channel_mode;
use tutti_midi_ci_profiles::default_control_change_mapping::{self, Destination, InitialValue};
use tutti_midi_ci_profiles::rotary_speaker::{self, RegisteredController};
use tutti_midi_receiver::{
    ChannelSettings, Config, DataController, Parameter, PerNote, Receiver, Reset, ResetList,
    ResetLists, ResetValues, Unlisted,
};
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, U7, receiver as midi1};
use tutti_ump::Group;
use tutti_ump::midi2::{Attribute, Bank, BendValue, ChannelVoice, ControlValue, Velocity};
use tutti_units::{Bipolar, Normalized};

static ORGAN: ResetList = channel_mode::RESET_LIST;
static MAPPING: ResetList = default_control_change_mapping::RESET_LIST;
static ROTARY: ResetList = rotary_speaker::Profile::RESET_LIST;

/// The controllers the tests move, each to 9 in its top 7 bits.
const MOVED: [u8; 9] = [1, 7, 8, 10, 11, 16, 71, 91, 43];

fn value(seven: u32) -> ControlValue {
    ControlValue::new(seven << 25)
}

fn control_change(controller: u8, value: ControlValue) -> ChannelVoice {
    let controller = ControllerNumber::new(controller).unwrap();
    ChannelVoice::ControlChange { controller, value }
}

fn note() -> NoteNumber {
    NoteNumber::new(60).unwrap()
}

/// A receiver with `lists`, one note down with the pedal and key pressure, and every controller
/// of [`MOVED`], the Channel Pressure and the Pitch Bend moved.
fn moved(lists: &[&'static ResetList]) -> Receiver<u32> {
    moved_from(ChannelSettings::DEFAULT, lists)
}

fn moved_from(start: ChannelSettings, lists: &[&'static ResetList]) -> Receiver<u32> {
    let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    let config = Config::new(notes, start);
    let mut receiver = Receiver::new(Group::MIN, config);
    let mut on = ResetLists::NONE;
    for &list in lists {
        on.push(list).unwrap();
    }
    receiver.set_reset_lists(MidiChannel::MIN, on);
    let pressed = [
        ChannelVoice::NoteOn {
            note: note(),
            velocity: Velocity::CENTER,
            attribute: Attribute::NoAttributeData,
        },
        ChannelVoice::PolyPressure {
            note: note(),
            value: value(9),
        },
        control_change(64, ControlValue::MAX),
        ChannelVoice::ChannelPressure(value(9)),
        ChannelVoice::PitchBend(BendValue::MAX),
    ];
    let controllers = MOVED.map(|number| control_change(number, value(9)));
    for message in pressed.into_iter().chain(controllers) {
        receiver.receive(MidiChannel::MIN, message, 1, |_| None);
    }
    receiver
}

/// The top 7 bits of each controller of [`MOVED`].
fn controllers(receiver: &Receiver<u32>) -> [u8; 9] {
    MOVED.map(|number| {
        let number = ControllerNumber::new(number).unwrap();
        receiver
            .channel(MidiChannel::MIN)
            .controller(number)
            .to_u7()
            .get()
    })
}

/// Whether the damper, the key pressure and the Pitch Bend are still as [`moved`] left them.
fn kept(receiver: &Receiver<u32>) -> [bool; 3] {
    let channel = MidiChannel::MIN;
    [
        receiver.channel_notes().is_damper_down(channel),
        receiver.per_note(channel, note(), PerNote::Pressure) == Some(value(9)),
        receiver.channel(channel).pitch_bend() == moved(&[]).channel(channel).pitch_bend(),
    ]
}

fn reset(receiver: &mut Receiver<u32>, value: ControlValue) {
    let message = control_change(121, value);
    receiver.receive(MidiChannel::MIN, message, 2, |_| None);
}

/// RP-015: with no list it sets Modulation to 0, Expression to 127, lifts the damper, removes
/// key pressure and centres the bend, whatever the message's value is.
#[test]
fn with_no_list_rp015_decides() {
    let mut receiver = moved(&[]);
    reset(&mut receiver, value(1));
    assert_eq!(controllers(&receiver), [0, 9, 9, 9, 127, 9, 9, 9, 0]);
    assert_eq!(kept(&receiver), [false; 3]);
}

/// M2-121 section 5.1.4.2 and M2-125 section 5.3.2: with another value than 0 nothing is reset.
/// Spec: m2-121/5.1.4.2#1, m2-125/5.3.2#1
#[test]
fn the_organ_and_drum_list_resets_nothing_on_another_value_than_0() {
    let mut receiver = moved(&[&ORGAN]);
    let settings = |receiver: &Receiver<u32>| {
        let channel = receiver.channel(MidiChannel::MIN);
        let data = (0..=127)
            .filter_map(ControllerNumber::new)
            .filter(|&number| DataController::new(number).is_some());
        let values: Vec<ControlValue> = data.map(|number| channel.controller(number)).collect();
        (values, channel.pressure(), channel.pitch_bend())
    };
    let before = settings(&receiver);
    reset(&mut receiver, value(1));
    assert_eq!(settings(&receiver), before);
    assert_eq!(kept(&receiver), [true; 3]);
}

/// M2-121 section 5.1.4.2 and M2-125 section 5.3.2: with 0 every Control Change returns to its
/// start but Volume, Pan and Expression, and with them the pressures and the bend. Program and
/// Bank Select stay.
/// Spec: m2-121/5.1.4.2#2, m2-125/5.3.2#2
#[test]
fn the_organ_and_drum_list_keeps_volume_pan_and_expression() {
    let mut receiver = moved(&[&ORGAN]);
    let program = ChannelVoice::ProgramChange {
        program: U7::new(5).unwrap(),
        bank: Some(Bank {
            msb: U7::new(2).unwrap(),
            lsb: U7::new(3).unwrap(),
        }),
    };
    receiver.receive(MidiChannel::MIN, program, 2, |_| None);
    let program = receiver.channel(MidiChannel::MIN).program();
    assert!(program.is_some());
    reset(&mut receiver, ControlValue::MIN);
    assert_eq!(receiver.channel(MidiChannel::MIN).program(), program);
    // Balance and the Sound Controller start in the middle. CC 43 is Expression's other half.
    assert_eq!(controllers(&receiver), [0, 9, 64, 9, 9, 0, 64, 0, 9]);
    assert_eq!(kept(&receiver), [false; 3]);
    let channel = receiver.channel(MidiChannel::MIN);
    assert_eq!(channel.pressure().get(), 0.0);
}

/// Beside a list that resets on every value, one that resets on 0 alone keeps only what no
/// other list covers: what the Default Control Change Mapping names is reset.
#[test]
fn each_list_decides_for_itself_which_values_it_resets_on() {
    for lists in [[&MAPPING, &ORGAN], [&ORGAN, &MAPPING]] {
        let mut receiver = moved(&lists);
        reset(&mut receiver, value(1));
        // Mapping: Modulation 0, Balance 64, Expression 127 and its other half; Volume, Pan,
        // the Sound Controller and the effect it says not to set. CC 16 it leaves to the
        // device, so only the organ's list covers it, and that keeps it.
        assert_eq!(controllers(&receiver), [0, 9, 64, 9, 127, 9, 9, 9, 127]);
        let [damper, key_pressure, bend] = kept(&receiver);
        assert!(!damper, "the Mapping resets the damper");
        assert!(key_pressure && bend, "only the organ's list covers them");
    }
}

/// With a value both reset on, the list given first decides what both cover.
#[test]
fn the_first_list_that_covers_a_controller_decides() {
    let mut mapping_first = moved(&[&MAPPING, &ORGAN]);
    reset(&mut mapping_first, ControlValue::MIN);
    // CC 16 the Mapping does not name, so the organ's list sets it to its start in both.
    assert_eq!(
        controllers(&mapping_first),
        [0, 9, 64, 9, 127, 0, 9, 9, 127]
    );
    let mut organ_first = moved(&[&ORGAN, &MAPPING]);
    reset(&mut organ_first, ControlValue::MIN);
    assert_eq!(controllers(&organ_first), [0, 9, 64, 9, 9, 0, 64, 0, 9]);
}

/// M2-121 section 5.1.4.2 and M2-125 section 5.3.2: Channel Pressure goes to 0 and Pitch Bend
/// to the centre, whatever the channel started with.
#[test]
fn pressure_and_bend_go_to_their_figures_and_not_to_the_start() {
    let mut start = ChannelSettings::DEFAULT;
    start.set_pressure(Normalized::MAX);
    start.set_pitch_bend(Bipolar::new(-1.0).unwrap());
    let mut receiver = moved_from(start, &[&ORGAN]);
    reset(&mut receiver, ControlValue::MIN);
    let channel = receiver.channel(MidiChannel::MIN);
    assert_eq!(channel.pressure(), Normalized::MIN);
    assert_eq!(channel.pitch_bend(), Bipolar::new(0.0).unwrap());
}

/// M2-113 Appendix A gives CC 8 and CC 40 both 64: the 14 bits are 0x40 0x40, scaled up with
/// Min-Center-Max (M2-115 section 3).
#[test]
fn balance_goes_to_both_halves_of_the_table() {
    let mut receiver = moved(&[&MAPPING]);
    reset(&mut receiver, ControlValue::MIN);
    let balance = receiver
        .channel(MidiChannel::MIN)
        .controller(ControllerNumber::BALANCE);
    assert_eq!(balance.get(), 0x8100_0800);
}

/// Whether each pedal and switch is on for the notes, CC 64 to 69.
fn notes_switches(receiver: &Receiver<u32>) -> [bool; 6] {
    let notes = receiver.channel_notes();
    let channel = MidiChannel::MIN;
    [
        notes.is_damper_down(channel),
        notes.is_portamento_on(channel),
        notes.is_sostenuto_down(channel),
        notes.is_soft_down(channel),
        notes.is_legato_on(channel),
        notes.is_hold_2_down(channel),
    ]
}

/// Whether each pedal and switch is on in the channel's settings, CC 64 to 69.
fn settings_switches(receiver: &Receiver<u32>) -> [bool; 6] {
    [64, 65, 66, 67, 68, 69].map(|number| {
        let number = ControllerNumber::new(number).unwrap();
        let value = receiver.channel(MidiChannel::MIN).controller(number);
        value.to_u7().is_on()
    })
}

/// A list's own word for one pedal or switch is what the notes follow, and so for the five the
/// list leaves to RP-015.
#[test]
fn the_notes_follow_what_the_settings_say_of_every_pedal() {
    let resets = [
        Reset::Keep,
        Reset::To(ControlValue::MIN),
        Reset::To(ControlValue::MAX),
        Reset::Start,
    ];
    for (index, number) in (64..=69).enumerate() {
        let controller = ControllerNumber::new(number).unwrap();
        for reset_rule in resets {
            let list: &'static ResetList = Box::leak(Box::new(ResetList {
                controllers: Box::leak(Box::new([(controller, reset_rule)])),
                parameters: &[],
                settings: &[],
                unlisted: Unlisted::Rp015,
                values: ResetValues::Any,
            }));
            for told in [ControlValue::MIN, ControlValue::MAX] {
                let mut receiver = moved(&[list]);
                for each in 64..=69 {
                    receiver.receive(MidiChannel::MIN, control_change(each, told), 2, |_| None);
                }
                reset(&mut receiver, ControlValue::MIN);
                let notes = notes_switches(&receiver);
                assert_eq!(
                    notes,
                    settings_switches(&receiver),
                    "{number} {reset_rule:?}"
                );
                let expected = match reset_rule {
                    Reset::Keep => told == ControlValue::MAX,
                    Reset::To(value) => value == ControlValue::MAX,
                    // A channel starts with every switch off.
                    Reset::Start => false,
                };
                assert_eq!(notes[index], expected, "{number} {reset_rule:?} {told:?}");
            }
        }
    }
}

/// The Mapping list sets Legato to 0 and the organ list returns it to its start: the notes
/// stop playing legato with either.
#[test]
fn legato_goes_off_for_the_notes_too() {
    for list in [&MAPPING, &ORGAN] {
        let mut receiver = moved(&[list]);
        let legato = control_change(68, ControlValue::MAX);
        receiver.receive(MidiChannel::MIN, legato, 2, |_| None);
        assert!(receiver.channel_notes().is_legato_on(MidiChannel::MIN));
        reset(&mut receiver, ControlValue::MIN);
        assert!(!receiver.channel_notes().is_legato_on(MidiChannel::MIN));
        assert!(!settings_switches(&receiver)[4]);
    }
}

/// Sostenuto kept alone: it goes on catching its note while the damper is lifted.
#[test]
fn a_kept_sostenuto_stays_down_for_the_notes() {
    static KEEPS_SOSTENUTO: ResetList = ResetList {
        controllers: &[(ControllerNumber::SOSTENUTO, Reset::Keep)],
        parameters: &[],
        settings: &[],
        unlisted: Unlisted::Rp015,
        values: ResetValues::Any,
    };
    let mut receiver = moved(&[&KEEPS_SOSTENUTO]);
    let sostenuto = control_change(66, ControlValue::MAX);
    receiver.receive(MidiChannel::MIN, sostenuto, 2, |_| None);
    reset(&mut receiver, ControlValue::MIN);
    let notes = receiver.channel_notes();
    assert!(notes.is_sostenuto_down(MidiChannel::MIN));
    assert!(!notes.is_damper_down(MidiChannel::MIN));
    assert!(settings_switches(&receiver)[2]);
}

/// M2-122 section 3.2.3.1: every control returns to its default, on any value, only while the
/// Profile is on.
#[test]
fn the_rotary_speaker_list_sets_its_controls_to_their_defaults() {
    let effect = RegisteredController::Effect;
    let level = RegisteredController::HornLevel;
    let parameter =
        |control: RegisteredController| Parameter::registered(control.controller()).unwrap();
    for (lists, expected) in [
        (&[&ROTARY][..], [Some(u32::MAX), Some(0xC800_0000)]),
        (&[], [Some(5), None]),
    ] {
        let mut receiver = moved(lists);
        let message = ChannelVoice::RegisteredController {
            controller: effect.controller(),
            value: ControlValue::new(5),
        };
        receiver.receive(MidiChannel::MIN, message, 2, |_| None);
        reset(&mut receiver, value(1));
        let read = [effect, level].map(|control| {
            receiver
                .parameter(MidiChannel::MIN, parameter(control))
                .map(ControlValue::get)
        });
        assert_eq!(read, expected);
    }
}

/// M2-113 section 2.4 and Appendix A, the Reset All Controllers column.
#[test]
fn the_mapping_list_is_appendix_a() {
    let rule = |number: u8| {
        MAPPING
            .controllers
            .iter()
            .find(|(controller, _)| controller.get() == number)
            .map(|&(_, reset)| reset)
    };
    let zero = [
        1, 2, 4, 5, 12, 13, 33, 34, 36, 37, 44, 45, 64, 65, 66, 67, 68, 69,
    ];
    let keep = [
        7, 10, 39, 42, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 91, 92, 93, 94, 95,
    ];
    let groups: [(&[u8], Reset); 4] = [
        (&zero, Reset::To(ControlValue::MIN)),
        (&[8, 40], Reset::To(ControlValue::CENTER)),
        (&[11, 43], Reset::To(ControlValue::MAX)),
        (&keep, Reset::Keep),
    ];
    for (numbers, reset) in groups {
        for &number in numbers {
            assert_eq!(rule(number), Some(reset), "CC {number}");
        }
    }
    let named: usize = groups.iter().map(|(numbers, _)| numbers.len()).sum();
    assert_eq!(
        MAPPING.controllers.len(),
        named,
        "every other is the device's"
    );
    assert!(
        MAPPING
            .controllers
            .iter()
            .all(|&(controller, _)| { DataController::new(controller).is_some() })
    );
}

/// M2-113 section 2.4: Reset All Controllers takes each controller to the starting value of
/// Appendix A: Modulation to 0, Balance to 64, Expression and its LSB to 127, and Volume, Pan,
/// Brightness and Effects 1 Depth stay where they are.
///
/// Spec: m2-113/2.4#1
#[test]
fn the_mapping_profile_resets_to_the_values_of_appendix_a() {
    let mut receiver = moved(&[&MAPPING]);
    reset(&mut receiver, value(0));
    assert_eq!(controllers(&receiver), [0, 9, 64, 9, 127, 9, 9, 9, 127]);
}

/// Appendix A: what a number whose value after the reset is Device Specific takes is the
/// device's, so the receiver does with it what it does with no Profile on.
///
/// Spec: m2-113/a#2
#[test]
fn a_device_specific_controller_is_left_to_the_device() {
    let left: Vec<ControllerNumber> = Destination::all()
        .filter(|row| row.initial_value() == InitialValue::DeviceSpecific)
        .map(Destination::controller)
        .filter(|&number| DataController::new(number).is_some())
        .collect();
    assert!(!left.is_empty());
    let after = |lists: &[&'static ResetList]| {
        let mut receiver = moved(lists);
        for &number in &left {
            let message = ChannelVoice::control_change(number, value(9));
            receiver.receive(MidiChannel::MIN, message, 1, |_| None);
        }
        reset(&mut receiver, value(0));
        let channel = receiver.channel(MidiChannel::MIN);
        left.iter()
            .map(|&number| channel.controller(number))
            .collect::<Vec<_>>()
    };
    assert_eq!(after(&[&MAPPING]), after(&[]));
}
