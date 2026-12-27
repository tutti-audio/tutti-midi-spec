//! What a channel is told: its controllers, pressure, bend and registered parameters.

use tutti_midi_receiver::{ChannelItem, ChannelSettings, DataController};
use tutti_midi1::control_change::ChannelState as ResetState;
use tutti_midi1::parameter_number::{DataEntry, Nrpn};
use tutti_units::Normalized;

use super::*;

/// M2-104 section 7.4.11: the bend is a channel's 32 bits, and full travel spans the
/// sensitivity, here 2 semitones.
///
/// Spec: m2-104/rx/pitch-bend, m1/p.19#5, m2-121/6.1.5#1
#[test]
fn a_bend_is_the_channels_and_spans_its_sensitivity() {
    let mut rig = Rig::new(POLY);
    assert_eq!(channel_pitches(&rig.send(3, bend(u32::MAX))), [(3, 2.0)]);
    assert_eq!(channel_pitches(&rig.send(3, bend(0))), [(3, -2.0)]);
    assert_eq!(channel_pitches(&rig.send(3, bend(1 << 31))), [(3, 0.0)]);
    // All 32 bits: one step above the centre is a step, not nothing.
    let one = channel_pitches(&rig.send(3, bend((1 << 31) + 1)));
    assert!(one[0].1 > 0.0, "{one:?}");
}

/// M2-104 section 7.4.7.1: RPN 00/00 sets the range, and the pitch moves with it.
/// Spec: dls-2.2/1.8.8#1
#[test]
fn rpn_0_changes_the_range_and_the_pitch_with_it() {
    let mut rig = Rig::new(POLY);
    rig.send(0, bend(u32::MAX));
    let events = rig.send(0, registered(0, 12 << 25));
    assert_eq!(channel_pitches(&events), [(0, 12.0)]);
    assert_eq!(channel_pitches(&rig.send(1, bend(u32::MAX))), [(1, 2.0)]);
}

/// M2-104 section 7.4.7.1: semitones in the top 7 bits, cents in the next 7, and the 18 low
/// bits unused; cents 64 is 0.64, not 0.5.
/// Spec: m2-115/4#1
#[test]
fn rpn0_cents_are_hundredths_of_a_semitone() {
    for (semitones, cents, low, expected) in [
        (12, 50, 0, 12.5f64),
        (12, 64, 0, 12.64),
        (2, 0, 0, 2.0),
        (0, 99, 0x3_FFFF, 0.99),
    ] {
        let mut rig = Rig::new(POLY);
        rig.send(1, registered(0, semitones << 25 | cents << 18 | low));
        let up = channel_pitches(&rig.send(1, bend(u32::MAX)));
        assert!((up[0].1 - expected).abs() < 1e-12, "{up:?} {expected}");
        assert_eq!(rig.channel_pitch(1), up[0].1);
    }
}

/// M2-104 section 7.4.8: a Relative Registered Controller adds its delta to the value the
/// parameter has.
#[test]
fn a_relative_registered_controller_adds_to_the_stored_value() {
    let mut rig = Rig::new(POLY);
    rig.send(1, relative(0, 3 << 25));
    assert_eq!(channel_pitches(&rig.send(1, bend(u32::MAX))), [(1, 5.0)]);
    let events = rig.send(1, relative(0, -(1 << 25)));
    assert_eq!(channel_pitches(&events), [(1, 4.0)]);
    assert_eq!(channel_pitches(&rig.send(2, bend(u32::MAX))), [(2, 2.0)]);
}

/// The specification is silent at the ends of the range; the sum saturates.
#[test]
fn a_relative_delta_saturates_at_the_ends_of_the_word() {
    let mut rig = Rig::new(POLY);
    let coarse = |rig: &Rig| {
        rig.receiver
            .channel(channel(0))
            .registered_data(Rpn::CHANNEL_COARSE_TUNING)
    };
    rig.send(0, relative(2, i32::MAX));
    rig.send(0, relative(2, i32::MAX));
    assert_eq!(coarse(&rig), Some(DataEntry::new(U7::MAX, U7::MIN)));
    for _ in 0..3 {
        rig.send(0, relative(2, i32::MIN));
    }
    assert_eq!(coarse(&rig), Some(DataEntry::new(U7::MIN, U7::MIN)));
}

