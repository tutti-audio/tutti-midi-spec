//! What a fresh receiver is told of this one.

use core::ops::ControlFlow;
use tutti_midi_receiver::PutBacks;

use tutti_general_midi::receiver::{ChaseCursor, ChaseRecord, Checkpoint};
use tutti_general_midi::slot_path;
use tutti_midi1::channel_voice::Message as Midi1;
use tutti_ump::{Message, Ump};
use tutti_universal_sysex::controller_destination_setting::ControlSource;
use tutti_universal_sysex::receiver as universal_receiver;
use tutti_universal_sysex::tuning::{
    Count, FrequencyData, KeyChange, KeyChanges, NonRealTime, SingleNoteTuningChangeBank,
};
use tutti_universal_sysex::universal;

use super::destinations::{routed, setting};
use super::effects::global_parameters;
use super::keys::key_message;
use super::protocol::small;
use super::*;

/// The messages of a chase, decoded.
fn chased(rig: &Rig) -> Vec<(u8, ChannelVoice)> {
    let mut messages = Vec::new();
    rig.receiver.chase(|ump| match ump.decode() {
        Ok(Message::Midi2ChannelVoice(address, voice)) => {
            assert_eq!(address.group, Group::MIN);
            messages.push((address.channel.get(), voice));
        }
        other => panic!("MIDI 2.0 voice: {other:?}"),
    });
    messages
}

/// The chase is addressed to the receiver's Group. A Rhythm Channel stays polyphonic (GM2
/// section 2.5), so a monophonic device's chase carries no mode for it.
#[test]
fn a_chase_is_addressed_to_its_group_and_carries_no_rhythm_channels_mode() {
    let group = Group::new(3).unwrap();
    let mut receiver = Receiver::<u32>::new(group, two_rhythm_channels(true));
    let mut messages = Vec::new();
    receiver.chase(|ump| messages.push(ump));
    assert_eq!(messages, []);
    let pressure = ChannelVoice::ChannelPressure(ControlValue::MAX);
    receiver.receive(channel(9), pressure, 1, |_| None);
    receiver.receive(channel(0), pressure, 2, |_| None);
    let orchestra = program_change(48, Some(PERCUSSION_BANK));
    receiver.receive(channel(9), orchestra, 3, |_| None);
    receiver.chase(|ump| messages.push(ump));
    let channels: Vec<(Group, u8)> = messages
        .iter()
        .map(|ump| match ump.decode() {
            Ok(Message::Midi2ChannelVoice(address, _)) => (address.group, address.channel.get()),
            other => panic!("MIDI 2.0 voice: {other:?}"),
        })
        .collect();
    // Channel 10's pressure is ignored there: it has its Drum Set alone to chase.
    assert_eq!(channels, [(group, 0), (group, 9)]);
}

/// A successor fed the chase has each channel's role, Drum Set and what it was told, the
/// controllers of a channel that changed role included.
#[test]
fn a_chase_gives_a_fresh_receiver_the_roles() {
    let mut rig = Rig::new(config());
    rig.send(10, control_change(65, 127));
    rig.drum_set(10, 48);
    rig.send(9, control_change(68, 0));
    rig.send(9, program_change(7, Some(SOUND_SET_BANK)));
    rig.send(9, control_change(65, 127));
    let mut successor = Rig::new(config());
    for (on, voice) in chased(&rig) {
        successor.send(on, voice);
    }
    assert_eq!(successor.receiver.role(channel(9)), Role::Melody);
    assert_eq!(successor.receiver.role(channel(10)), Role::Rhythm);
    for on in [9, 10] {
        assert!(
            successor.channel_notes().is_portamento_on(channel(on)),
            "{on}"
        );
    }
    assert_eq!(chased(&successor), chased(&rig));
    // Orchestra: its note 88 takes a Note Off there too.
    let id = successor.strike(10, 88);
    assert_eq!(successor.lift(10, 88), [id]);
}

/// The packets of a chase.
fn packets(rig: &Rig) -> Vec<Ump> {
    let mut packets = Vec::new();
    rig.receiver.chase(|ump| packets.push(ump));
    assert!(packets.len() <= rig.receiver.config().chase_messages());
    packets
}

