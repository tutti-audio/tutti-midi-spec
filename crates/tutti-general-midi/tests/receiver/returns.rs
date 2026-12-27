//! What takes a receiver back to an earlier position: a paced chase of it against what the
//! receiver was told. Each is checked against a fresh receiver, over seeded streams in either
//! Protocol.

use core::ops::ControlFlow;

use tutti_general_midi::receiver::{ChaseCursor, Checkpoint};
use tutti_midi1::parameter_number::Nrpn;
use tutti_ump::stream::Protocol;
use tutti_ump::{Ump, soundfont_nrpn};
use tutti_universal_sysex::controller_destination_setting::Ranges;

use super::checkpoint::{apply, end_notes};
use super::protocol::{SEEDS, chase, feed, history, small, tunings};
use super::*;

/// The packets `position` writes to a target that was told what `told` has, back to the start
/// when `to_start`.
pub(super) fn paced(
    position: &Receiver<u32>,
    told: &mut Checkpoint,
    protocol: Protocol,
    to_start: bool,
) -> Vec<Ump> {
    let mut cursor = ChaseCursor::new(protocol);
    let mut packets = Vec::new();
    let emit = |ump| {
        packets.push(ump);
        ControlFlow::Continue(())
    };
    let done = if to_start {
        position.chase_to_start_paced(told, &mut cursor, emit)
    } else {
        position.chase_paced(told, &mut cursor, emit)
    };
    assert_eq!(done, Ok(ControlFlow::Continue(())));
    packets
}

/// What acts of each Channel, the effects, the Master settings and the tunings: all a receiver keeps that a chase can set, but for
/// Control Change 3, which has no work whatever routes it, and a routed
/// controller's own value, with its low part, which nothing hears and no chase writes.
pub(super) fn acting(receiver: &Receiver<u32>, keyed: bool) -> Vec<String> {
    let mut acts = vec![format!(
        "{:?} {:?} {:?}",
        receiver.reverb(),
        receiver.chorus(),
        receiver.universal_receiver().master()
    )];
    acts.extend(tunings(receiver));
    for on in MidiChannel::all() {
        let keys: Vec<_> = (0..if keyed { 128 } else { 0 })
            .map(|number| receiver.key_controls(on, key(number)))
            .collect();
        let voice = receiver.universal_receiver().channel_voice_receiver();
        let state = voice.channel(on);
        let notes = voice.channel_notes();
        let routing = receiver.universal_receiver().controller_destinations(on);
        let routed = routing
            .control_change
            .map(|routed| (routed.controller.get(), routed.ranges))
            // A route of nothing on a number with no work, which a chase makes to undo a route.
            .filter(|&(controller, ranges)| {
                let undefined = matches!(controller, 3 | 9 | 14 | 15 | 20..=31 | 85..=87 | 89 | 90);
                !(undefined && ranges == Ranges::default())
            });
        let controllers: Vec<_> = (0..128)
            // The others are events, or have no work: no chase tells them.
            .filter(|number| !matches!(number, 3 | 6 | 38 | 84 | 88 | 96..=101))
            .filter(|&number| {
                routed.is_none_or(|(routed, _)| {
                    number != routed && !(routed < 32 && number == routed + 32)
                })
            })
            .map(|number| {
                state
                    .controller(ControllerNumber::new(number).unwrap())
                    .to_u7()
            })
            .collect();
        acts.push(format!(
            "{:?} {controllers:?} {keys:?} {:?}",
            (
                receiver.role(on),
                receiver.program(on),
                notes.mode(on),
                notes.is_damper_down(on),
                notes.is_sostenuto_down(on),
                notes.is_soft_down(on),
                notes.is_hold_2_down(on),
                notes.is_legato_on(on),
                notes.is_portamento_on(on),
            ),
            (
                routing.channel_pressure,
                routed,
                state.pitch(),
                (8..11)
                    .map(|index| state.assignable(Nrpn::new(soundfont_nrpn::BANK, u7(index))))
                    .collect::<Vec<_>>(),
                state.pressure(),
                state.modulation_depth_range(),
            ),
        ));
    }
    acts
}

