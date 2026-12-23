use tutti_units::{Cents, Normalized, Semitones};

use super::*;

fn state() -> ControllerState {
    ControllerState::new(InitialValues {
        volume: u7(100),
        pan: u7(64),
        expression: u7(127),
        reverb_send: U7::MIN,
        chorus_send: U7::MIN,
        bend_range: Semitones::new(2.0),
        modulation_range: Cents::new(50.0),
    })
}

fn u7(value: u8) -> U7 {
    U7::new(value).unwrap()
}

fn told(state: &ControllerState) -> Vec<ChannelVoice> {
    let mut sent = Vec::new();
    state.chase(&self::state(), |voice| sent.push(voice));
    sent
}

fn play(state: &mut ControllerState, voice: ChannelVoice) {
    match voice {
        ChannelVoice::ControlChange { controller, value } => {
            state.control(controller, value);
        }
        ChannelVoice::ChannelPressure(value) => {
            state.set_pressure(Normalized::round_from(value));
        }
        ChannelVoice::PitchBend(value) => state.set_wheel(Bipolar::round_from(value)),
        ChannelVoice::RegisteredController { controller, value } => {
            let data = DataEntry::from(value);
            match controller {
                Rpn::TUNING_PROGRAM_SELECT => state.set_tuning_program(data.msb()),
                Rpn::TUNING_BANK_SELECT => state.set_tuning_bank(data.msb()),
                _ => {
                    state.set_registered(controller, data).unwrap();
                }
            }
        }
        other => panic!("not channel state: {other:?}"),
    }
}

/// A state that holds a value of every kind.
fn touched() -> ControllerState {
    let mut s = state();
    for (controller, value) in [
        (ControllerNumber::MODULATION_WHEEL, 20),
        (MOD_WHEEL_LSB, 1),
        (ControllerNumber::CHANNEL_VOLUME, 3),
        (ControllerNumber::PAN, 4),
        (ControllerNumber::EXPRESSION, 5),
        (ControllerNumber::PORTAMENTO_TIME, 6),
    ] {
        s.control_midi1(controller, u7(value));
    }
    s.set_pressure(Normalized::round_from(ControlValue::from(u7(9))));
    s.set_wheel(Bipolar::round_from(BendValue::new(0xC000_0000)));
    for (rpn, msb, lsb) in [
        (Rpn::PITCH_BEND_SENSITIVITY, 12, 0),
        (Rpn::CHANNEL_FINE_TUNING, 70, 0),
        (Rpn::CHANNEL_COARSE_TUNING, 65, 0),
        (Rpn::MODULATION_DEPTH_RANGE, 1, 0),
    ] {
        s.set_registered(rpn, DataEntry::new(u7(msb), u7(lsb)))
            .unwrap();
    }
    s.set_tuning_program(u7(3));
    s.set_tuning_bank(u7(1));
    s
}

/// A receiver sets its concept of the LSB to zero when an MSB is received: after MSB 100, LSB
/// 64, MSB 100 the 14-bit value is 100 * 128, not 100 * 128 + 64.
/// Spec: m1/rx/msb-zeroes-lsb
#[test]
fn an_msb_sets_the_lsb_to_zero() {
    let mut c = state();
    c.control_midi1(ControllerNumber::CHANNEL_VOLUME, u7(100));
    c.control_midi1(VOLUME_LSB, u7(64));
    c.control_midi1(ControllerNumber::CHANNEL_VOLUME, u7(100));
    assert_eq!(c.volume(), position(100 * 128));
}

/// The position a 14-bit MIDI 1.0 value stands for.
fn position(value: u16) -> Normalized {
    Normalized::clamped(f64::from(value) / 16383.0)
}