/// A parameter the channel keeps no value of has nothing to add to, and no assignable one
/// has a value here.
#[test]
fn a_relative_controller_with_nothing_to_change_is_ignored() {
    let mut rig = Rig::new(POLY);
    assert_eq!(rig.send(0, relative(9, 1 << 25)), []);
    let nrpn = ChannelVoice::RelativeAssignableController {
        controller: Nrpn::new(U7::MIN, U7::MIN),
        data: 1 << 25,
    };
    assert_eq!(rig.send(0, nrpn), []);
}

/// RP-015: Reset All Controllers centres Pitch Bend and leaves the sensitivity.
#[test]
fn reset_all_controllers_centres_pitch_bend_and_keeps_its_sensitivity() {
    let mut rig = Rig::new(POLY);
    rig.send(0, registered(0, 12 << 25));
    rig.send(0, bend(u32::MAX));
    let events = rig.send(0, control_change(121, 0));
    assert_eq!(channel_pitches(&events), [(0, 0.0)]);
    assert_eq!(channel_pitches(&rig.send(0, bend(u32::MAX))), [(0, 12.0)]);
}

/// A channel's Pitch Bend and sensitivity are its own.
#[test]
fn a_bend_and_its_range_move_only_their_own_channel() {
    let mut rig = Rig::new(POLY);
    rig.send(0, bend(u32::MAX));
    let events = rig.send(2, bend(0x4000_0000));
    assert_eq!(channel_pitches(&events), [(2, -1.0)]);
    let events = rig.send(0, registered(0, 12 << 25));
    assert_eq!(channel_pitches(&events), [(0, 12.0)]);
    // Channel 1 was never bent, so its reset moves nothing.
    let events = rig.send(1, control_change(121, 0));
    assert_eq!(channel_pitches(&events), []);
    assert_eq!(rig.channel_pitch(2), -1.0);
}

/// `forget_notes` ends the notes and keeps what the channels were told; `reset` returns that
/// too.
#[test]
fn forgetting_the_notes_keeps_the_bends_and_reset_forgets_them() {
    let mut rig = Rig::new(POLY);
    rig.send(2, registered(0, 12 << 25));
    rig.send(2, bend(u32::MAX));
    rig.send(2, note_on(60));
    rig.receiver.forget_notes();
    assert_eq!(rig.channel_pitch(2), 12.0);
    assert_eq!(rig.receiver.channel_notes().sounding_notes().count(), 0);
    assert_eq!(rig.pitch(1), None);
    rig.receiver.reset();
    assert_eq!(rig.channel_pitch(2), 0.0);
    assert_eq!(channel_pitches(&rig.send(2, bend(u32::MAX))), [(2, 2.0)]);
}

/// RPN 00/01 and 00/02 are Channel Fine and Coarse Tuning (RP-022), and a bend adds to them.
/// Spec: gm2/rx/channel-tuning
#[test]
fn channel_tuning_retunes_the_channel() {
    let mut rig = Rig::new(POLY);
    let events = rig.send(2, registered(2, 65 << 25));
    assert_eq!(channel_pitches(&events), [(2, 1.0)]);
    // Half way between the centre and the top, 50 cents up.
    let events = rig.send(2, registered(1, 0x3000 << 18));
    assert_eq!(channel_pitches(&events), [(2, 1.5)]);
    let events = rig.send(2, bend(u32::MAX));
    assert_eq!(channel_pitches(&events), [(2, 3.5)]);
    assert_eq!(rig.channel_pitch(3), 0.0);
    // The tuning alone, without the bend.
    let copied = rig.receiver.channel(channel(2));
    assert_eq!(copied.channel_tuning().get(), 1.5);
    assert_eq!(copied.pitch().get(), 3.5);
}

/// M2-104 section 7.4.7.1: Coarse Tuning carries its semitones in the top 7 bits and ignores
/// the 25 below.
///
/// Spec: m2-104/7.4.7.1#2
#[test]
fn coarse_tuning_ignores_the_low_25_bits() {
    for below in [0, 1, 0x01FF_FFFF] {
        let mut rig = Rig::new(POLY);
        let events = rig.send(2, registered(2, 65 << 25 | below));
        assert_eq!(channel_pitches(&events), [(2, 1.0)], "{below:#x}");
    }
}