/// A receiver that read a whole stream, sent back to a position of it: given the paced chase of
/// the position from what it was told, it acts as a fresh receiver given the position's chase,
/// and there is nothing left to write. Sent back to the start, it acts as a new one.
fn a_paced_chase_takes_a_receiver_back(midi1: bool) {
    let protocol = if midi1 {
        Protocol::Midi1
    } else {
        Protocol::Midi2
    };
    let level_one = only(GeneralMidi::Level1);
    for config in [
        config(),
        own_mode(true),
        two_rhythm_channels(false),
        own_start(),
        level_one,
    ]
    .map(small)
    {
        for seed in 0..SEEDS {
            let steps = history(seed, midi1);
            for split in (0..steps.len()).step_by(61) {
                let case = || format!("MIDI 1.0 {midi1}, seed {seed}, at {split}, {config:?}");
                let mut position = Receiver::new(Group::MIN, config);
                for (id, step) in (0..).zip(&steps[..split]) {
                    apply(&mut position, step, id);
                }
                // Gone back from the end, or from nearer by, where less has been reset since.
                let from = if split % 2 == 0 {
                    steps.len()
                } else {
                    (split + 40).min(steps.len())
                };
                let mut downstream = Receiver::new(Group::MIN, config);
                for (id, step) in (0..).zip(&steps[..from]) {
                    apply(&mut downstream, step, id);
                }
                end_notes(&mut downstream, u32::try_from(steps.len()).unwrap());
                let mut told = downstream.checkpoint();
                let packets = paced(&position, &mut told, protocol, false);
                feed(&mut downstream, &packets, midi1);
                let mut chased = Receiver::new(Group::MIN, config);
                feed(&mut chased, &chase(&position), midi1);
                // No message takes an absolute key value back while the program stays (CA-023).
                // A device in a mode of its own is a universal receiver, and one of Level 1
                // has one Drum Set to change to.
                let level_2 = matches!(config.modes, Modes::GeneralMidi(GeneralMidi::Level2(_)))
                    || matches!(config.modes, Modes::OwnAndGeneralMidi(..));
                let own = matches!(config.modes, Modes::OwnAndGeneralMidi(..));
                let keyed = level_2 && (!own || position.status() != Status::Initialized);
                assert_eq!(
                    acting(&downstream, keyed),
                    acting(&chased, keyed),
                    "{}",
                    case()
                );
                let again = paced(&position, &mut told, protocol, false);
                assert_eq!(again, [], "{}", case());
                // And to the start, where nothing is told: a device in a mode of its own goes
                // back to that mode, so its key values stay for the same reason, as they do
                // at Level 1.
                let keyed = level_2 && !own;
                let back = paced(&position, &mut told, protocol, true);
                feed(&mut downstream, &back, midi1);
                let fresh = Receiver::new(Group::MIN, config);
                assert_eq!(
                    acting(&downstream, keyed),
                    acting(&fresh, keyed),
                    "{}",
                    case()
                );
            }
        }
    }
}

#[test]
fn a_paced_chase_takes_a_receiver_back_in_midi2() {
    a_paced_chase_takes_a_receiver_back(false);
}

#[test]
fn a_paced_chase_takes_a_receiver_back_in_midi1() {
    a_paced_chase_takes_a_receiver_back(true);
}

/// Reads a MIDI 1.0 message of channel `on`, as a stream's reader does.
pub(super) fn told_midi1(
    receiver: &mut Receiver<u32>,
    on: u8,
    message: tutti_midi1::channel_voice::Message,
) {
    let message = tutti_ump::Message::midi1(channel(on), message);
    feed(receiver, &[message.into()], true);
}