/// MIDI 1.0 Detailed Specification 4.2.1 p.11: CC 0 to 31 are the MSB and CC 32 to 63 the LSB
/// of the same controller, so MSB 100 then LSB 64 is the 14-bit value 100 * 128 + 64.
#[test]
fn a_midi1_msb_then_lsb_pair_is_one_14_bit_value() {
    let mut c = state();
    for (msb, lsb) in [
        (ControllerNumber::MODULATION_WHEEL, MOD_WHEEL_LSB),
        (ControllerNumber::CHANNEL_VOLUME, VOLUME_LSB),
        (ControllerNumber::EXPRESSION, EXPRESSION_LSB),
    ] {
        c.control_midi1(msb, u7(100));
        c.control_midi1(lsb, u7(64));
    }
    let want = position(100 * 128 + 64);
    assert_eq!(
        (c.modulation(), c.volume(), c.expression()),
        (want, want, want)
    );
}

/// M2-104 section 7.4.6 p.52: a MIDI 2.0 Control Change has a 32-bit value, and a receiver
/// keeps all of it.
///
/// Spec: m2-104/rx/control-change-resolution
#[test]
fn a_midi2_control_change_keeps_its_32_bits() {
    let mut c = state();
    for controller in [
        ControllerNumber::MODULATION_WHEEL,
        ControllerNumber::CHANNEL_VOLUME,
        ControllerNumber::EXPRESSION,
    ] {
        c.control(controller, ControlValue::MAX);
    }
    assert_eq!(
        (c.modulation(), c.volume(), c.expression()),
        (Normalized::MAX, Normalized::MAX, Normalized::MAX)
    );
    c.control(ControllerNumber::PAN, ControlValue::MAX);
    assert_eq!(c.pan_steps(), 16383.0);
    c.control(ControllerNumber::PAN, ControlValue::CENTER);
    assert_eq!(c.pan_steps(), 8192.0);
    // Two words that share their top 14 bits are still two values.
    let word = ControlValue::new(0x4000_0001);
    c.control(ControllerNumber::CHANNEL_VOLUME, word);
    assert_eq!(c.volume(), Normalized::round_from(word));
    c.control(ControllerNumber::PAN, ControlValue::new(0x4000_0000));
    let pan = c.pan_steps();
    c.control(ControllerNumber::PAN, word);
    assert!(c.pan_steps() > pan);
    c.control(
        ControllerNumber::PORTAMENTO_TIME,
        ControlValue::new(0x4000_0000),
    );
    let time = c.portamento_time_steps();
    c.control(ControllerNumber::PORTAMENTO_TIME, word);
    assert!(c.portamento_time_steps() > time);
}

/// M2-104 appendix D.3.3 p.104: the translator leaves a MIDI 1.0 MSB and LSB as two Control
/// Changes, each value scaled up (M2-115 section 3), so a receiver of the translated stream
/// reads the pair as the 14-bit value, and an MSB alone as its scaled value.
#[test]
fn a_translated_midi1_pair_is_read_as_the_14_bit_value() {
    let mut c = state();
    c.control(
        ControllerNumber::CHANNEL_VOLUME,
        ControlValue::from(u7(127)),
    );
    assert_eq!(c.volume(), Normalized::MAX);
    c.control(
        ControllerNumber::CHANNEL_VOLUME,
        ControlValue::from(u7(100)),
    );
    c.control(VOLUME_LSB, ControlValue::from(u7(64)));
    assert_eq!(c.volume(), position(100 * 128 + 64));
}

/// MIDI 1.0 Detailed Specification 4.2.1 p.11: an MSB sets the receiver's LSB to zero, so an
/// LSB sent before it has no part in the value the next LSB makes.
#[test]
fn a_midi2_msb_drops_the_earlier_lsb() {
    let mut c = state();
    c.control(
        ControllerNumber::CHANNEL_VOLUME,
        ControlValue::from(u7(100)),
    );
    c.control(VOLUME_LSB, ControlValue::from(u7(64)));
    c.control(
        ControllerNumber::CHANNEL_VOLUME,
        ControlValue::from(u7(127)),
    );
    assert_eq!(c.volume(), Normalized::MAX);
}

