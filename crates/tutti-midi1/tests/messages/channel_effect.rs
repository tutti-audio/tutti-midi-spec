//! What a MIDI 1.0 Channel Voice message does to its channel's state, and what Reset All
//! Controllers (RP-015) returns, at MIDI 1.0 resolution.

use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::control_change::{
    ChannelEffect, ChannelModeSetting, ChannelState, ControllerNumber, StateValue, Stop,
};
use tutti_midi1::{U7, U14};

fn controller_effect(n: u8) -> Option<ChannelEffect> {
    channel_voice::Message::control_change(ControllerNumber::new(n).unwrap(), U7::new(1).unwrap())
        .effect()
}

/// Control Change 120 to 127 (Channel Mode Messages): All Sound Off and All Notes Off end the
/// notes, Reset All Controllers resets, and Local Control, Omni and Mono/Poly are settings.
#[test]
fn the_channel_mode_messages_are_commands() {
    assert_eq!(
        controller_effect(120),
        Some(ChannelEffect::EndsNotes(Stop::Cut))
    );
    assert_eq!(
        controller_effect(123),
        Some(ChannelEffect::EndsNotes(Stop::Release))
    );
    assert_eq!(
        controller_effect(121),
        Some(ChannelEffect::ResetsControllers)
    );
    for (n, mode) in [
        (122, ChannelModeSetting::LocalControl),
        (124, ChannelModeSetting::Omni),
        (125, ChannelModeSetting::Omni),
        (126, ChannelModeSetting::MonoPoly),
        (127, ChannelModeSetting::MonoPoly),
    ] {
        assert_eq!(
            controller_effect(n),
            Some(ChannelEffect::Mode(mode)),
            "CC {n}"
        );
    }
}

/// Portamento Control, the Velocity Prefix and Data Increment and Decrement are events.
#[test]
fn the_controllers_that_are_events_set_nothing() {
    for n in [84, 88, 96, 97] {
        assert_eq!(controller_effect(n), None, "CC {n}");
    }
}

/// Notes and Polyphonic Pressure are no channel state; Program Change, Channel Pressure and
/// Pitch Bend are.
#[test]
fn notes_are_no_state_and_program_pressure_and_bend_are() {
    let note = NoteNumber::new(60).unwrap();
    let seven = U7::new(9).unwrap();
    assert_eq!(channel_voice::Message::note_on(note, seven).effect(), None);
    assert_eq!(channel_voice::Message::note_off(note, seven).effect(), None);
    assert_eq!(
        channel_voice::Message::PolyphonicKeyPressure {
            note,
            pressure: seven
        }
        .effect(),
        None
    );
    assert_eq!(
        channel_voice::Message::ProgramChange(seven).effect(),
        Some(ChannelEffect::Sets(ChannelState::Program))
    );
    assert_eq!(
        channel_voice::Message::ChannelPressure(seven).effect(),
        Some(ChannelEffect::Sets(ChannelState::ChannelPressure))
    );
    assert_eq!(
        channel_voice::Message::PitchBend(U14::new(3).unwrap()).effect(),
        Some(ChannelEffect::Sets(ChannelState::PitchBend))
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
        ChannelState::ChannelPressure.reset_value(),
        Some(StateValue::ChannelPressure(U7::MIN))
    );
    assert_eq!(
        ChannelState::PitchBend.reset_value(),
        Some(StateValue::PitchBend(U14::new(0x2000).unwrap()))
    );
    assert_eq!(ChannelState::Program.reset_value(), None);
    assert_eq!(ChannelState::RESET_ALL_CONTROLLERS.len(), 11);
}

/// Velocity 0 means Note Off (MIDI 1.0 Detailed Specification, Note On): a Note On starts a note
/// above velocity 0 and ends it at 0, and a Note Off ends it.
///
/// Spec: m1/rx/velocity-zero-is-a-note-off, m1/p.10#6
#[test]
fn a_note_on_at_velocity_zero_ends_its_note() {
    let key = NoteNumber::new(60).unwrap();
    let note_on = |velocity: u8| channel_voice::Message::note_on(key, U7::new(velocity).unwrap());
    assert_eq!(
        (note_on(1).started_note(), note_on(1).ended_note()),
        (Some(key), None)
    );
    assert_eq!(
        (note_on(127).started_note(), note_on(127).ended_note()),
        (Some(key), None)
    );
    assert_eq!(
        (note_on(0).started_note(), note_on(0).ended_note()),
        (None, Some(key))
    );
    let off = channel_voice::Message::note_off(key, U7::new(64).unwrap());
    assert_eq!((off.started_note(), off.ended_note()), (None, Some(key)));
    let pressure = channel_voice::Message::PolyphonicKeyPressure {
        note: key,
        pressure: U7::MAX,
    };
    assert_eq!(
        (pressure.started_note(), pressure.ended_note()),
        (None, None)
    );
}

/// The mode messages (124 to 127) end the notes as All Notes Off does.
/// Spec: m1/rx/mode-messages-end-notes
#[test]
fn the_mode_messages_release_like_all_notes_off() {
    for n in 123..=127 {
        assert_eq!(
            ControllerNumber::new(n).unwrap().stop(),
            Some(Stop::Release),
            "CC {n}"
        );
    }
}

/// A switch controller, Damper Pedal and Sostenuto among them, is ON from 64.
/// Spec: m1/control-change-switch, m1/rx/switches, gm2/rx/damper
#[test]
fn a_pedal_is_down_at_64() {
    assert!(!U7::new(63).unwrap().is_on());
    assert!(U7::new(64).unwrap().is_on());
    assert!(U7::new(127).unwrap().is_on());
}

/// All Sound Off cuts, All Notes Off releases, Reset All Controllers ends no note.
/// Spec: m1/rx/all-sound-off
#[test]
fn the_stops_differ_in_what_they_cut() {
    assert_eq!(ControllerNumber::ALL_SOUND_OFF.stop(), Some(Stop::Cut));
    assert_eq!(ControllerNumber::ALL_NOTES_OFF.stop(), Some(Stop::Release));
    assert_eq!(ControllerNumber::RESET_ALL_CONTROLLERS.stop(), None);
    assert_eq!(
        controller_effect(121),
        Some(ChannelEffect::ResetsControllers)
    );
}

/// The other controllers are the instrument's own: they end no note and reset nothing.
/// Spec: m1/channel-mode-messages
#[test]
fn the_rest_ends_no_note_and_resets_nothing() {
    for n in [0u8, 1, 7, 10, 11, 74, 91, 93, 122] {
        assert_eq!(ControllerNumber::new(n).unwrap().stop(), None, "CC {n}");
        assert!(
            !matches!(
                controller_effect(n),
                Some(ChannelEffect::EndsNotes(_) | ChannelEffect::ResetsControllers)
            ),
            "CC {n}"
        );
    }
}
