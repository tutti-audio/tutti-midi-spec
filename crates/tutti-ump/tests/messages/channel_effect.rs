//! Which channel state a message sets: MIDI 1.0 Detailed Specification (Control
//! Change, Channel Mode messages), M2-104 section 7.4.

use assert_no_alloc::assert_no_alloc;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::control_change::StateValue;
use tutti_midi1::control_change::{ChannelEffect, ChannelModeSetting, ChannelState, Stop};
use tutti_midi1::parameter_number::{Nrpn, Rpn};
use tutti_midi1::{MidiChannel, U7, U14, channel_voice};
use tutti_ump::midi2::{BendValue, ControlValue};
use tutti_ump::{Message, midi2};

fn midi1_effect(voice: channel_voice::Message) -> Option<ChannelEffect> {
    Message::midi1(MidiChannel::MIN, voice).effect()
}

fn midi2_effect(voice: midi2::ChannelVoice) -> Option<ChannelEffect> {
    Message::midi2(MidiChannel::MIN, voice).effect()
}

fn midi1_controller_effect(n: u8) -> Option<ChannelEffect> {
    midi1_effect(channel_voice::Message::control_change(
        ControllerNumber::new(n).unwrap(),
        U7::new(1).unwrap(),
    ))
}

fn midi2_controller_effect(n: u8) -> Option<ChannelEffect> {
    midi2_effect(midi2::ChannelVoice::control_change(
        ControllerNumber::new(n).unwrap(),
        ControlValue::new(1),
    ))
}

#[test]
fn a_value_controller_sets_its_own_state_in_both_protocols() {
    let state = ChannelState::Controller(ControllerNumber::CHANNEL_VOLUME);
    assert_eq!(midi1_controller_effect(7), Some(ChannelEffect::Sets(state)));
    assert_eq!(midi2_controller_effect(7), Some(ChannelEffect::Sets(state)));
}

#[test]
fn the_controllers_that_are_events_set_nothing() {
    // Portamento Control, Velocity Prefix, Data Increment, Data Decrement.
    for n in [84, 88, 96, 97] {
        assert_eq!(midi1_controller_effect(n), None, "CC {n}");
        assert_eq!(midi2_controller_effect(n), None, "CC {n}");
    }
}

#[test]
fn the_commands_of_the_mode_range_are_not_values() {
    assert_eq!(
        midi1_controller_effect(120),
        Some(ChannelEffect::EndsNotes(Stop::Cut))
    );
    assert_eq!(
        midi1_controller_effect(123),
        Some(ChannelEffect::EndsNotes(Stop::Release))
    );
    assert_eq!(
        midi1_controller_effect(121),
        Some(ChannelEffect::ResetsControllers)
    );
    let modes = [
        (122, ChannelModeSetting::LocalControl),
        (124, ChannelModeSetting::Omni),
        (125, ChannelModeSetting::Omni),
        (126, ChannelModeSetting::MonoPoly),
        (127, ChannelModeSetting::MonoPoly),
    ];
    for (n, mode) in modes {
        assert_eq!(
            midi1_controller_effect(n),
            Some(ChannelEffect::Mode(mode)),
            "CC {n}"
        );
    }
}

#[test]
fn midi2_ignores_the_controllers_it_carries_as_other_messages() {
    // Bank select, data entry and the parameter selects have their own MIDI 2.0
    // messages (M2-104 section 7.4.2).
    for n in [0, 6, 32, 38, 98, 99, 100, 101] {
        assert_eq!(midi2_controller_effect(n), None, "CC {n}");
        assert!(midi1_controller_effect(n).is_some(), "CC {n}");
    }
}

#[test]
fn program_pressure_and_bend_set_their_state_in_both_protocols() {
    use ChannelEffect::Sets;
    assert_eq!(
        midi1_effect(channel_voice::Message::ProgramChange(U7::new(3).unwrap())),
        Some(Sets(ChannelState::Program))
    );
    assert_eq!(
        midi2_effect(midi2::ChannelVoice::ProgramChange {
            program: U7::new(3).unwrap(),
            bank: None
        }),
        Some(Sets(ChannelState::Program))
    );
    assert_eq!(
        midi1_effect(channel_voice::Message::ChannelPressure(U7::new(3).unwrap())),
        Some(Sets(ChannelState::ChannelPressure))
    );
    assert_eq!(
        midi1_effect(channel_voice::Message::PitchBend(U14::new(3).unwrap())),
        Some(Sets(ChannelState::PitchBend))
    );
}