/// A chase of a full-resolution value makes the same value, not its top 14 bits.
#[test]
fn a_chase_carries_all_32_bits() {
    let mut from = state();
    from.control(
        ControllerNumber::MODULATION_WHEEL,
        ControlValue::new(0x1234_5678),
    );
    from.control_midi1(ControllerNumber::CHANNEL_VOLUME, u7(3));
    let mut heir = state();
    for voice in told(&from) {
        play(&mut heir, voice);
    }
    assert_eq!(heir, from);
}

/// An untouched channel writes nothing.
#[test]
fn a_fresh_state_chases_nothing() {
    assert_eq!(told(&state()), []);
}

/// The messages a chase writes make a fresh channel equal to the one chased, and there are at most [`ControllerState::CHASE_MESSAGES`].
#[test]
fn a_fresh_state_fed_the_chase_is_equal() {
    let from = touched();
    let sent = told(&from);
    assert!(sent.len() <= ControllerState::CHASE_MESSAGES, "{sent:?}");
    let mut heir = state();
    for voice in sent {
        play(&mut heir, voice);
    }
    assert_eq!(heir, from);
}

/// RP-015: Expression goes to 127, Modulation to 0, the pressure to 0 and the wheel to the
/// centre; volume, pan, the parameters and the tunings stay.
/// Spec: rp-015/rx/resets, rp-015/rx/keeps
#[test]
fn reset_all_controllers_returns_the_listed_states_and_keeps_the_rest() {
    let before = touched();
    let mut c = before;
    c.reset_all_controllers();
    assert_eq!(c.expression(), state().expression());
    assert_eq!(c.modulation(), Normalized::MIN);
    assert_eq!(c.pressure(), Normalized::MIN);
    assert_eq!(c.pitch(), Semitones::new(1.0) + before.fine);
    assert_eq!(
        (c.volume(), c.pan_steps(), c.modulation_range()),
        (before.volume(), before.pan_steps(), Cents::new(100.0))
    );
    assert_eq!((c.tuning_bank(), c.tuning_program()), (u7(1), u7(3)));
    assert_ne!(c.pan_steps(), state().pan_steps());
}

/// M2-104 section 7.4.8: a delta is added to the current value, and past either end of the word
/// it stays there.
/// Spec: m2-104/rx/relative-registered
#[test]
fn a_relative_change_saturates_at_the_ends_of_the_word() {
    let s = touched();
    let now = ControlValue::from(s.registered_data(Rpn::PITCH_BEND_SENSITIVITY).unwrap());
    let rpn = Rpn::PITCH_BEND_SENSITIVITY;
    assert_eq!(
        s.relative_value(rpn, 2 << 25),
        Some(ControlValue::new(now.get() + (2 << 25)))
    );
    assert_eq!(s.relative_value(rpn, i32::MIN), Some(ControlValue::MIN));
    assert_eq!(
        ControlValue::MAX.saturating_add_signed(1),
        ControlValue::MAX
    );
    assert_eq!(s.relative_value(Rpn::MPE_CONFIGURATION_MESSAGE, 1), None);
}

/// RPN 1 and 2 move the channel's pitch, fine and coarse, and RPN 5 the range of the wheel.
///
/// Spec: m2-104/rx/channel-tuning, m2-104/rx/modulation-depth-range
#[test]
fn the_tunings_move_the_pitch_and_rpn_5_the_wheels_range() {
    let mut s = state();
    let data = |msb| DataEntry::new(u7(msb), U7::MIN);
    s.set_registered(Rpn::CHANNEL_COARSE_TUNING, data(66));
    assert_eq!(s.pitch(), Semitones::new(2.0));
    s.set_registered(Rpn::CHANNEL_FINE_TUNING, data(96));
    assert_eq!(s.pitch(), Semitones::new(2.5));
    s.set_registered(Rpn::MODULATION_DEPTH_RANGE, data(2));
    s.control_midi1(ControllerNumber::MODULATION_WHEEL, U7::MAX);
    assert_eq!(s.modulation_range(), Cents::new(200.0));
}