/// RP-015: Expression goes to 127, Modulation to 0, the pedals and pressure to 0; volume, pan
/// and the registered parameters are not reset; and it is the channel's own.
#[test]
fn reset_all_controllers_follows_rp_015_on_its_channel() {
    let mut rig = Rig::new(POLY);
    for on in [0, 1] {
        for (controller, value) in [(1, 100), (7, 50), (10, 20), (11, 30), (65, 127)] {
            rig.send(on, control_change(controller, value));
        }
        rig.send(on, ChannelVoice::ChannelPressure(ControlValue::MAX));
        rig.send(on, registered(5, 1 << 25));
        rig.send(on, registered(2, 66 << 25));
    }
    rig.send(0, control_change(121, 0));
    // A reset value is the 14 bits of an MSB; a value sent is its 32-bit word.
    let reset_to = |msb: u8| Normalized::clamped(f64::from(msb) * 128.0 / 16383.0);
    let sent = |msb: u8| Normalized::clamped(f64::from(u32::from(msb) << 25) / f64::from(u32::MAX));
    let state = rig.receiver.channel(channel(0));
    assert_eq!(state.expression(), reset_to(127));
    assert_eq!(state.modulation(), Normalized::MIN);
    assert_eq!(state.pressure(), Normalized::MIN);
    assert_eq!(state.volume(), sent(50));
    assert_eq!(state.modulation_depth_range(), Cents::new(100.0));
    assert_eq!(rig.channel_pitch(0), 2.0);
    assert!(!rig.receiver.channel_notes().is_portamento_on(channel(0)));
    let other = rig.receiver.channel(channel(1));
    assert_eq!(other.modulation(), sent(100));
    assert_eq!(other.expression(), sent(30));
    assert_eq!(other.pressure(), Normalized::MAX);
    assert!(rig.receiver.channel_notes().is_portamento_on(channel(1)));
}

/// RP-015: every state of the Reset All Controllers list returns to a fresh channel's, the
/// pedals go up, and Volume and Pan, which the list leaves out, stay.
#[test]
fn reset_all_controllers_returns_every_listed_state_and_keeps_the_rest() {
    let mut rig = Rig::new(POLY);
    let mut untouched = Rig::new(POLY);
    for rig in [&mut rig, &mut untouched] {
        rig.send(0, control_change(7, 90));
        rig.send(0, control_change(10, 30));
    }
    let fresh = *Rig::new(POLY).receiver.channel(channel(0));
    for state in ResetState::RESET_ALL_CONTROLLERS {
        let disturbed = match state {
            ResetState::Controller(controller) if controller == ControllerNumber::EXPRESSION => {
                ChannelVoice::control_change(controller, ControlValue::new(0x4000_0000))
            }
            ResetState::Controller(controller) => {
                ChannelVoice::control_change(controller, ControlValue::new(0xC000_0000))
            }
            ResetState::ChannelPressure => ChannelVoice::ChannelPressure(ControlValue::MAX),
            ResetState::PitchBend => bend(u32::MAX),
            other => panic!("{other:?} is not in the list"),
        };
        rig.send(0, disturbed);
    }
    rig.send(0, note_on(60));
    assert_eq!(rig.send(0, note_off(60)), [], "a pedal keeps it");
    assert_ne!(*rig.receiver.channel(channel(0)), fresh);
    let events = rig.send(0, control_change(121, 0));
    assert!(
        events.contains(&release(1)),
        "the pedal went up: {events:?}"
    );
    // The reset tells the numbers of its list, at the values they started with, and its own.
    let mut expected = *untouched.receiver.channel(channel(0));
    expected.set_controller(ControllerNumber::RESET_ALL_CONTROLLERS, ControlValue::MIN);
    for state in ResetState::RESET_ALL_CONTROLLERS {
        if let ResetState::Controller(controller) = state {
            expected.set_controller(controller, fresh.controller(controller));
        }
    }
    assert_eq!(*rig.receiver.channel(channel(0)), expected);
    let notes = rig.receiver.channel_notes();
    assert!(!notes.is_damper_down(channel(0)));
    assert!(!notes.is_sostenuto_down(channel(0)));
    assert!(!notes.is_portamento_on(channel(0)));
}

/// M2-104 section 7.4.6: a MIDI 2.0 Control Change has a 32-bit value, and the channel keeps
/// all of it, so full scale reads 1.
#[test]
fn a_midi2_controller_reaches_the_channel_state_at_full_resolution() {
    let mut rig = Rig::new(POLY);
    for controller in [
        ControllerNumber::MODULATION_WHEEL,
        ControllerNumber::CHANNEL_VOLUME,
        ControllerNumber::EXPRESSION,
    ] {
        rig.send(
            0,
            ChannelVoice::control_change(controller, ControlValue::MAX),
        );
    }
    let state = rig.receiver.channel(channel(0));
    assert_eq!(
        (state.modulation(), state.volume(), state.expression()),
        (Normalized::MAX, Normalized::MAX, Normalized::MAX)
    );
}