/// A device in a mode of its own goes into General MIDI and is sent back to the start: the
/// start is the one it had then, so it acts as a new receiver does, its Rhythm Channel's
/// program the own mode's too.
#[test]
fn a_return_after_general_midi_on_goes_to_the_devices_own_mode() {
    for protocol in [Protocol::Midi2, Protocol::Midi1] {
        let config = own_mode(false);
        let fresh = Receiver::new(Group::MIN, config);
        let mut receiver = Receiver::new(Group::MIN, config);
        let mut told = Checkpoint::new(config);
        let mut rig = Rig::new(config);
        rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
        for (on, message) in [
            (0, control_change(7, 3)),
            (0, program_change(40, Some(SOUND_SET_BANK))),
            (9, program_change(16, Some(PERCUSSION_BANK))),
            (1, registered(Rpn::PITCH_BEND_SENSITIVITY, 24 << 25)),
        ] {
            rig.send(on, message);
        }
        let _ = paced(&rig.receiver, &mut told, protocol, false);
        std::mem::swap(&mut receiver, &mut rig.receiver);
        let back = paced(&receiver, &mut told, protocol, true);
        feed(&mut receiver, &back, protocol == Protocol::Midi1);
        assert_eq!(receiver.status(), Status::Initialized, "{protocol:?}");
        assert_eq!(
            acting(&receiver, true),
            acting(&fresh, true),
            "{protocol:?}"
        );
        assert_eq!(receiver.program(channel(9)), fresh.program(channel(9)));
        assert_eq!(paced(&receiver, &mut told, protocol, true), []);
    }
}

/// A channel of General MIDI told a program without a bank is written nothing by a second
/// chase, in either Protocol.
#[test]
fn a_program_told_without_a_bank_is_chased_once() {
    for protocol in [Protocol::Midi2, Protocol::Midi1] {
        let mut position = Receiver::new(Group::MIN, config());
        let program = tutti_midi1::channel_voice::Message::ProgramChange(u7(5));
        told_midi1(&mut position, 0, program);
        told_midi1(&mut position, 9, program);
        let mut told = Checkpoint::new(config());
        assert_ne!(paced(&position, &mut told, protocol, false), []);
        assert_eq!(
            paced(&position, &mut told, protocol, false),
            [],
            "{protocol:?}"
        );
    }
}

/// A source whose bank goes against a role an instrument gave: the target gets the role, the
/// program and the bank that waits, so a Program Change sent to both afterwards does the same.
#[test]
fn a_bank_against_a_role_reaches_the_target_with_the_program() {
    use tutti_midi1::channel_voice::Message;
    let bank = |receiver: &mut Receiver<u32>, on, msb: U7| {
        let select = ControllerNumber::BANK_SELECT;
        told_midi1(receiver, on, Message::control_change(select, msb));
        let select = ControllerNumber::BANK_SELECT_LSB;
        told_midi1(receiver, on, Message::control_change(select, U7::MIN));
    };
    for waiting in [None, Some(SOUND_SET_BANK), Some(PERCUSSION_BANK)] {
        let mut source = Receiver::new(Group::MIN, config());
        bank(&mut source, 9, SOUND_SET_BANK);
        told_midi1(&mut source, 9, Message::ProgramChange(u7(5)));
        source.set_role(channel(9), Role::Rhythm);
        if let Some(msb) = waiting {
            bank(&mut source, 9, msb);
        }
        let mut target = Receiver::new(Group::MIN, config());
        let mut told = Checkpoint::new(config());
        let packets = paced(&source, &mut told, Protocol::Midi1, false);
        feed(&mut target, &packets, true);
        let again = paced(&source, &mut told, Protocol::Midi1, false);
        assert_eq!(again, [], "{waiting:?}");
        let state = |receiver: &Receiver<u32>| {
            let on = channel(9);
            (receiver.role(on), receiver.program(on))
        };
        assert_eq!(state(&target), state(&source), "{waiting:?}");
        for receiver in [&mut source, &mut target] {
            told_midi1(receiver, 9, Message::ProgramChange(u7(8)));
        }
        assert_eq!(state(&target), state(&source), "{waiting:?} and then");
    }
}
