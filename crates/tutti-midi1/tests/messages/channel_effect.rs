//! What a MIDI 1.0 Channel Voice message does to its channel's state, and what Reset All
//! Controllers (RP-015) returns, at MIDI 1.0 resolution.

use tutti_midi1::channel_voice::{ChannelVoice, NoteNumber};
use tutti_midi1::controller::{ChannelEffect, ChannelState, ControllerNumber, Mode, StateValue};
use tutti_midi1::{U7, U14};

fn cc(n: u8) -> Option<ChannelEffect> {
    ChannelEffect::of(ChannelVoice::control_change(
        ControllerNumber::new(n).unwrap(),
        U7::new(1).unwrap(),
    ))
}

/// Control Change 120 to 127 (Channel Mode Messages): All Sound Off and All Notes Off end the
/// notes, Reset All Controllers resets, and Local Control, Omni and Mono/Poly are settings.
#[test]
fn the_channel_mode_messages_are_commands() {
    assert_eq!(cc(120), Some(ChannelEffect::EndsNotes));
    assert_eq!(cc(123), Some(ChannelEffect::EndsNotes));
    assert_eq!(cc(121), Some(ChannelEffect::ResetsControllers));
    for (n, mode) in [
        (122, Mode::LocalControl),
        (124, Mode::Omni),
        (125, Mode::Omni),
        (126, Mode::MonoPoly),
        (127, Mode::MonoPoly),
    ] {
        assert_eq!(cc(n), Some(ChannelEffect::Mode(mode)), "CC {n}");
    }
}

/// Portamento Control, the Velocity Prefix and Data Increment and Decrement are events.
#[test]
fn the_controllers_that_are_events_set_nothing() {
    for n in [84, 88, 96, 97] {
        assert_eq!(cc(n), None, "CC {n}");
    }
}

/// Notes and Polyphonic Pressure are no channel state; Program Change, Channel Pressure and
/// Pitch Bend are.
#[test]
fn notes_are_no_state_and_program_pressure_and_bend_are() {
    let note = NoteNumber::new(60).unwrap();
    let seven = U7::new(9).unwrap();
    assert_eq!(ChannelEffect::of(ChannelVoice::note_on(note, seven)), None);
    assert_eq!(ChannelEffect::of(ChannelVoice::note_off(note, seven)), None);
    assert_eq!(
        ChannelEffect::of(ChannelVoice::PolyPressure {
            note,
            pressure: seven
        }),
        None
    );
    assert_eq!(
        ChannelEffect::of(ChannelVoice::ProgramChange(seven)),
        Some(ChannelEffect::Sets(ChannelState::Program))
    );
    assert_eq!(
        ChannelEffect::of(ChannelVoice::ChannelPressure(seven)),
        Some(ChannelEffect::Sets(ChannelState::Pressure))
    );
    assert_eq!(
        ChannelEffect::of(ChannelVoice::PitchBend(U14::new(3).unwrap())),
        Some(ChannelEffect::Sets(ChannelState::Bend))
    );
}

/// RP-015 (Response to Reset All Controllers): Expression goes to 127, Modulation and the
/// pedals (with the LSBs of the first two, and Hold 2) to 0, the pressure to 0 and the bend to
/// the centre; nothing else is reset.
#[test]
fn reset_all_controllers_returns_the_rp015_states_to_their_values() {
    for n in 0..=127 {
        let controller = ControllerNumber::new(n).unwrap();
        let state = ChannelState::Controller(controller);
        let reset = [1, 11, 33, 43, 64, 65, 66, 67, 69].contains(&n);
        let want = reset.then_some(StateValue::Controller {
            controller,
            value: if n == 11 { U7::MAX } else { U7::MIN },
        });
        assert_eq!(state.reset_value(), want, "CC {n}");
        assert_eq!(
            ChannelState::RESET_ALL_CONTROLLERS.contains(&state),
            reset,
            "CC {n}"
        );
    }
    assert_eq!(
        ChannelState::Pressure.reset_value(),
        Some(StateValue::Pressure(U7::MIN))
    );
    assert_eq!(
        ChannelState::Bend.reset_value(),
        Some(StateValue::Bend(U14::new(0x2000).unwrap()))
    );
    assert_eq!(ChannelState::Program.reset_value(), None);
    assert_eq!(ChannelState::RESET_ALL_CONTROLLERS.len(), 11);
}