/// M2-104 section 7.4.10: Channel Pressure is the channel's own, at 32 bits.
///
/// Spec: m2-104/rx/channel-pressure
#[test]
fn channel_pressure_is_per_channel() {
    let mut rig = Rig::new(POLY);
    rig.send(3, ChannelVoice::ChannelPressure(ControlValue::new(1 << 31)));
    assert_eq!(
        rig.receiver.channel(channel(3)).pressure().get(),
        f64::from(1_u32 << 31) / f64::from(u32::MAX)
    );
    assert_eq!(rig.receiver.channel(channel(0)).pressure(), Normalized::MIN);
}

/// SplitMix64 from a fixed seed.
/// Random bends, ranges and resets against a model of each channel's Pitch Bend and sensitivity:
/// every message moves its own channel's pitch to the model's figure.
#[test]
fn random_bend_streams_match_the_model() {
    for stream in 0..200u64 {
        let mut random = SplitMix64(0xA5A5_1234_5678_9ABC ^ (stream + 1));
        let mut rig = Rig::new(POLY);
        let mut pitch_bend = [0.0f64; 16];
        let mut range = [2.0f64; 16];
        for _ in 0..40 {
            let on = random.below(16) as u8;
            let i = usize::from(on);
            let before = (pitch_bend[i], range[i]);
            let events = match random.below(4) {
                0 | 1 => {
                    let raw = random.below(1 << 32) as u32;
                    pitch_bend[i] = (f64::from(raw) - 2_147_483_648.0) / 2_147_483_648.0;
                    rig.send(on, bend(raw))
                }
                2 => {
                    let semitones = random.below(24) as u32;
                    range[i] = f64::from(semitones);
                    rig.send(on, registered(0, semitones << 25))
                }
                _ => {
                    pitch_bend[i] = 0.0;
                    rig.send(on, control_change(121, 0))
                }
            };
            let moved = channel_pitches(&events);
            // A report says that the value changed: none where the bend and the range are as
            // they were, and at most one otherwise.
            let most = usize::from((pitch_bend[i], range[i]) != before);
            assert!(moved.len() <= most, "stream {stream}: {events:?}");
            let expected = pitch_bend[i] * range[i];
            assert!((rig.channel_pitch(on) - expected).abs() < 1e-3);
            if (expected - before.0 * before.1).abs() >= 1e-3 {
                assert_eq!(moved.len(), 1, "stream {stream}: {events:?}");
            }
            let Some(&(channel, pitch)) = moved.first() else {
                continue;
            };
            assert_eq!(channel, on);
            assert!(
                (pitch - expected).abs() < 1e-3,
                "stream {stream}: channel {on} at {pitch}, the model says {expected}",
            );
        }
    }
}

/// A layer returns a channel to a status of its own: its controllers, the notes left as they
/// are.
#[test]
fn a_channel_is_reset_to_the_initial_values_given() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    receiver.receive(channel(0), note_on(60), 1, |_| None);
    let volume = control_change(7, 3);
    receiver.receive(channel(0), volume, 2, |_| None);
    receiver.receive(channel(1), volume, 3, |_| None);
    let given = ChannelSettings::DEFAULT.with_pitch_bend_sensitivity(Semitones::new(12.0));
    receiver.set_start(channel(0), &given);
    receiver.reset_channel(channel(0));
    assert_eq!(*receiver.channel(channel(0)), given);
    assert_ne!(*receiver.channel(channel(1)), INITIAL);
    assert_eq!(receiver.pitch(1), Some(Semitones::new(60.0)));
}

/// CA-022: what a controller routed to Pitch Control adds moves the channel's sounding notes
/// with its bend and tunings, until it is given anew or the receiver is reset.
#[test]
fn a_pitch_control_is_part_of_the_channels_pitch() {
    let mut rig = Rig::new(POLY);
    rig.send(0, note_on(60));
    let moved = {
        rig.receiver
            .set_pitch_control(channel(0), Semitones::new(-3.0));
        rig.receiver.events()
    };
    assert_eq!(
        moved,
        [Event::ChannelPitch {
            channel: channel(0),
            channel_tuning: Semitones::new(-3.0),
            channel_bend: Semitones::new(0.0),
        }]
    );
    assert_eq!(rig.receiver.pitch(1), Some(Semitones::new(57.0)));
    rig.send(0, bend(u32::MAX));
    assert_eq!(rig.receiver.pitch(1), Some(Semitones::new(59.0)));
    assert_eq!(rig.receiver.channel_pitch(channel(1)), Semitones::new(0.0));
    rig.receiver.reset();
    assert_eq!(rig.receiver.pitch_control(channel(0)), Semitones::new(0.0));
}