/// A successor of `writer`, built with `config` and fed its chase: the Channel Voice messages,
/// and the System Exclusive ones as its device reads them.
fn successor_of(writer: &Rig, config: Config) -> Rig {
    let mut successor = Rig::new(config);
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    for ump in packets(writer) {
        if let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() {
            successor.send(address.channel.get(), voice);
        } else if let Some(universal::Received::Message(heard)) = reader.push(ump) {
            successor.receiver.receive_universal(heard);
        }
    }
    assert_eq!(reader.losses(), Losses::ZERO);
    successor
}

/// Channel `number` of `rig` with a routed controller, and its LSB, at what each acts at: its own
/// value acts nowhere, and no chase writes it.
fn as_it_acts(rig: &Rig, number: u8) -> tutti_midi_receiver::ChannelSettings {
    let universal = rig.receiver.universal_receiver();
    let mut state = rig.state(number);
    let routing = universal.controller_destinations(channel(number));
    let routed = routing
        .control_change
        .and_then(|routed| ControllerNumber::new(routed.controller.get()));
    for controller in routed
        .into_iter()
        .flat_map(|msb| [Some(msb), msb.lsb()])
        .flatten()
    {
        let acts = universal.acting_controller(channel(number), controller);
        state.set_controller(controller, acts);
    }
    state
}