#[test]
fn a_registered_and_an_assignable_controller_are_distinct_parameters() {
    let registered = midi2::ChannelVoice::RegisteredController {
        controller: Rpn::new(U7::new(0).unwrap(), U7::new(2).unwrap()),
        value: ControlValue::new(0),
    };
    let assignable = midi2::ChannelVoice::AssignableController {
        controller: Nrpn::new(U7::new(0).unwrap(), U7::new(2).unwrap()),
        value: ControlValue::new(0),
    };
    assert_eq!(
        midi2_effect(registered),
        Some(ChannelEffect::Sets(ChannelState::Registered(Rpn::new(
            U7::new(0).unwrap(),
            U7::new(2).unwrap()
        ))))
    );
    assert_eq!(
        midi2_effect(assignable),
        Some(ChannelEffect::Sets(ChannelState::NonRegistered(Nrpn::new(
            U7::new(0).unwrap(),
            U7::new(2).unwrap()
        ))))
    );
}

#[test]
fn notes_and_polyphonic_pressure_are_not_channel_state() {
    let note = NoteNumber::new(60).unwrap();
    assert_eq!(
        midi1_effect(channel_voice::Message::note_on(note, U7::new(9).unwrap())),
        None
    );
    assert_eq!(
        midi1_effect(channel_voice::Message::note_off(note, U7::new(0).unwrap())),
        None
    );
    assert_eq!(
        midi1_effect(channel_voice::Message::PolyphonicKeyPressure {
            note,
            pressure: U7::new(1).unwrap()
        }),
        None
    );
}

#[test]
fn the_order_of_the_state_is_the_order_a_receiver_is_told_it_in() {
    let zero = U7::new(0).unwrap();
    let order = [
        ChannelState::Program,
        ChannelState::Registered(Rpn::new(zero, zero)),
        ChannelState::Registered(Rpn::new(zero, U7::new(1).unwrap())),
        ChannelState::Registered(Rpn::new(U7::new(1).unwrap(), zero)),
        ChannelState::NonRegistered(Nrpn::new(zero, zero)),
        ChannelState::NonRegistered(Nrpn::new(U7::new(1).unwrap(), zero)),
        ChannelState::Controller(ControllerNumber::MODULATION_WHEEL),
        ChannelState::ChannelPressure,
        ChannelState::PitchBend,
    ];
    assert!(order.windows(2).all(|w| w[0] < w[1]));
}

/// RP-015 (Response to Reset All Controllers) and M2-104 Appendix B.2: Modulation and Expression
/// (with their LSBs, M1 p.12), the pedals 64 to 67, Hold 2 (under RP-015's rule that other
/// controllers go to 0, by the owner's ruling), the pressure and the bend are reset; nothing else
/// is.
///
/// Expression goes to full scale, the bend to the centre, the rest to 0.
///
/// Spec: rp-015/details#1, rp-015/rx/resets
#[test]
fn reset_all_controllers_resets_exactly_the_rp015_states_to_their_values() {
    for n in 0..=127 {
        let state = ChannelState::Controller(ControllerNumber::new(n).unwrap());
        let reset = [1, 11, 33, 43, 64, 65, 66, 67, 69].contains(&n);
        let value = if n == 11 {
            ControlValue::MAX
        } else {
            ControlValue::MIN
        };
        let want = reset
            .then(|| midi2::ChannelVoice::control_change(ControllerNumber::new(n).unwrap(), value));
        assert_eq!(
            state.reset_value().map(midi2::ChannelVoice::from),
            want,
            "CC {n}"
        );
        assert_eq!(
            ChannelState::RESET_ALL_CONTROLLERS.contains(&state),
            reset,
            "CC {n}"
        );
    }
    assert_eq!(
        ChannelState::PitchBend
            .reset_value()
            .map(midi2::ChannelVoice::from),
        Some(midi2::ChannelVoice::PitchBend(BendValue::new(0x8000_0000)))
    );
    assert_eq!(
        ChannelState::ChannelPressure
            .reset_value()
            .map(midi2::ChannelVoice::from),
        Some(midi2::ChannelVoice::ChannelPressure(ControlValue::new(0)))
    );
    assert_eq!(ChannelState::Program.reset_value(), None);
    let zero = U7::new(0).unwrap();
    for parameter in [
        ChannelState::Registered(Rpn::new(zero, zero)),
        ChannelState::NonRegistered(Nrpn::new(zero, zero)),
    ] {
        assert_eq!(parameter.reset_value(), None);
    }
    assert_eq!(ChannelState::RESET_ALL_CONTROLLERS.len(), 11);
}