/// RP-018 on the values the state holds: a step is the data the parameter reads, one up; a
/// parameter it does not keep has none. Control Changes 96 and 97 change nothing by
/// themselves (M2-104 Appendix D.3.3).
#[test]
fn a_data_step_moves_the_selected_parameter() {
    let mut s = state();
    let before = s;
    s.control_midi1(ControllerNumber::DATA_INCREMENT, u7(0));
    assert_eq!(s, before);
    let data = s
        .step_data(Rpn::PITCH_BEND_SENSITIVITY, DataStep::Increment)
        .unwrap();
    assert_eq!((data.msb().get(), data.lsb().get()), (2, 1));
    assert_eq!(s.step_data(Rpn::NULL, DataStep::Increment), None);
}

/// Pitch Bend Sensitivity is semitones and cents (M2-104 section 7.4.7.1); 100 cents or more
/// are no cents, so the entry is refused and the range stays.
///
/// Spec: m2-104/rx/bend-sensitivity
#[test]
fn a_bend_sensitivity_of_100_cents_is_refused() {
    let mut s = state();
    s.set_wheel(Bipolar::MAX);
    let entry = |cents| DataEntry::new(u7(4), u7(cents));
    assert_eq!(
        s.set_registered(Rpn::PITCH_BEND_SENSITIVITY, entry(100)),
        None
    );
    assert_eq!(s.pitch(), Semitones::new(2.0));
    assert_eq!(
        s.set_registered(Rpn::PITCH_BEND_SENSITIVITY, entry(50)),
        Some(Changed::Pitch)
    );
    assert_eq!(s.pitch(), Semitones::new(4.5));
}

/// Portamento On/Off, the Legato Footswitch and Portamento Control say how notes are struck:
/// the note receiver keeps them, and here they change nothing.
#[test]
fn the_note_switches_are_not_channel_state() {
    let mut c = state();
    for controller in [
        ControllerNumber::PORTAMENTO_ON_OFF,
        ControllerNumber::LEGATO_FOOTSWITCH,
        ControllerNumber::PORTAMENTO_CONTROL,
    ] {
        c.control(controller, ControlValue::MAX);
        c.control_midi1(controller, u7(127));
    }
    assert_eq!(c, state());
    assert_eq!(told(&c), []);
}

/// RP-015: Reset All Controllers does not reset the Sound Controllers, CC 70 to 79; each keeps
/// its 32 bits and is chased as one Control Change.
#[test]
fn a_sound_controller_keeps_its_32_bits_and_is_chased() {
    let fresh = state();
    for number in 70..=79 {
        let controller = ControllerNumber::new(number).unwrap();
        let mut state = fresh;
        assert_eq!(state.sound_controller(controller), Some(Bipolar::NEUTRAL));
        let value = ControlValue::new(0x1234_5678);
        state.control(controller, value);
        state.reset_all_controllers();
        let mut messages = Vec::new();
        state.chase(&fresh, |message| messages.push(message));
        assert_eq!(
            messages,
            [ChannelVoice::ControlChange { controller, value }],
            "CC {number}"
        );
    }
    assert_eq!(fresh.sound_controller(ControllerNumber::PAN), None);
}

/// The send levels keep their 32 bits, stay through Reset All Controllers (RP-015) and are
/// chased; the MIDI 1.0 value scales to the 32-bit one.
#[test]
fn the_send_levels_are_kept_and_chased() {
    let mut state = state();
    let value = ControlValue::new(0x1234_5678);
    state.control(ControllerNumber::EFFECTS_1_DEPTH, value);
    state.control_midi1(ControllerNumber::EFFECTS_3_DEPTH, u7(64));
    state.reset_all_controllers();
    assert_eq!(state.reverb_send(), value);
    assert_eq!(state.chorus_send(), ControlValue::CENTER);
    assert_eq!(
        told(&state),
        [
            ChannelVoice::ControlChange {
                controller: ControllerNumber::EFFECTS_1_DEPTH,
                value,
            },
            ChannelVoice::ControlChange {
                controller: ControllerNumber::EFFECTS_3_DEPTH,
                value: ControlValue::CENTER,
            },
        ]
    );
}