/// Returning a channel's controllers is Reset All Controllers without the pedals: the bend goes
/// and the damper stays down, so a released key goes on sounding.
#[test]
fn resetting_the_controllers_alone_leaves_the_pedals() {
    let mut rig = Rig::new(POLY);
    rig.send(1, control_change(64, 127));
    rig.send(1, note_on(60));
    rig.send(1, bend(u32::MAX));
    let events = {
        rig.receiver.reset_controllers(channel(1));
        rig.receiver.events()
    };
    assert_eq!(channel_pitches(&events), [(1, 0.0)]);
    assert!(rig.receiver.channel_notes().is_damper_down(channel(1)));
    assert_eq!(rig.send(1, note_off(60)), []);
}

/// Clearing a channel stops its notes, forgets the per-note values of its numbers and lifts its
/// pedals. Its settings stay: returning them is [`Receiver::reset_channel`]'s.
#[test]
fn a_cleared_channel_forgets_its_notes_and_per_note_values_and_keeps_its_settings() {
    let mut rig = Rig::new(POLY);
    rig.send(1, control_change(64, 127));
    rig.send(1, control_change(7, 10));
    rig.send(
        1,
        ChannelVoice::PerNotePitchBend {
            note: key(60),
            value: BendValue::MAX,
        },
    );
    rig.send(1, note_on(60));
    let events = {
        rig.receiver.clear_channel(channel(1));
        rig.receiver.events()
    };
    assert!(
        events.contains(&Event::Note(midi1::Event::Stop(1))),
        "{events:?}"
    );
    assert_ne!(rig.receiver.channel(channel(1)).volume(), INITIAL.volume());
    assert!(!rig.receiver.channel_notes().is_damper_down(channel(1)));
    rig.send(1, note_on(60));
    assert_eq!(rig.pitch(2), Some(60.0));
}

/// A MIDI 1.0 parameter selection is the channel's until another one.
#[test]
fn the_selected_registered_parameter_is_the_channels() {
    let mut rig = Rig::new(POLY);
    for (controller, value) in [(101, 0), (100, 0)] {
        let message = tutti_midi1::channel_voice::Message::ControlChange {
            controller: ControllerNumber::new(controller).unwrap(),
            value: U7::new(value).unwrap(),
        };
        rig.receiver.translate(channel(3), message);
    }
    assert_eq!(
        rig.receiver.selected_registered(channel(3)),
        Some(Rpn::PITCH_BEND_SENSITIVITY)
    );
    assert_eq!(rig.receiver.selected_registered(channel(4)), None);
}

/// Returning one controller to its default lifts a damper, releasing its notes, and gives a
/// continuous controller the value a Channel starts with, leaving the others. Portamento
/// Control and a Channel Mode message have no default.
#[test]
fn one_controller_returns_to_its_default() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    let on = channel(0);
    let none = |_, _| Semitones::new(0.0);
    let _ = receiver.receive(on, control_change(64, 127), 1, |_| None);
    let _ = receiver.receive(on, control_change(7, 3), 1, |_| None);
    let _ = receiver.receive(on, control_change(10, 3), 1, |_| None);
    let _ = receiver.receive(on, note_on(60), 1, |_| None);
    let _ = receiver.receive(on, note_off(60), 2, |_| None);
    let item = |controller| ChannelItem::Controller(DataController::new(controller).unwrap());
    let lifted = {
        receiver.return_item(on, item(ControllerNumber::DAMPER_PEDAL), none);
        receiver.events()
    };
    assert!(
        matches!(
            lifted[..],
            [Event::Note(midi1::Event::Release { id: 1, .. })]
        ),
        "{lifted:?}"
    );
    let pan = receiver.channel(on).pan_steps();
    receiver.return_item(on, item(ControllerNumber::CHANNEL_VOLUME), none);
    let fresh = INITIAL;
    assert_eq!(receiver.channel(on).volume(), fresh.volume());
    assert_eq!(receiver.channel(on).pan_steps(), pan);
    assert_ne!(pan, fresh.pan_steps());
}