/// Reading a message of either protocol as a channel effect builds no table: a value
/// controller, a mode message, Reset All Controllers and the messages that are no state.
#[test]
fn reading_a_message_as_a_channel_effect_allocates_nothing() {
    let midi1_controller_effect = |n| {
        channel_voice::Message::control_change(
            ControllerNumber::new(n).unwrap(),
            U7::new(1).unwrap(),
        )
    };
    let midi2_controller_effect = |n| {
        midi2::ChannelVoice::control_change(ControllerNumber::new(n).unwrap(), ControlValue::MAX)
    };
    let key = NoteNumber::new(60).unwrap();
    let rpn = Rpn::new(U7::new(0).unwrap(), U7::new(0).unwrap());
    let mut effects = Vec::with_capacity(12);
    assert_no_alloc(|| {
        for n in 0..=127 {
            let _ = midi1_effect(midi1_controller_effect(n));
            let _ = midi2_effect(midi2_controller_effect(n));
        }
        effects.push(midi1_effect(midi1_controller_effect(7)));
        effects.push(midi1_effect(midi1_controller_effect(121)));
        effects.push(midi1_effect(midi1_controller_effect(123)));
        effects.push(midi2_effect(midi2_controller_effect(7)));
        effects.push(midi2_effect(midi2_controller_effect(121)));
        effects.push(midi2_effect(midi2::ChannelVoice::PitchBend(
            BendValue::CENTER,
        )));
        effects.push(midi2_effect(midi2::ChannelVoice::RegisteredController {
            controller: rpn,
            value: ControlValue::MIN,
        }));
        effects.push(midi1_effect(
            channel_voice::Message::PolyphonicKeyPressure {
                note: key,
                pressure: U7::new(1).unwrap(),
            },
        ));
    });
    let bend = Some(ChannelEffect::Sets(ChannelState::PitchBend));
    assert_eq!(
        effects[0],
        Some(ChannelEffect::Sets(ChannelState::Controller(
            ControllerNumber::CHANNEL_VOLUME
        )))
    );
    assert_eq!(effects[1], Some(ChannelEffect::ResetsControllers));
    assert_eq!(effects[2], Some(ChannelEffect::EndsNotes(Stop::Release)));
    assert_eq!(effects[4], Some(ChannelEffect::ResetsControllers));
    assert_eq!(effects[5], bend);
    assert_eq!(effects[7], None);
}

/// RP-015: Reset All Controllers returns exactly the listed states to their normal values, and
/// each value converts to the MIDI 2.0 message that sets it: the walk over all of them reads no
/// heap.
/// Spec: rp-015/details#1
#[test]
fn resetting_every_state_of_reset_all_controllers_allocates_nothing() {
    let mut values = Vec::with_capacity(ChannelState::RESET_ALL_CONTROLLERS.len());
    assert_no_alloc(|| {
        for state in ChannelState::RESET_ALL_CONTROLLERS {
            if let Some(value) = state.reset_value() {
                values.push((value, midi2::ChannelVoice::from(value)));
            }
        }
    });
    assert_eq!(values.len(), ChannelState::RESET_ALL_CONTROLLERS.len());
    assert!(values.contains(&(
        StateValue::PitchBend(U14::new(0x2000).unwrap()),
        midi2::ChannelVoice::PitchBend(BendValue::CENTER)
    )));
}
