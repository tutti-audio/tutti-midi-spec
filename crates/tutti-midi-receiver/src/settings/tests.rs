use tutti_units::{Cents, Normalized, Semitones};

use super::*;
use crate::ItemSet;
use crate::per_note::sensitivity_range;

const MOD_WHEEL_LSB: ControllerNumber = ControllerNumber::MODULATION_WHEEL.lsb().unwrap();
const VOLUME_LSB: ControllerNumber = ControllerNumber::CHANNEL_VOLUME.lsb().unwrap();
const EXPRESSION_LSB: ControllerNumber = ControllerNumber::EXPRESSION.lsb().unwrap();

fn state() -> ChannelSettings {
    ChannelSettings::DEFAULT
}

fn u7(value: u8) -> U7 {
    U7::new(value).unwrap()
}

fn chased(state: &ChannelSettings) -> Vec<ChannelVoice> {
    let mut sent = Vec::new();
    state.chase(&self::state(), |voice| sent.push(voice));
    sent
}

fn play(state: &mut ChannelSettings, voice: ChannelVoice) {
    match voice {
        ChannelVoice::ControlChange { controller, value } => {
            state.set_controller(controller, value);
        }
        ChannelVoice::AssignableController { controller, value } => {
            state.set_assignable(controller, value);
        }
        ChannelVoice::ChannelPressure(value) => {
            state.set_pressure(Normalized::round_from(value));
        }
        ChannelVoice::PitchBend(value) => state.set_pitch_bend(Bipolar::round_from(value)),
        ChannelVoice::ProgramChange { program, bank } => state.set_program(program, bank),
        ChannelVoice::RegisteredController { controller, value }
            if controller == Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND =>
        {
            state.set_per_note_pitch_bend_sensitivity(sensitivity_range(value));
        }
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
fn touched() -> ChannelSettings {
    let mut settings = state();
    for (controller, value) in [
        (ControllerNumber::MODULATION_WHEEL, 20),
        (MOD_WHEEL_LSB, 1),
        (ControllerNumber::CHANNEL_VOLUME, 3),
        (ControllerNumber::PAN, 4),
        (ControllerNumber::EXPRESSION, 5),
        (ControllerNumber::PORTAMENTO_TIME, 6),
    ] {
        settings.set_controller_midi1(controller, u7(value));
    }
    settings.set_pressure(Normalized::round_from(ControlValue::from(u7(9))));
    settings.set_pitch_bend(Bipolar::round_from(BendValue::new(0xC000_0000)));
    for (rpn, msb, lsb) in [
        (Rpn::PITCH_BEND_SENSITIVITY, 12, 0),
        (Rpn::CHANNEL_FINE_TUNING, 70, 0),
        (Rpn::CHANNEL_COARSE_TUNING, 65, 0),
        (Rpn::MODULATION_DEPTH_RANGE, 1, 0),
    ] {
        settings
            .set_registered(rpn, DataEntry::new(u7(msb), u7(lsb)))
            .unwrap();
    }
    settings.set_tuning_program(u7(3));
    settings.set_tuning_bank(u7(1));
    settings
}

/// An MSB clears the LSB a receiver had: MSB 100, LSB 64 and then MSB 100 again read as the
/// 14-bit value 100 * 128, with nothing of the 64 left (MIDI 1.0 Detailed Specification,
/// Controller LSB and MSB).
/// Spec: m1/rx/msb-zeroes-lsb
#[test]
fn an_msb_sets_the_lsb_to_zero() {
    let mut channel = state();
    channel.set_controller_midi1(ControllerNumber::CHANNEL_VOLUME, u7(100));
    channel.set_controller_midi1(VOLUME_LSB, u7(64));
    channel.set_controller_midi1(ControllerNumber::CHANNEL_VOLUME, u7(100));
    assert_eq!(channel.volume(), position(100 * 128));
}

/// The position a 14-bit MIDI 1.0 value stands for.
fn position(value: u16) -> Normalized {
    Normalized::clamped(f64::from(value) / 16383.0)
}

/// MIDI 1.0 Detailed Specification 4.2.1 p.11: CC 0 to 31 are the MSB and CC 32 to 63 the LSB
/// of the same controller, so MSB 100 then LSB 64 is the 14-bit value 100 * 128 + 64.
#[test]
fn a_midi1_msb_then_lsb_pair_is_one_14_bit_value() {
    let mut channel = state();
    for (msb, lsb) in [
        (ControllerNumber::MODULATION_WHEEL, MOD_WHEEL_LSB),
        (ControllerNumber::CHANNEL_VOLUME, VOLUME_LSB),
        (ControllerNumber::EXPRESSION, EXPRESSION_LSB),
    ] {
        channel.set_controller_midi1(msb, u7(100));
        channel.set_controller_midi1(lsb, u7(64));
    }
    let expected = position(100 * 128 + 64);
    assert_eq!(
        (channel.modulation(), channel.volume(), channel.expression()),
        (expected, expected, expected)
    );
}

/// M2-104 section 7.4.6 p.52: a MIDI 2.0 Control Change has a 32-bit value, and a receiver
/// keeps all of it.
///
/// Spec: m2-104/rx/control-change-resolution
#[test]
fn a_midi2_control_change_keeps_its_32_bits() {
    let mut channel = state();
    for controller in [
        ControllerNumber::MODULATION_WHEEL,
        ControllerNumber::CHANNEL_VOLUME,
        ControllerNumber::EXPRESSION,
    ] {
        channel.set_controller(controller, ControlValue::MAX);
    }
    assert_eq!(
        (channel.modulation(), channel.volume(), channel.expression()),
        (Normalized::MAX, Normalized::MAX, Normalized::MAX)
    );
    channel.set_controller(ControllerNumber::PAN, ControlValue::MAX);
    assert_eq!(channel.pan_steps(), 16383.0);
    channel.set_controller(ControllerNumber::PAN, ControlValue::CENTER);
    assert_eq!(channel.pan_steps(), 8192.0);
    // Two words that share their top 14 bits are still two values.
    let word = ControlValue::new(0x4000_0001);
    channel.set_controller(ControllerNumber::CHANNEL_VOLUME, word);
    assert_eq!(channel.volume(), Normalized::round_from(word));
    channel.set_controller(ControllerNumber::PAN, ControlValue::new(0x4000_0000));
    let pan = channel.pan_steps();
    channel.set_controller(ControllerNumber::PAN, word);
    assert!(channel.pan_steps() > pan);
    channel.set_controller(
        ControllerNumber::PORTAMENTO_TIME,
        ControlValue::new(0x4000_0000),
    );
    let time = channel.portamento_time_steps();
    channel.set_controller(ControllerNumber::PORTAMENTO_TIME, word);
    assert!(channel.portamento_time_steps() > time);
}

/// M2-104 appendix D.3.3 p.104: the translator leaves a MIDI 1.0 MSB and LSB as two Control
/// Changes, each value scaled up (M2-115 section 3), so a receiver of the translated stream
/// reads the pair as the 14-bit value, and an MSB alone as its scaled value.
#[test]
fn a_translated_midi1_pair_is_read_as_the_14_bit_value() {
    let mut channel = state();
    channel.set_controller(
        ControllerNumber::CHANNEL_VOLUME,
        ControlValue::from(u7(127)),
    );
    assert_eq!(channel.volume(), Normalized::MAX);
    channel.set_controller(
        ControllerNumber::CHANNEL_VOLUME,
        ControlValue::from(u7(100)),
    );
    channel.set_controller(VOLUME_LSB, ControlValue::from(u7(64)));
    assert_eq!(channel.volume(), position(100 * 128 + 64));
}

/// MIDI 1.0 Detailed Specification 4.2.1 p.11: an MSB sets the receiver's LSB to zero, so an
/// LSB sent before it has no part in the value the next LSB makes.
#[test]
fn a_midi2_msb_drops_the_earlier_lsb() {
    let mut channel = state();
    channel.set_controller(
        ControllerNumber::CHANNEL_VOLUME,
        ControlValue::from(u7(100)),
    );
    channel.set_controller(VOLUME_LSB, ControlValue::from(u7(64)));
    channel.set_controller(
        ControllerNumber::CHANNEL_VOLUME,
        ControlValue::from(u7(127)),
    );
    assert_eq!(channel.volume(), Normalized::MAX);
}

/// A chase of a full-resolution value makes the same value, not its top 14 bits.
#[test]
fn a_chase_carries_all_32_bits() {
    let mut from = state();
    from.set_controller(
        ControllerNumber::MODULATION_WHEEL,
        ControlValue::new(0x1234_5678),
    );
    from.set_controller_midi1(ControllerNumber::CHANNEL_VOLUME, u7(3));
    let mut successor = state();
    for voice in chased(&from) {
        play(&mut successor, voice);
    }
    assert_eq!(successor, from);
}

/// An untouched channel writes nothing.
#[test]
fn a_fresh_state_chases_nothing() {
    assert_eq!(chased(&state()), []);
}

/// The messages a chase writes make a fresh channel equal to the one chased, and there are at most [`ChannelSettings::CHASE_MESSAGES`].
/// Spec: m1/p.t2#2
#[test]
fn a_fresh_state_fed_the_chase_is_equal() {
    let from = touched();
    let sent = chased(&from);
    assert!(sent.len() <= ChannelSettings::CHASE_MESSAGES, "{sent:?}");
    let mut successor = state();
    for voice in sent {
        play(&mut successor, voice);
    }
    assert_eq!(successor, from);
}

/// RP-015: Expression goes to 127, Modulation to 0, the pressure to 0 and Pitch Bend to the
/// centre; volume, pan, the parameters and the tunings stay.
/// Spec: rp-015/rx/resets, rp-015/rx/keeps
#[test]
fn reset_all_controllers_returns_the_listed_states_and_keeps_the_rest() {
    let before = touched();
    let mut channel = before;
    channel.reset_all_controllers();
    assert_eq!(channel.expression(), state().expression());
    assert_eq!(channel.modulation(), Normalized::MIN);
    assert_eq!(channel.pressure(), Normalized::MIN);
    assert_eq!(channel.pitch(), Semitones::new(1.0) + before.fine);
    assert_eq!(
        (
            channel.volume(),
            channel.pan_steps(),
            channel.modulation_depth_range()
        ),
        (before.volume(), before.pan_steps(), Cents::new(100.0))
    );
    assert_eq!(
        (channel.tuning_bank(), channel.tuning_program()),
        (u7(1), u7(3))
    );
    assert_ne!(channel.pan_steps(), state().pan_steps());
}

/// M2-104 section 7.4.8: a delta is added to the current value, and past either end of the word
/// it stays there.
/// Spec: m2-104/rx/relative-registered
#[test]
fn a_relative_change_saturates_at_the_ends_of_the_word() {
    let settings = touched();
    let now = ControlValue::from(
        settings
            .registered_data(Rpn::PITCH_BEND_SENSITIVITY)
            .unwrap(),
    );
    let rpn = Rpn::PITCH_BEND_SENSITIVITY;
    assert_eq!(
        settings.relative_value(rpn, 2 << 25),
        Some(ControlValue::new(now.get() + (2 << 25)))
    );
    assert_eq!(
        settings.relative_value(rpn, i32::MIN),
        Some(ControlValue::MIN)
    );
    assert_eq!(
        ControlValue::MAX.saturating_add_signed(1),
        ControlValue::MAX
    );
    assert_eq!(
        settings.relative_value(Rpn::MPE_CONFIGURATION_MESSAGE, 1),
        None
    );
}

/// RPN 1 and 2 move the channel's pitch, fine and coarse, and RPN 5 the Modulation Depth Range.
///
/// Spec: m2-104/rx/channel-tuning, m2-104/rx/modulation-depth-range
#[test]
fn the_tunings_move_the_pitch_and_rpn_5_the_modulation_depth_range() {
    let mut settings = state();
    let data = |msb| DataEntry::new(u7(msb), U7::MIN);
    settings.set_registered(Rpn::CHANNEL_COARSE_TUNING, data(66));
    assert_eq!(settings.pitch(), Semitones::new(2.0));
    settings.set_registered(Rpn::CHANNEL_FINE_TUNING, data(96));
    assert_eq!(settings.pitch(), Semitones::new(2.5));
    settings.set_registered(Rpn::MODULATION_DEPTH_RANGE, data(2));
    settings.set_controller_midi1(ControllerNumber::MODULATION_WHEEL, U7::MAX);
    assert_eq!(settings.modulation_depth_range(), Cents::new(200.0));
}

/// RP-018 on the values the state holds: a step is the data the parameter reads, one up; a
/// parameter it does not keep has none. Control Changes 96 and 97 change nothing by
/// themselves (M2-104 Appendix D.3.3).
#[test]
fn a_data_step_moves_the_selected_parameter() {
    let mut settings = state();
    let before = settings;
    settings.set_controller_midi1(ControllerNumber::DATA_INCREMENT, u7(0));
    let mut items = ItemSet::EMPTY;
    settings.differences(&before, &mut items);
    assert!(items.is_empty(), "{items:?}");
    let data = settings
        .step_data(Rpn::PITCH_BEND_SENSITIVITY, DataStep::Increment)
        .unwrap();
    assert_eq!((data.msb().get(), data.lsb().get()), (2, 1));
    assert_eq!(settings.step_data(Rpn::NULL, DataStep::Increment), None);
}

/// Pitch Bend Sensitivity is semitones and cents (M2-104 section 7.4.7.1); 100 cents or more
/// are no cents, so the entry is refused and the range stays.
///
/// Spec: m2-104/rx/bend-sensitivity
#[test]
fn a_bend_sensitivity_of_100_cents_is_refused() {
    let mut settings = state();
    settings.set_pitch_bend(Bipolar::MAX);
    let entry = |cents| DataEntry::new(u7(4), u7(cents));
    assert_eq!(
        settings.set_registered(Rpn::PITCH_BEND_SENSITIVITY, entry(100)),
        None
    );
    assert_eq!(settings.pitch(), Semitones::new(2.0));
    assert_eq!(
        settings.set_registered(Rpn::PITCH_BEND_SENSITIVITY, entry(50)),
        Some(Changed::Pitch)
    );
    assert_eq!(settings.pitch(), Semitones::new(4.5));
}

fn number(raw: u8) -> ControllerNumber {
    ControllerNumber::new(raw).unwrap()
}

/// The controllers that have a value: every number but Bank Select, Data Entry, the parameter
/// selects (M2-104 section 7.4.6) and the Channel Mode messages.
fn with_value() -> impl Iterator<Item = ControllerNumber> {
    (0..120)
        .filter(|raw| ![0, 6, 32, 38, 98, 99, 100, 101].contains(raw))
        .map(number)
}

/// MIDI 1.0 Detailed Specification, Control Change: each controller number is a controller of
/// its own, and a receiver keeps each at the resolution it was told, 7 bits in MIDI 1.0.
///
/// Spec: m1/rx/every-controller, sf2/8.2.1#controllers
#[test]
fn every_control_change_is_kept() {
    let mut settings = state();
    for controller in with_value() {
        settings.set_controller_midi1(controller, u7(controller.get()));
    }
    for controller in with_value() {
        assert_eq!(
            settings.controller(controller).to_u7().get(),
            controller.get(),
            "CC {}",
            controller.get()
        );
    }
}

/// M2-104 section 7.4.6: a MIDI 2.0 Control Change keeps all 32 bits, whatever its number.
///
/// Spec: m2-104/rx/control-change-resolution
#[test]
fn every_midi2_control_change_keeps_its_32_bits() {
    for controller in with_value() {
        let mut settings = state();
        settings.set_controller(controller, ControlValue::new(0x1234_5678));
        assert_eq!(
            settings.controller(controller),
            ControlValue::new(0x1234_5678),
            "CC {}",
            controller.get()
        );
    }
}

/// MIDI 1.0 Detailed Specification 4.2.1 p.11: controllers 0 to 31 are MSBs and 32 to 63
/// their LSBs, so a pair reads as 14 bits, the MSB on top; a new MSB sets the LSB to zero.
///
/// Spec: m1/rx/msb-zeroes-lsb, m1/p.12#1, m1/p.12#2, m1/p.12#4
#[test]
fn every_pair_reads_as_14_bits() {
    let mut settings = state();
    for msb in with_value().filter(|channel| channel.lsb().is_some()) {
        let lsb = msb.lsb().unwrap();
        settings.set_controller_midi1(msb, u7(100));
        settings.set_controller_midi1(lsb, u7(65));
        assert_eq!(
            settings.controller(msb),
            ControlValue::from(U14::new(12_865).unwrap())
        );
        assert_eq!(settings.controller(lsb).to_u7(), u7(65));
        settings.set_controller_midi1(msb, u7(100));
        assert_eq!(
            settings.controller(msb),
            ControlValue::from(U14::new(12_800).unwrap())
        );
        assert_eq!(settings.controller(lsb), ControlValue::MIN);
    }
}

/// A format that reads controllers apart gets what each number was last sent: a pair's MSB is
/// its own 7 bits, whatever the LSB is, and Reset All Controllers sends Expression 127 (RP-015).
#[test]
fn last_received_reads_each_number_of_a_pair_apart() {
    let mut settings = state();
    let msb = ControllerNumber::EXPRESSION;
    let told = |settings: &ChannelSettings, number| settings.last_received(number);
    let seven = |value| Some(ControlValue::from(u7(value)));

    settings.set_controller_midi1(msb, u7(100));
    assert_eq!(told(&settings, msb), seven(100));
    assert_eq!(told(&settings, EXPRESSION_LSB), seven(0));

    settings.set_controller_midi1(EXPRESSION_LSB, u7(65));
    assert_eq!(told(&settings, msb), seven(100));
    assert_eq!(told(&settings, EXPRESSION_LSB), seven(65));
    assert_eq!(
        settings.controller(msb),
        ControlValue::from(U14::new(12_865).unwrap())
    );

    let word = ControlValue::new(0x8123_4567);
    settings.set_controller(msb, word);
    assert_eq!(told(&settings, msb), Some(word));
    let entry = ControllerNumber::DATA_ENTRY_MSB;
    settings.set_controller(entry, word);
    assert_eq!(told(&settings, entry), Some(word));

    settings.reset_all_controllers();
    assert_eq!(told(&settings, msb), seven(127));
}

/// M2-104 section 7.4.6: a receiver ignores Bank Select, Data Entry and the parameter
/// selects. MIDI 1.0 Detailed Specification, Channel Mode Messages: 120 to 127 are commands.
///
/// Spec: m2-104/rx/ignored-control-changes
#[test]
fn a_control_change_with_no_value_changes_no_value() {
    let mut settings = state();
    let fresh = state();
    for raw in [0, 6, 32, 38, 98, 99, 100, 101]
        .into_iter()
        .chain(120..=127)
    {
        assert_eq!(settings.last_received(number(raw)), None, "CC {raw}");
        settings.set_controller(number(raw), ControlValue::MAX);
        assert_eq!(
            settings.last_received(number(raw)),
            Some(ControlValue::MAX),
            "CC {raw}"
        );
        settings.set_controller_midi1(number(raw), u7(9));
        assert_eq!(
            settings.last_received(number(raw)),
            Some(ControlValue::from(u7(9))),
            "CC {raw}"
        );
        assert_eq!(
            settings.controller(number(raw)),
            ControlValue::MIN,
            "CC {raw}"
        );
    }
    // Local Control (CC 122) is the one command whose value a channel keeps.
    assert!(!settings.local_control());
    let mut items = ItemSet::EMPTY;
    settings.differences(&fresh, &mut items);
    assert_eq!(
        items.iter().collect::<Vec<_>>(),
        [ChannelItem::Value(ChannelValue::LocalControl)]
    );
}

/// A fresh channel has the receiver's own starting values, Balance and the Sound Controllers in
/// the middle (MIDI 1.0 Detailed Specification p.13 puts Balance's even point at 64), and every
/// other controller at zero.
///
/// Spec: m1/rx/balance-centre
#[test]
fn a_fresh_channel_has_its_initial_controllers() {
    let settings = state();
    for controller in with_value() {
        let expected = match controller.get() {
            7 => 100,
            8 | 10 | 70..=79 => 64,
            11 => 127,
            _ => 0,
        };
        assert_eq!(
            settings.controller(controller).to_u7().get(),
            expected,
            "CC {}",
            controller.get()
        );
    }
}

/// RP-015, Details: Reset All Controllers sets Modulation (1), Expression (11), the pedals (64
/// to 67), Hold 2 (69) and the LSBs 33 and 43. It leaves every other controller as it was,
/// whether RP-015 lists it as left alone or does not list it.
///
/// Spec: rp-015/details#1, rp-015/rx/resets, rp-015/rx/keeps
#[test]
fn reset_all_controllers_resets_rp015s_controllers_and_no_other() {
    let mut settings = state();
    for controller in with_value() {
        settings.set_controller(controller, ControlValue::new(0x9234_5678));
    }
    let before = settings;
    settings.reset_all_controllers();
    for controller in with_value() {
        let expected = match controller.get() {
            11 => ControlValue::from(U14::new(127 << 7).unwrap()),
            1 | 33 | 43 | 64..=67 | 69 => ControlValue::MIN,
            _ => before.controller(controller),
        };
        assert_eq!(
            settings.controller(controller),
            expected,
            "CC {}",
            controller.get()
        );
    }
}

/// MIDI 1.0 Detailed Specification, Pitch Bend Change and Channel Pressure: Pitch Bend is 14
/// bits and the pressure 7, and each reads back as told.
///
/// Spec: m1/rx/wheel-and-pressure-read-back
#[test]
fn pitch_bend_and_pressure_read_back_at_their_midi1_widths() {
    let mut settings = state();
    for raw in 0..=U14::MAX.get() {
        let pitch_bend = U14::new(raw).unwrap();
        settings.set_pitch_bend(Bipolar::round_from(BendValue::from(pitch_bend)));
        assert_eq!(
            BendValue::round_from(settings.pitch_bend()).to_u14(),
            pitch_bend
        );
    }
    for raw in 0..=127 {
        settings.set_pressure(Normalized::round_from(ControlValue::from(u7(raw))));
        assert_eq!(
            ControlValue::round_from(settings.pressure()).to_u7(),
            u7(raw)
        );
    }
    settings.set_registered(Rpn::PITCH_BEND_SENSITIVITY, DataEntry::new(u7(12), u7(0)));
    assert_eq!(settings.pitch_bend_sensitivity(), Semitones::new(12.0));
}

/// A chase of every controller makes each again, and is at most
/// [`ChannelSettings::CHASE_MESSAGES`], which it reaches.
#[test]
fn a_chase_of_every_controller_makes_each_again() {
    let mut from = state();
    for controller in with_value().filter(|channel| channel.lsb().is_some() || channel.get() >= 64)
    {
        from.set_controller_midi1(controller, u7(3));
    }
    for controller in with_value().filter(|channel| channel.lsb().is_some()) {
        from.set_controller_midi1(controller.lsb().unwrap(), u7(5));
    }
    from.set_pressure(Normalized::MAX);
    from.set_program(u7(1), None);
    from.set_per_note_pitch_bend_sensitivity(Semitones::new(12.0));
    from.set_pitch_bend(Bipolar::MAX);
    for rpn in [
        Rpn::PITCH_BEND_SENSITIVITY,
        Rpn::CHANNEL_FINE_TUNING,
        Rpn::CHANNEL_COARSE_TUNING,
        Rpn::TUNING_PROGRAM_SELECT,
        Rpn::TUNING_BANK_SELECT,
        Rpn::MODULATION_DEPTH_RANGE,
    ] {
        // The tuning selections are refused here and set below.
        from.set_registered(rpn, DataEntry::new(u7(65), U7::MIN));
    }
    from.set_tuning_program(u7(3));
    from.set_tuning_bank(u7(1));
    from.set_controller(ControllerNumber::LOCAL_CONTROL, ControlValue::MIN);
    for index in 0..100 {
        from.set_assignable(Nrpn::new(u7(120), u7(index)), ControlValue::MAX);
    }
    let sent = chased(&from);
    assert_eq!(sent.len(), ChannelSettings::CHASE_MESSAGES);
    let mut successor = state();
    for voice in sent {
        play(&mut successor, voice);
    }
    for controller in with_value().filter(|channel| channel.effect().is_some()) {
        assert_eq!(
            successor.controller(controller),
            from.controller(controller),
            "CC {}",
            controller.get()
        );
    }
}

/// An LSB told before a 32-bit MSB is a controller of its own (M2-104 appendix D.3.3), and a
/// chase carries both.
#[test]
fn a_chase_carries_an_lsb_under_a_32_bit_msb() {
    let mut from = state();
    from.set_controller(number(2 + 32), ControlValue::new(0x1111_1111));
    from.set_controller(number(2), ControlValue::new(0x1234_5678));
    let mut successor = state();
    for voice in chased(&from) {
        play(&mut successor, voice);
    }
    assert_eq!(successor, from);
}

/// Portamento Control, the velocity prefix and Data Increment and Decrement are events: kept
/// as the last value told, and not told again to a successor.
#[test]
fn an_event_controller_is_kept_and_not_chased() {
    let mut settings = state();
    for raw in [84, 88, 96, 97] {
        settings.set_controller(number(raw), ControlValue::MAX);
        assert_eq!(settings.controller(number(raw)), ControlValue::MAX);
    }
    assert_eq!(chased(&settings), []);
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
        state.set_controller(controller, value);
        state.reset_all_controllers();
        let mut messages = Vec::new();
        state.chase(&fresh, |message| messages.push(message));
        // The reset tells the numbers it names, which the chase writes too.
        messages.retain(|message| {
            matches!(message, ChannelVoice::ControlChange { controller, .. }
                if (70..=79).contains(&controller.get()))
        });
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
    state.set_controller(ControllerNumber::EFFECTS_1_DEPTH, value);
    state.set_controller_midi1(ControllerNumber::EFFECTS_3_DEPTH, u7(64));
    state.reset_all_controllers();
    assert_eq!(state.reverb_send(), value);
    assert_eq!(state.chorus_send(), ControlValue::CENTER);
    // The reset tells the numbers it names, which the chase writes too.
    let mut sends = chased(&state);
    sends.retain(|message| {
        matches!(message, ChannelVoice::ControlChange { controller, .. }
            if [91, 93].contains(&controller.get()))
    });
    assert_eq!(
        sends,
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

/// Returning one controller to its default gives it the value a channel starts with, an MSB
/// with its LSB and as a pair again, and leaves every other. An LSB goes only with its MSB.
#[test]
fn any_controller_returns_to_its_default_alone() {
    let initial = ChannelSettings::DEFAULT;
    let mut chased = state();
    for controller in with_value() {
        chased.set_controller(controller, ControlValue::new(0x9234_5678));
    }
    for controller in with_value() {
        let number = controller.get();
        // An LSB alone changes nothing.
        let mut settings = chased;
        settings.reset_controller(controller, &initial);
        for other in with_value() {
            let goes = !(32..64).contains(&number)
                && (other == controller || Some(other) == controller.lsb());
            let expected = if goes {
                state().controller(other)
            } else {
                chased.controller(other)
            };
            assert_eq!(
                settings.controller(other),
                expected,
                "CC {} after CC {number}",
                other.get()
            );
        }
    }
    let mut settings = state();
    settings.set_controller(ControllerNumber::CHANNEL_VOLUME, ControlValue::MAX);
    settings.reset_controller(ControllerNumber::CHANNEL_VOLUME, &initial);
    assert_eq!(settings, state());
}

/// The state keeps the Assignable Controllers of bank 120, indexes 0 to 99, each at all 32
/// bits; a Relative one adds to it. No other address is kept.
#[test]
fn the_state_keeps_the_assignable_controllers_of_bank_120() {
    let nrpn = |bank, index| Nrpn::new(u7(bank), u7(index));
    let mut settings = state();
    for index in 0..100 {
        assert_eq!(
            settings.assignable(nrpn(120, index)),
            Some(ControlValue::CENTER)
        );
    }
    settings.set_assignable(nrpn(120, 99), ControlValue::new(7));
    assert_eq!(
        settings.assignable(nrpn(120, 99)),
        Some(ControlValue::new(7))
    );
    assert_eq!(
        settings.assignable(nrpn(120, 98)),
        Some(ControlValue::CENTER)
    );
    assert_eq!(
        settings.relative_assignable(nrpn(120, 99), -100),
        Some(ControlValue::MIN)
    );
    assert_eq!(
        settings.relative_assignable(nrpn(120, 99), 3),
        Some(ControlValue::new(10))
    );
    let before = settings;
    for other in [nrpn(119, 8), nrpn(120, 100), nrpn(120, 127)] {
        settings.set_assignable(other, ControlValue::MAX);
        assert_eq!(settings.assignable(other), None);
        assert_eq!(settings.relative_assignable(other, 1), None);
    }
    assert_eq!(settings, before);
}

/// SoundFont 2.04 section 9.2: Reset All Controllers is the MIDI specification's, and RP-015
/// does not reset the values of non-registered parameters.
///
/// Spec: sf2/9.2#reset-all-controllers
#[test]
fn reset_all_controllers_keeps_the_generators() {
    let nrpn = Nrpn::new(u7(120), u7(8));
    let mut settings = state();
    settings.set_assignable(nrpn, ControlValue::MAX);
    settings.reset_all_controllers();
    assert_eq!(settings.assignable(nrpn), Some(ControlValue::MAX));
}

/// SP-MIDI section 2.3.2: a player that chases sends only the last message of each type and
/// channel.
///
/// Spec: spmidi-1.0b/2.3.2#3
#[test]
fn a_chase_sends_only_the_last_value_of_each_controller() {
    let mut settings = state();
    let (volume, expression) = (number(7), number(11));
    for raw in [1 << 30, 3 << 30] {
        settings.set_controller(volume, ControlValue::new(raw));
        settings.set_controller(expression, ControlValue::new(raw + 1));
    }
    assert_eq!(
        chased(&settings),
        [
            ChannelVoice::control_change(volume, ControlValue::new(3 << 30)),
            ChannelVoice::control_change(expression, ControlValue::new((3 << 30) + 1)),
        ]
    );
}

/// What a message of MIDI 2.0 said of Channel Pressure and Pitch Bend is read back to the last
/// bit (M2-104 sections 7.4.10 and 7.4.11: 32 bits each, the bend's centre 0x8000_0000).
#[test]
fn pressure_and_bend_are_read_back_as_their_messages() {
    for word in [
        0,
        1,
        0x0200_0000,
        0x7FFF_FFFF,
        0x8000_0000,
        0x8000_0001,
        u32::MAX,
    ] {
        let mut settings = state();
        let pressure = ControlValue::new(word);
        let bend = BendValue::new(word);
        play(&mut settings, ChannelVoice::ChannelPressure(pressure));
        play(&mut settings, ChannelVoice::PitchBend(bend));
        assert_eq!(settings.pressure_value(), pressure, "{word:#x}");
        assert_eq!(settings.pitch_bend_value(), bend, "{word:#x}");
    }
}