/// Every Channel of `successor` is as `writer`'s: its role, mode, controllers, pedals and
/// switches, and what it would tell a successor of its own, the Drum Set among it.
fn assert_same_channels(successor: &Rig, writer: &Rig, case: &dyn Fn() -> String) {
    for number in 0..16 {
        let on = channel(number);
        let (a, b) = (writer.channel_notes(), successor.channel_notes());
        assert_eq!(
            (
                successor.receiver.role(on),
                b.mode(on),
                b.is_damper_down(on),
                b.is_soft_down(on),
                b.is_portamento_on(on),
                b.is_hold_2_down(on),
                b.is_legato_on(on),
                b.portamento_source(on),
            ),
            (
                writer.receiver.role(on),
                a.mode(on),
                a.is_damper_down(on),
                a.is_soft_down(on),
                a.is_portamento_on(on),
                a.is_hold_2_down(on),
                a.is_legato_on(on),
                a.portamento_source(on),
            ),
            "channel {number}, {}",
            case()
        );
        let state = as_it_acts(successor, number);
        let expected = as_it_acts(writer, number);
        // A value told in 7 bits and in 32 is one value, so compare what each sounds as.
        assert_eq!(
            (
                state.volume(),
                state.expression(),
                state.pan_steps(),
                state.pitch(),
                state.modulation(),
                state.modulation_depth_range(),
                state.pressure(),
            ),
            (
                expected.volume(),
                expected.expression(),
                expected.pan_steps(),
                expected.pitch(),
                expected.modulation(),
                expected.modulation_depth_range(),
                expected.pressure(),
            ),
            "channel {number}, {}",
            case()
        );
        let sounds = |state: &tutti_midi_receiver::ChannelSettings| {
            (70..=79)
                .map(|cc| state.sound_controller(ControllerNumber::new(cc).unwrap()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            sounds(&state),
            sounds(&expected),
            "channel {number}, {}",
            case()
        );
        for key in [27, 41] {
            let of = |rig: &Rig| {
                (
                    rig.receiver.key_controls(on, NoteNumber::new(key).unwrap()),
                    rig.receiver.key_pan(on, NoteNumber::new(key).unwrap()),
                )
            };
            assert_eq!(of(successor), of(writer), "channel {number}, {}", case());
        }
        assert_eq!(
            (
                successor
                    .receiver
                    .universal_receiver()
                    .controller_destinations(on),
                successor.channel_pitch(number)
            ),
            (
                writer
                    .receiver
                    .universal_receiver()
                    .controller_destinations(on),
                writer.channel_pitch(number)
            ),
            "channel {number}, {}",
            case()
        );
        assert_eq!(
            (state.reverb_send(), state.chorus_send()),
            (expected.reverb_send(), expected.chorus_send()),
            "channel {number}, {}",
            case()
        );
    }
    assert_eq!(
        (successor.receiver.reverb(), successor.receiver.chorus()),
        (writer.receiver.reverb(), writer.receiver.chorus()),
        "{}",
        case()
    );
    assert_eq!(packets(successor), packets(writer), "{}", case());
}

/// A role that GM1 or GM2 System On gave reaches a Channel that cannot switch, here Channel 1,
/// a Rhythm Channel of the device's own mode: the chase starts with the System On, and the
/// successor reads it as that one (GM2 section 4.9). System Off returns both to their own mode,
/// so no message is written for it.
///
/// Spec: gm2/rx/system-on
#[test]
fn a_chase_starts_with_the_system_on_that_the_writer_read() {
    let mut mode = InitializedMode::general_midi_2();
    mode.rhythm_channels = [channel(0)].into_iter().collect();
    let config = config().with_modes(Modes::OwnAndGeneralMidi(mode, GeneralMidi::default()));
    for on in [gm::Mode::SystemOn, gm::Mode::Level2SystemOn] {
        let mut rig = Rig::new(config);
        rig.universal(ALL, general_midi(on));
        let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
        let Some(universal::Received::Message(heard)) = reader.push(packets(&rig)[0]) else {
            panic!("one packet")
        };
        assert_eq!(heard.message, general_midi(on));
        let successor = successor_of(&rig, config);
        assert_eq!(successor.receiver.role(channel(0)), Role::Melody);
        assert_eq!(successor.receiver.role(channel(9)), Role::Rhythm);
        assert_same_channels(&successor, &rig, &|| format!("{on:?}"));
        rig.universal(ALL, general_midi(gm::Mode::SystemOff));
        assert_eq!(packets(&rig), []);
    }
}

/// After System On a value is compared with General MIDI's, not with the device's own: a bend
/// sensitivity that is the device's own 12 semitones is told, as the successor has 2 by then.
#[test]
fn a_chase_after_system_on_compares_with_general_midi() {
    let mut rig = Rig::new(own_mode(false));
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    rig.send(0, registered(Rpn::PITCH_BEND_SENSITIVITY, 12 << 25));
    rig.send(0, bend(u32::MAX));
    let successor = successor_of(&rig, own_mode(false));
    assert_eq!(successor.channel_pitch(0), 12.0);
    assert_same_channels(&successor, &rig, &String::new);
}

/// A value moved and put back has been told, which a receiver nobody moved has not: the chase
/// sends it once, at the value it has. A bend put back is not sent.
#[test]
fn a_value_put_back_to_the_initial_status_is_sent_as_told() {
    let mut rig = Rig::new(config());
    for on in [0, 9] {
        for (controller, value) in [(1, 90), (1, 0), (33, 0), (71, 40), (71, 64)] {
            rig.send(on, control_change(controller, value));
        }
        rig.send(on, bend(u32::MAX));
        rig.send(on, bend(0x8000_0000));
    }
    let moved: Vec<_> = chased(&rig)
        .into_iter()
        .filter(|(_, message)| match message {
            ChannelVoice::ControlChange { controller, .. } => {
                [1, 33, 71].contains(&controller.get())
            }
            ChannelVoice::PitchBend(_) => true,
            _ => false,
        })
        .collect();
    let told = [(1, 0), (33, 0), (71, 64)];
    // Channel 10 is a Rhythm Channel, which takes none of the three: it was told nothing.
    let expected = told.map(|(number, value)| (0, control_change(number, value)));
    assert_eq!(moved, expected);
    let successor = successor_of(&rig, own_mode(false));
    assert_eq!(chased(&successor), chased(&rig));
}

/// The devices a sweep of states is run over, by the Rhythm Channels of their own mode. The
/// sweep is split so each test builds a part of the states; the four parts are every device.
#[derive(Clone, Copy)]
enum Devices {
    /// An exclusively General MIDI device, and a mode with no Rhythm Channel.
    NoneOfTheirOwn,
    /// A mode whose Rhythm Channel is Channel 1, which cannot switch.
    ChannelOne,
    /// A mode whose Rhythm Channel is Channel 10, which can switch.
    ChannelTen,
    /// A mode whose Rhythm Channels are Channels 10 and 11, which can switch.
    ChannelsTenAndEleven,
}

/// The configurations of `devices`, each Rhythm Channel set in Poly and in Mono.
fn configs(devices: Devices) -> Vec<Config> {
    // Room for one tuning program: the states are many and no message here tunes.
    let one = Count::new(1).unwrap();
    let small = Config {
        tuning: Capacity::new(one, one),
        ..config()
    };
    let (mut configs, rhythm_sets): (_, &[&[u8]]) = match devices {
        Devices::NoneOfTheirOwn => (vec![small], &[&[]]),
        Devices::ChannelOne => (Vec::new(), &[&[0]]),
        Devices::ChannelTen => (Vec::new(), &[&[9]]),
        Devices::ChannelsTenAndEleven => (Vec::new(), &[&[9, 10]]),
    };
    for rhythm in rhythm_sets {
        for mono in [false, true] {
            let mut mode = InitializedMode::general_midi_2();
            mode.initial_values = mode
                .initial_values
                .with_pitch_bend_sensitivity(Semitones::new(12.0));
            mode.mono = mono;
            mode.rhythm_channels = rhythm.iter().map(|&on| channel(on)).collect();
            configs.push(small.with_modes(Modes::OwnAndGeneralMidi(mode, GeneralMidi::default())));
        }
    }
    configs
}

/// Asserts that the chase reproduces every Channel of `devices` from every list of up to three
/// messages that switch a role, a mode or a controller, sent after the GM System messages
/// `status`. The messages go to Channels 1, 10 and 11: one that cannot switch and two that can.
fn assert_chase_reproduces_every_state_after(devices: Devices, status: &[gm::Mode]) {
    let messages = [
        program_change(48, Some(PERCUSSION_BANK)),
        program_change(5, Some(SOUND_SET_BANK)),
        control_change(126, 1),
        control_change(127, 0),
        registered(Rpn::PITCH_BEND_SENSITIVITY, 12 << 25),
        control_change(68, 127),
    ];
    // Every list of at most three of them, the empty one among them.
    let mut lists: Vec<Vec<usize>> = vec![Vec::new()];
    for length in 0..3 {
        let longer: Vec<Vec<usize>> = lists
            .iter()
            .filter(|list| list.len() == length)
            .flat_map(|list| {
                (0..messages.len()).map(|next| list.iter().copied().chain([next]).collect())
            })
            .collect();
        lists.extend(longer);
    }
    for config in configs(devices) {
        for list in &lists {
            let mut rig = Rig::new(config);
            for &message in status {
                rig.universal(ALL, general_midi(message));
            }
            for &index in list {
                for on in [0, 9, 10] {
                    rig.send(on, messages[index]);
                }
            }
            let successor = successor_of(&rig, config);
            assert_same_channels(&successor, &rig, &|| {
                format!("{:?}, {status:?}, {list:?}", config.modes)
            });
        }
    }
}

#[test]
fn a_chase_reproduces_every_state_with_no_system_message_none_of_their_own() {
    assert_chase_reproduces_every_state_after(Devices::NoneOfTheirOwn, &[]);
}

#[test]
fn a_chase_reproduces_every_state_after_gm1_system_on_none_of_their_own() {
    assert_chase_reproduces_every_state_after(Devices::NoneOfTheirOwn, &[gm::Mode::SystemOn]);
}

#[test]
fn a_chase_reproduces_every_state_after_gm2_system_on_none_of_their_own() {
    assert_chase_reproduces_every_state_after(Devices::NoneOfTheirOwn, &[gm::Mode::Level2SystemOn]);
}

#[test]
fn a_chase_reproduces_every_state_after_system_off_none_of_their_own() {
    assert_chase_reproduces_every_state_after(
        Devices::NoneOfTheirOwn,
        &[gm::Mode::Level2SystemOn, gm::Mode::SystemOff],
    );
}

#[test]
fn a_chase_reproduces_every_state_with_no_system_message_channel_one() {
    assert_chase_reproduces_every_state_after(Devices::ChannelOne, &[]);
}

#[test]
fn a_chase_reproduces_every_state_after_gm1_system_on_channel_one() {
    assert_chase_reproduces_every_state_after(Devices::ChannelOne, &[gm::Mode::SystemOn]);
}

#[test]
fn a_chase_reproduces_every_state_after_gm2_system_on_channel_one() {
    assert_chase_reproduces_every_state_after(Devices::ChannelOne, &[gm::Mode::Level2SystemOn]);
}

#[test]
fn a_chase_reproduces_every_state_after_system_off_channel_one() {
    assert_chase_reproduces_every_state_after(
        Devices::ChannelOne,
        &[gm::Mode::Level2SystemOn, gm::Mode::SystemOff],
    );
}

#[test]
fn a_chase_reproduces_every_state_with_no_system_message_channel_ten() {
    assert_chase_reproduces_every_state_after(Devices::ChannelTen, &[]);
}

#[test]
fn a_chase_reproduces_every_state_after_gm1_system_on_channel_ten() {
    assert_chase_reproduces_every_state_after(Devices::ChannelTen, &[gm::Mode::SystemOn]);
}

#[test]
fn a_chase_reproduces_every_state_after_gm2_system_on_channel_ten() {
    assert_chase_reproduces_every_state_after(Devices::ChannelTen, &[gm::Mode::Level2SystemOn]);
}

#[test]
fn a_chase_reproduces_every_state_after_system_off_channel_ten() {
    assert_chase_reproduces_every_state_after(
        Devices::ChannelTen,
        &[gm::Mode::Level2SystemOn, gm::Mode::SystemOff],
    );
}

#[test]
fn a_chase_reproduces_every_state_with_no_system_message_channels_ten_and_eleven() {
    assert_chase_reproduces_every_state_after(Devices::ChannelsTenAndEleven, &[]);
}

#[test]
fn a_chase_reproduces_every_state_after_gm1_system_on_channels_ten_and_eleven() {
    assert_chase_reproduces_every_state_after(Devices::ChannelsTenAndEleven, &[gm::Mode::SystemOn]);
}

#[test]
fn a_chase_reproduces_every_state_after_gm2_system_on_channels_ten_and_eleven() {
    assert_chase_reproduces_every_state_after(
        Devices::ChannelsTenAndEleven,
        &[gm::Mode::Level2SystemOn],
    );
}

#[test]
fn a_chase_reproduces_every_state_after_system_off_channels_ten_and_eleven() {
    assert_chase_reproduces_every_state_after(
        Devices::ChannelsTenAndEleven,
        &[gm::Mode::Level2SystemOn, gm::Mode::SystemOff],
    );
}

/// What a message of the second sweep is: a Channel Voice message, sent to Channels 1, 10 and
/// 11, or a Universal message for the device.
#[derive(Debug)]
enum Input {
    Voice(ChannelVoice),
    Device(Box<Universal>),
}

/// The messages that set what a receiver keeps for the instrument, and those that change what
/// becomes of it: a Rhythm Channel and back, Reset All Controllers.
fn inputs() -> Vec<Input> {
    use Input::Voice;
    let device = |message| Input::Device(Box::new(message));
    vec![
        Voice(program_change(48, Some(PERCUSSION_BANK))),
        Voice(program_change(5, Some(SOUND_SET_BANK))),
        Voice(control_change(121, 0)),
        Voice(control_change(67, 127)),
        Voice(control_change(70, 1)),
        Voice(control_change(74, 100)),
        Voice(control_change(91, 100)),
        Voice(control_change(93, 3)),
        Voice(control_change(16, 90)),
        Voice(ChannelVoice::ChannelPressure(ControlValue::new(
            0x9000_0000,
        ))),
        device(setting(ControlSource::ChannelPressure, 0, &[(0, 0x45)])),
        device(setting(ControlSource::ChannelPressure, 10, &[(1, 0x45)])),
        device(setting(routed(16), 0, &[(0, 0x46), (5, 9)])),
        device(setting(routed(7), 10, &[(0, 0x30)])),
        device(setting(routed(7), 0, &[(0, 0x42)])),
        device(setting(routed(64), 0, &[(0, 0x42)])),
        Voice(control_change(7, 30)),
        Voice(control_change(64, 127)),
        device(key_message(9, 41, &[(7, 50), (10, 1), (91, 2), (93, 3)])),
        device(key_message(10, 27, &[(10, 0)])),
        device(global_parameters(slot_path::reverb(), &[(1, 7)])),
        device(global_parameters(slot_path::reverb(), &[(0, 2)])),
        device(global_parameters(
            slot_path::chorus(),
            &[(0, 4), (1, 1), (2, 2), (3, 3), (4, 4)],
        )),
    ]
}

/// Asserts that the chase reproduces every Channel from every list of at most two of
/// [`inputs`], with and without System On before them.
#[test]
fn a_chase_reproduces_every_controller_and_setting() {
    let one = Count::new(1).unwrap();
    let small = Config {
        tuning: Capacity::new(one, one),
        ..config()
    };
    let inputs = inputs();
    let lists: Vec<Vec<&Input>> = core::iter::once(Vec::new())
        .chain(inputs.iter().map(|first| vec![first]))
        .chain(
            inputs
                .iter()
                .flat_map(|first| inputs.iter().map(move |second| vec![first, second])),
        )
        .collect();
    for status in [None, Some(gm::Mode::Level2SystemOn)] {
        for list in &lists {
            let mut rig = Rig::new(small);
            if let Some(mode) = status {
                rig.universal(ALL, general_midi(mode));
            }
            for &input in list {
                match *input {
                    Input::Voice(voice) => {
                        for on in [0, 9, 10] {
                            rig.send(on, voice);
                        }
                    }
                    Input::Device(ref message) => {
                        rig.universal(ALL, **message);
                    }
                }
            }
            let successor = successor_of(&rig, small);
            assert_same_channels(&successor, &rig, &|| format!("{status:?}, {list:?}"));
        }
    }
}

/// A controller the channel keeps is told once, by the channel's own chase: a position told
/// after it would make a 14-bit pair of a 32-bit value.
#[test]
fn a_controller_the_channel_keeps_is_chased_once() {
    let mut rig = Rig::new(config());
    let breath = ControllerNumber::new(2).unwrap();
    rig.send(0, control_change(34, 5));
    let word = ControlValue::new(0x1234_5678);
    rig.send(0, ChannelVoice::control_change(breath, word));
    let told = chased(&rig)
        .iter()
        .filter(|(_, voice)| {
            matches!(voice, ChannelVoice::ControlChange { controller, .. } if *controller == breath)
        })
        .count();
    assert_eq!(told, 1);
    let successor = successor_of(&rig, config());
    assert_eq!(successor.state(0), rig.state(0));
}

/// A Melody Channel's program is chased.
#[test]
fn a_chase_gives_a_fresh_receiver_the_programs() {
    let mut rig = Rig::new(config());
    rig.send(0, program_change(48, Some(SOUND_SET_BANK)));
    rig.send(3, program_change(7, Some(SOUND_SET_BANK)));
    let successor = successor_of(&rig, config());
    for on in 0..16 {
        let program = |rig: &Rig| rig.receiver.program(channel(on));
        assert_eq!(program(&successor), program(&rig), "{on}");
    }
}

/// A pedal that returning a Channel's controllers without its pedals leaves down is where it
/// was for its routing too.
#[test]
fn a_controller_reset_without_pedals_leaves_a_routed_pedal_where_it_is() {
    let mut rig = Rig::new(config());
    let pitch = [(0, 0x4C)];
    rig.universal(ALL, setting(routed(64), 2, &pitch));
    rig.send(2, control_change(64, 127));
    let position = |rig: &Rig| {
        let routing = rig
            .receiver
            .universal_receiver()
            .controller_destinations(channel(2));
        routing.control_change.map(|control| control.position)
    };
    let down = position(&rig);
    rig.receiver.reset_controllers(channel(2));
    assert_eq!(position(&rig), down);
    assert_eq!(position(&successor_of(&rig, config())), down);
}

/// Channel 1's value of `controller` and of its LSB, and where a Controller Destination Setting
/// of it, sent now, finds it.
fn pair_reading(rig: &mut Rig, controller: u8) -> (u32, u32, u32) {
    let value = |number: u8| {
        let number = ControllerNumber::new(number).unwrap();
        rig.state(0).controller(number).get()
    };
    let (msb, lsb) = (value(controller), value(controller + 32));
    rig.universal(ALL, setting(routed(controller), 0, &[(0, 0x40)]));
    let routing = rig
        .receiver
        .universal_receiver()
        .controller_destinations(channel(0));
    (msb, lsb, routing.control_change.unwrap().position.get())
}

/// A successor fed the chase has each pair's 14 bits, and each controller's position, as the
/// receiver that played the messages does: of the controllers a chase writes with the channel's
/// (Modulation, Portamento Time, Volume, Pan, Expression) and of those it writes a position of,
/// Balance with its centre among them, over every three of an MSB with bits below its top 7, one without, one
/// of another value, an LSB and Reset All Controllers.
#[test]
fn a_chase_gives_a_pair_as_the_messages_made_it() {
    let msb = |controller, word| {
        ChannelVoice::control_change(
            ControllerNumber::new(controller).unwrap(),
            ControlValue::new(word),
        )
    };
    let mut differ = Vec::new();
    for controller in [1, 2, 4, 5, 7, 8, 10, 11, 12, 16, 31] {
        let messages = [
            msb(controller, 0x2345_6789),
            msb(controller, 0x4400_0000),
            msb(controller, 0x9ABC_DEF1),
            msb(controller + 32, 0x9ABC_DEF1),
            control_change(121, 0),
        ];
        for case in 0..messages.len().pow(3) {
            let sent = [case / 25, case / 5 % 5, case % 5];
            let mut played = Rig::new(small(config()));
            for index in sent {
                played.send(0, messages[index]);
            }
            let mut successor = Rig::new(small(config()));
            for (on, voice) in chased(&played) {
                successor.send(on, voice);
            }
            let want = pair_reading(&mut played, controller);
            let got = pair_reading(&mut successor, controller);
            if got != want {
                differ.push((controller, sent, want, got));
            }
        }
    }
    assert_eq!(differ.len(), 0, "{:?}", &differ[..differ.len().min(8)]);
}

/// A MIDI 2.0 MSB value finer than 7 bits, then its LSB: the channel reads the 14 bits, and a
/// successor fed the chase reads the same, its LSB with it.
#[test]
fn a_chase_keeps_the_lsb_that_follows_a_fine_msb() {
    let number = |number| ControllerNumber::new(number).unwrap();
    let mut played = Rig::new(config());
    for (controller, word) in [(2, 0x2345_6789), (34, 0x9ABC_DEF1)] {
        let value = ControlValue::new(word);
        played.send(0, ChannelVoice::control_change(number(controller), value));
    }
    assert_eq!(played.state(0).controller(number(2)).get(), 0x2334_0000);
    let mut successor = Rig::new(config());
    for (on, voice) in chased(&played) {
        successor.send(on, voice);
    }
    assert_eq!(successor.state(0).controller(number(2)).get(), 0x2334_0000);
    // A routing sent now takes the pair's 14 bits.
    assert_eq!(pair_reading(&mut successor, 2).2, 0x2334_0000);
}

/// A layer's record: it keeps General MIDI 2's, and leaves one channel to another walk.
struct Without {
    kept: Checkpoint,
    skipped: MidiChannel,
}

impl channel_voice::ChaseRecord for Without {
    fn channel_voice(&self) -> &channel_voice::Receiver<u8> {
        channel_voice::ChaseRecord::channel_voice(&self.kept)
    }

    fn record_put_backs(&mut self, put_backs: PutBacks) {
        self.kept.record_put_backs(put_backs);
    }

    fn set_group(&mut self, group: Group) {
        channel_voice::ChaseRecord::set_group(&mut self.kept, group);
    }

    fn translate(&mut self, on: MidiChannel, message: Midi1) -> Option<ChannelVoice> {
        self.kept.translate(on, message)
    }

    fn record_sent(&mut self, on: MidiChannel, message: ChannelVoice) {
        self.kept.record_sent(on, message);
    }

    fn skips_channel(&self, on: MidiChannel) -> bool {
        on == self.skipped
    }
}

impl universal_receiver::ChaseRecord for Without {
    fn universal_receiver(&self) -> &universal_receiver::Receiver<u8> {
        universal_receiver::ChaseRecord::universal_receiver(&self.kept)
    }

    fn record_sent_universal(&mut self, sent: &Addressed) {
        self.kept.record_sent_universal(sent);
    }
}

impl ChaseRecord for Without {
    fn general_midi(&self) -> &Checkpoint {
        &self.kept
    }

    fn walk_sent_off(&mut self) {
        self.kept.walk_sent_off();
    }

    fn end_walk(&mut self) {
        self.kept.end_walk();
    }

    fn start_anew(&mut self) {
        self.kept.reset();
    }
}

/// The walk runs on a record that only keeps General MIDI 2's: what it writes is recorded there,
/// so a second walk has nothing to write, and the skipped channel is left for another.
#[test]
fn the_walk_runs_on_a_layers_record() {
    let mut rig = Rig::new(config());
    rig.drum_set(10, 48);
    for on in [0, 10] {
        rig.send(on, control_change(7, 33));
    }
    let mut told = Without {
        kept: Checkpoint::new(config()),
        skipped: channel(10),
    };
    let walk = |told: &mut Without| {
        let mut channels = Vec::new();
        let mut cursor = ChaseCursor::default();
        let done = rig.receiver.chase_paced(told, &mut cursor, |ump| {
            if let Ok(Message::Midi2ChannelVoice(address, _)) = ump.decode() {
                channels.push(address.channel.get());
            }
            ControlFlow::Continue(())
        });
        assert_eq!(done, Ok(ControlFlow::Continue(())));
        channels
    };
    assert_eq!(walk(&mut told), [0]);
    assert_eq!(walk(&mut told), []);
    // With nothing skipped, the channel's role, Drum Set and volume are still due.
    told.skipped = channel(15);
    let due = walk(&mut told);
    assert!(!due.is_empty() && due.iter().all(|&on| on == 10), "{due:?}");
}

/// The tuning programs no channel selects are the last of the chase, after the channels, their
/// Drum Sets and the effects: no note waits for one.
#[test]
fn a_chase_writes_the_programs_no_channel_selects_last() {
    let mut rig = Rig::new(config());
    let change = KeyChange {
        key: key(64),
        frequency: FrequencyData::equal_tempered(key(67)),
    };
    let mut changes = KeyChanges::new();
    changes.push_within_capacity(change).unwrap();
    let stored = NonRealTime::SingleNoteTuningChangeWithBank(SingleNoteTuningChangeBank {
        bank: U7::MIN,
        program: U7::new(1).unwrap(),
        changes,
    });
    rig.universal(
        Recipient::AllCall,
        Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(stored)),
    );
    rig.drum_set(10, 48);
    rig.universal(
        Recipient::AllCall,
        global_parameters(slot_path::reverb(), &[(1, 7)]),
    );
    rig.send(9, control_change(7, 33));

    let packets = packets(&rig);
    let mut successor = Rig::new(config());
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    let program = |of: &Rig| {
        let tuning = of.receiver.universal_receiver().tuning();
        tuning.program_offset(U7::MIN, U7::new(1).unwrap(), key(64))
    };
    let mut stored_at = None;
    for (at, &ump) in packets.iter().enumerate() {
        if let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() {
            successor.send(address.channel.get(), voice);
        } else if let Some(universal::Received::Message(heard)) = reader.push(ump) {
            successor.receiver.receive_universal(heard);
        }
        if stored_at.is_none() && program(&successor) != Semitones::new(0.0) {
            stored_at = Some(at);
        }
    }
    assert_eq!(program(&successor), Semitones::new(3.0));
    assert_eq!(stored_at, Some(packets.len() - 1), "{packets:?}");
    assert_same_channels(&successor, &rig, &|| "the whole chase".into());

    // Without them, the walk is the same up to the program's packets.
    let mut told = Checkpoint::new(config());
    let mut cursor = ChaseCursor::default().without_unselected_tuning();
    let mut without = Vec::new();
    let done = rig.receiver.chase_paced(&mut told, &mut cursor, |ump| {
        without.push(ump);
        ControlFlow::Continue(())
    });
    assert_eq!(done, Ok(ControlFlow::Continue(())));
    let rest = packets.strip_prefix(without.as_slice()).unwrap();
    assert!(!rest.is_empty());
    assert!(
        rest.iter()
            .all(|ump| matches!(ump.decode(), Ok(Message::SysEx7(..)))),
        "{rest:?}"
    );
}

/// A chase between two devices with a start of their own gives the same state, from one that
/// a bank and a System On have moved to a new one, and from a new one to one they have moved.
#[test]
fn a_chase_carries_a_start_of_its_own_in_both_directions() {
    let config = own_start();
    for system in [None, Some(gm::Mode::Level2SystemOn)] {
        let mut moved = Rig::new(config);
        if let Some(mode) = system {
            moved.universal(ALL, general_midi(mode));
        }
        moved.send(9, program_change(3, Some(SOUND_SET_BANK)));
        moved.send(10, program_change(4, Some(PERCUSSION_BANK)));
        moved.send(0, bend(u32::MAX));
        let case = || format!("{system:?}");

        let successor = successor_of(&moved, config);
        assert_eq!(
            successor.receiver.status(),
            moved.receiver.status(),
            "{}",
            case()
        );
        assert_same_channels(&successor, &moved, &case);

        let start = Rig::new(config);
        let mut back = successor_of(&moved, config);
        let mut told = back.receiver.checkpoint();
        let mut packets = Vec::new();
        let mut cursor = ChaseCursor::default();
        let walked = start.receiver.chase_paced(&mut told, &mut cursor, |ump| {
            packets.push(ump);
            ControlFlow::Continue(())
        });
        assert_eq!(walked, Ok(ControlFlow::Continue(())), "{}", case());
        let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
        for ump in packets {
            if let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() {
                back.send(address.channel.get(), voice);
            } else if let Some(universal::Received::Message(heard)) = reader.push(ump) {
                back.receiver.receive_universal(heard);
            }
        }
        assert_eq!(back.receiver.status(), Status::Initialized, "{}", case());
        assert_same_channels(&back, &start, &case);
    }
}