/// Reset All Controllers lifts the pedals and returns their values (RP-015). Returning the
/// controllers alone, for a channel whose pedals another lifts, leaves both.
#[test]
fn returning_the_controllers_alone_keeps_the_pedals_values() {
    let value = |rig: &Rig, number| {
        rig.receiver
            .channel(channel(1))
            .controller(ControllerNumber::new(number).unwrap())
            .to_u7()
            .get()
    };
    let mut rig = Rig::new(POLY);
    rig.send(1, control_change(64, 127));
    rig.send(1, control_change(1, 50));
    rig.receiver.reset_controllers(channel(1));
    assert_eq!((value(&rig, 64), value(&rig, 1)), (127, 0));
    assert!(rig.receiver.channel_notes().is_damper_down(channel(1)));
    rig.send(1, control_change(121, 0));
    assert_eq!(value(&rig, 64), 0);
    assert!(!rig.receiver.channel_notes().is_damper_down(channel(1)));
}

/// A channel is given what another was told apart from its notes: its controllers, parameters,
/// bend and pedals. The pedals it is given sustain its notes, one that lifts releases what it
/// alone had down, and its notes are not given.
#[test]
fn a_copied_channel_is_sent_what_the_other_was() {
    let mut rig = Rig::new(POLY);
    for message in [
        control_change(7, 30),
        control_change(64, 127),
        control_change(67, 127),
        bend(u32::MAX),
        registered(0, 12 << 25),
    ] {
        rig.send(0, message);
    }
    let struck = rig.next;
    rig.send(1, note_on(60));
    let copy = |receiver: &mut Receiver<u32>, from, to| {
        receiver.copy_channel(channel(from), channel(to), |_, _| Semitones::new(0.0));
        receiver.events()
    };
    let events = copy(&mut rig.receiver, 0, 1);
    assert_eq!(channel_pitches(&events), [(1, 12.0)]);
    let notes = rig.receiver.channel_notes();
    assert!(notes.is_damper_down(channel(1)) && notes.is_soft_down(channel(1)));
    assert_eq!(
        rig.receiver.channel(channel(1)),
        rig.receiver.channel(channel(0))
    );
    assert_eq!(notes.sounding_notes().count(), 1);
    assert_eq!(rig.send(1, note_off(60)), []);
    let events = copy(&mut rig.receiver, 2, 1);
    assert_eq!(events.first(), Some(&release(struck)), "{events:?}");
    assert!(!rig.receiver.channel_notes().is_damper_down(channel(1)));
}

/// M2-104 section 7.4.9: a Program Change with Bank Valid selects the bank and the program.
///
/// Spec: m2-104/rx/program-change-bank
#[test]
fn a_program_change_with_a_bank_selects_both() {
    let mut rig = Rig::new(POLY);
    let bank = tutti_ump::midi2::Bank {
        msb: U7::new(8).unwrap(),
        lsb: U7::new(3).unwrap(),
    };
    let program = U7::new(9).unwrap();
    let message = ChannelVoice::ProgramChange {
        program,
        bank: Some(bank),
    };
    rig.send(0, message);
    let wanted = tutti_midi_receiver::Program {
        bank: Some(bank),
        number: program,
    };
    assert_eq!(rig.receiver.channel(channel(0)).program(), Some(wanted));
}

/// CC 88, 96 and 97 are taken up by translation, and what last arrived under each is read with
/// [`ChannelSettings::last_received`], with a parameter selected and without one.
#[test]
fn what_translation_takes_up_is_still_told_to_the_channel() {
    let mut rig = Rig::new(POLY);
    let change = |controller, value: u8| tutti_midi1::channel_voice::Message::ControlChange {
        controller,
        value: U7::new(value).unwrap(),
    };
    let told = |rig: &Rig, on, controller| {
        let settings = rig.receiver.channel(channel(on));
        settings.last_received(controller).map(ControlValue::to_u7)
    };
    for controller in [ControllerNumber::RPN_MSB, ControllerNumber::RPN_LSB] {
        rig.receiver.translate(channel(3), change(controller, 0));
    }
    for (number, value) in [
        (ControllerNumber::HIGH_RESOLUTION_VELOCITY_PREFIX, 5),
        (ControllerNumber::DATA_INCREMENT, 6),
        (ControllerNumber::DATA_DECREMENT, 7),
    ] {
        for on in [3, 4] {
            assert_eq!(told(&rig, on, number), None, "CC {number:?} on {on}");
            rig.receiver.translate(channel(on), change(number, value));
            assert_eq!(
                told(&rig, on, number),
                U7::new(value),
                "CC {number:?} on {on}"
            );
        }
    }
}
