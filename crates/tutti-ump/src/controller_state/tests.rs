use tutti_units::{Cents, Normalized, Pan, Semitones};

use super::*;

fn state() -> ControllerState {
    ControllerState::new(Semitones::new(2.0))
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
            state.control(controller, value.to_u7());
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
        (ControllerNumber::PORTAMENTO_ON_OFF, 127),
        (ControllerNumber::LEGATO_FOOTSWITCH, 127),
        (ControllerNumber::PORTAMENTO_CONTROL, 60),
    ] {
        s.control(controller, u7(value));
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
    c.control(ControllerNumber::CHANNEL_VOLUME, u7(100));
    c.control(VOLUME_LSB, u7(64));
    c.control(ControllerNumber::CHANNEL_VOLUME, u7(100));
    assert_eq!(c.volume(), position(U14::new(100 * 128).unwrap()));
}

/// An untouched channel writes nothing.
#[test]
fn a_fresh_state_chases_nothing() {
    assert_eq!(told(&state()), []);
}

/// The messages a chase writes make a fresh channel equal to the one chased, but for the key
/// last struck, and there are at most [`ControllerState::CHASE_MESSAGES`].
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

/// RP-015: Expression goes to 127, Modulation and Portamento On to 0, the pressure to 0 and
/// the wheel to the centre; volume, pan, the parameters, the tunings and the Legato Footswitch
/// stay.
/// Spec: rp-015/rx/resets, rp-015/rx/keeps
#[test]
fn reset_all_controllers_returns_the_listed_states_and_keeps_the_rest() {
    let before = touched();
    let mut c = before;
    c.reset_all_controllers();
    assert_eq!(c.expression(), state().expression());
    assert_eq!(c.modulation(), Normalized::MIN);
    assert_eq!(c.pressure(), Normalized::MIN);
    assert!(!c.is_portamento_on());
    assert_eq!(c.pitch(), Semitones::new(1.0) + before.fine);
    assert_eq!(
        (c.volume(), c.pan(), c.modulation_range(), c.is_legato_on()),
        (before.volume(), before.pan(), Cents::new(100.0), true)
    );
    assert_eq!((c.tuning_bank(), c.tuning_program()), (u7(1), u7(3)));
    assert_ne!(c.pan(), Pan::NEUTRAL);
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
        s.relative(rpn, 2 << 25),
        Some(ControlValue::new(now.get() + (2 << 25)))
    );
    assert_eq!(s.relative(rpn, i32::MIN), Some(ControlValue::MIN));
    assert_eq!(
        ControlValue::MAX.saturating_add_signed(1),
        ControlValue::MAX
    );
    assert_eq!(s.relative(Rpn::MPE_CONFIGURATION_MESSAGE, 1), None);
}

/// General MIDI 2 section 3.3.2: a channel nothing was told has no modulation, over the
/// default range.
///
/// Spec: gm2/rx/modulation-depth
#[test]
fn a_fresh_state_has_no_modulation() {
    let s = state();
    assert_eq!(s.modulation_depth(), Cents::new(0.0));
    assert_eq!(s.modulation_range(), Cents::new(50.0));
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
    s.control(ControllerNumber::MODULATION_WHEEL, U7::MAX);
    assert_eq!(s.modulation_range(), Cents::new(200.0));
}

/// RP-018 on the values the state holds: a step is the data the parameter reads, one up; a
/// parameter it does not keep has none. Control Changes 96 and 97 change nothing by
/// themselves (M2-104 Appendix D.3.3).
#[test]
fn a_data_step_moves_the_selected_parameter() {
    let mut s = state();
    let before = s;
    s.control(ControllerNumber::DATA_INCREMENT, u7(0));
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
