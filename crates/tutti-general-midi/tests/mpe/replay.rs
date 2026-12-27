//! A fresh receiver fed the chase reads what the original does: after named sequences and
//! after fixed-seed ones, short and long.

use tutti_general_midi::mpe::Receiver;
use tutti_midi1::MidiChannel;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{Nrpn, Rpn};
use tutti_ump::midi2::{Bank, BendValue, ChannelVoice, ControlValue};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::{Group, Message};
use tutti_universal_sysex::controller_destination_setting::{
    self as setting, ControlSource, ControlledParameter, Destination,
};
use tutti_universal_sysex::{DeviceId, Universal, gm, universal};

use crate::support::*;

/// A linear congruential generator.
struct Random(u64);

impl Random {
    fn below(&mut self, below: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % below
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[usize::try_from(self.below(of.len() as u64)).unwrap()]
    }
}

/// A Controller Change of `number` at the 7-bit `value`.
fn cc(number: u8, value: u8) -> ChannelVoice {
    ChannelVoice::control_change(ControllerNumber::new(number).unwrap(), u7(value).into())
}

fn registered(controller: Rpn, value: u32) -> ChannelVoice {
    ChannelVoice::RegisteredController {
        controller,
        value: ControlValue::new(value),
    }
}

/// A Program Change to `number` of the default bank.
fn program(number: u8) -> ChannelVoice {
    ChannelVoice::ProgramChange {
        program: u7(number),
        bank: Some(Bank {
            msb: u7(0x79),
            lsb: u7(0),
        }),
    }
}

/// A Controller Destination Setting of `controller` of channel `on`, to no destination.
fn route_nowhere(on: u8, controller: u8) -> setting::Message {
    let source = setting::ControllerNumber::new(controller).unwrap();
    setting::Message::new(ControlSource::ControlChange(source), channel(on))
}

/// A Controller Destination Setting that routes `controller` of channel `on` to pitch.
fn route(on: u8, controller: u8) -> Step {
    let pitch = Destination {
        parameter: MaybeReserved::Value(ControlledParameter::Pitch),
        range: u7(0x4C),
    };
    let message = route_nowhere(on, controller)
        .with_destination(pitch)
        .unwrap();
    routing(message)
}

fn routing(message: setting::Message) -> Step {
    let message = universal::RealTime::ControllerDestinationSetting(message);
    Step::Universal(Box::new(Universal::RealTime(message)))
}

/// A Channel Voice message with its Channel: the values a Channel starts at among them.
fn voice(random: &mut Random) -> (u8, ChannelVoice) {
    let on = random.pick(&[0, 0, 0, 1, 1, 2, 2, 5, 6, 8, 9, 14, 15, 15]);
    let value = random.pick(&[0, 1, 40, 64, 100, 127]);
    let message = match random.below(10) {
        0..=3 => cc(
            random.pick(&[
                1, 2, 5, 7, 8, 10, 11, 16, 33, 39, 48, 64, 65, 66, 67, 68, 69, 71, 74, 84, 91, 93,
            ]),
            value,
        ),
        4 => cc(random.pick(&[120, 121, 121, 123, 124, 126, 127]), 0),
        5 => ChannelVoice::ProgramChange {
            program: u7(random.pick(&[0, 0, 5, 48])),
            bank: random.pick(&[
                None,
                Some(Bank {
                    msb: u7(0x79),
                    lsb: u7(0),
                }),
                Some(Bank {
                    msb: u7(0x79),
                    lsb: u7(3),
                }),
            ]),
        },
        6 => registered(
            random.pick(&[
                Rpn::PITCH_BEND_SENSITIVITY,
                Rpn::CHANNEL_FINE_TUNING,
                Rpn::CHANNEL_COARSE_TUNING,
                Rpn::MODULATION_DEPTH_RANGE,
                Rpn::TUNING_PROGRAM_SELECT,
            ]),
            random.pick(&[0, 2 << 25, 64 << 25, 65 << 25]),
        ),
        7 => ChannelVoice::AssignableController {
            controller: Nrpn::new(tutti_ump::soundfont_nrpn::BANK, u7(8)),
            value: ControlValue::new(random.pick(&[0, 1 << 31, 3 << 30])),
        },
        8 => ChannelVoice::PitchBend(BendValue::new(random.pick(&[0, 1 << 31, u32::MAX]))),
        _ => ChannelVoice::ChannelPressure(u7(value).into()),
    };
    (on, message)
}

/// A Controller Destination Setting or a GM System message.
fn system(random: &mut Random) -> Universal {
    if random.below(8) == 0 {
        let mode = random.pick(&[gm::Mode::Level2SystemOn, gm::Mode::SystemOff]);
        return Universal::NonRealTime(universal::NonRealTime::GeneralMidi(mode));
    }
    let source = random.pick(&[
        None,
        Some(1),
        Some(7),
        Some(16),
        Some(64),
        Some(65),
        Some(66),
        Some(67),
        Some(68),
        Some(69),
        Some(71),
        Some(74),
    ]);
    let on: u8 = random.pick(&[0, 0, 1, 2, 5, 9, 14, 15]);
    let source = source.map_or(ControlSource::ChannelPressure, |controller| {
        ControlSource::ControlChange(setting::ControllerNumber::new(controller).unwrap())
    });
    let on = channel(on);
    let mut message = setting::Message::new(source, on);
    if random.below(4) != 0 {
        message = message
            .with_destination(Destination {
                parameter: MaybeReserved::Value(ControlledParameter::Pitch),
                range: u7(random.pick(&[0x40, 0x4C])),
            })
            .unwrap();
    }
    Universal::RealTime(universal::RealTime::ControllerDestinationSetting(message))
}

/// One thing a receiver reads.
#[derive(Debug)]
enum Step {
    /// An MPE Configuration Message on a Manager Channel, for so many Member Channels.
    Zone(u8, u8),
    Universal(Box<Universal>),
    Voice(u8, ChannelVoice),
}

fn step(random: &mut Random) -> Step {
    match random.below(20) {
        0 => {
            let (manager, members) = random.pick(&[(0, 0), (0, 3), (0, 7), (0, 15), (15, 0)]);
            Step::Zone(manager, members)
        }
        1 => Step::Zone(15, random.pick(&[3, 9])),
        2 | 3 => Step::Universal(Box::new(system(random))),
        _ => {
            let (on, message) = voice(random);
            Step::Voice(on, message)
        }
    }
}

/// A Lower Zone of five Member Channels that has read `steps`.
fn after(steps: &[Step]) -> Rig {
    let mut rig = Rig::lower_zone(5);
    for step in steps {
        match *step {
            Step::Zone(manager, members) => {
                rig.configure(manager, members);
            }
            Step::Universal(ref message) => {
                rig.universal(**message);
            }
            Step::Voice(on, message) => {
                rig.receiver.receive(channel(on), message, 0, |_| None);
            }
        }
    }
    rig
}

fn successor_of(original: &Receiver<u32>) -> Rig {
    let mut successor = Rig::new(config());
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    original.chase(|ump| {
        if let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() {
            successor
                .receiver
                .receive(address.channel, voice, 0, |_| None);
        } else if let Some(universal::Received::Message(heard)) = reader.push(ump) {
            successor.receiver.receive_universal(heard);
        }
    });
    successor
}

/// What `rig` reads of channel `on`, each reading with its name.
fn reading(rig: &Rig, on: u8) -> Vec<(String, String)> {
    let at: MidiChannel = channel(on);
    let general_midi = rig.receiver.general_midi();
    let notes = rig.channel_notes();
    let state = rig.state(on);
    let lower = general_midi.universal_receiver().channel_voice_receiver();
    let mut read: Vec<(String, String)> = (0..128)
        .filter_map(ControllerNumber::new)
        // Events, which no chase replays.
        .filter(|cc| ![84, 88, 96, 97].contains(&cc.get()))
        .map(|cc| {
            (
                format!("cc{}", cc.get()),
                format!("{:?}", state.controller(cc)),
            )
        })
        .collect();
    for (name, value) in [
        ("damper", format!("{:?}", notes.is_damper_down(at))),
        ("sostenuto", format!("{:?}", notes.is_sostenuto_down(at))),
        ("soft", format!("{:?}", notes.is_soft_down(at))),
        ("portamento", format!("{:?}", notes.is_portamento_on(at))),
        ("hold2", format!("{:?}", notes.is_hold_2_down(at))),
        ("mode", format!("{:?}", notes.mode(at))),
        ("role", format!("{:?}", general_midi.role(at))),
        ("program", format!("{:?}", general_midi.program(at))),
        (
            "routes",
            format!(
                "{:?}",
                general_midi
                    .universal_receiver()
                    .controller_destinations(at)
            ),
        ),
        ("pitch", format!("{:?}", lower.channel_pitch(at))),
        ("source", format!("{:?}", notes.portamento_source(at))),
    ] {
        read.push((name.to_owned(), value));
    }
    read
}

/// Every Channel of `successor` reads as `original`'s, the zones are the same, and a note
/// struck on each sounds the same.
fn assert_same(successor: &mut Rig, original: &mut Rig, case: &str) {
    for on in 0..16 {
        for (now, then) in reading(successor, on)
            .into_iter()
            .zip(reading(original, on))
        {
            assert_eq!(now, then, "channel {on}, {case}");
        }
    }
    assert_eq!(
        successor.receiver.zones().layout(),
        original.receiver.zones().layout(),
        "{case}"
    );
    for on in 0..16 {
        let of = |rig: &mut Rig| {
            let id = 1000 + u32::from(on);
            let voice = ChannelVoice::note_on(key(60), tutti_ump::midi2::Velocity::CENTER);
            rig.receiver.receive(channel(on), voice, id, |_| None);
            let read = (
                rig.pitch(id),
                rig.receiver.expression(id),
                rig.receiver.routed_control(id),
            );
            rig.receiver.end(id);
            read
        };
        assert_eq!(of(successor), of(original), "note on {on}, {case}");
    }
}

/// A fresh receiver fed the chase of one that read `steps` reads as it does.
fn assert_replays(steps: &[Step], case: &str) {
    let mut original = after(steps);
    let mut successor = successor_of(&original.receiver);
    assert_same(&mut successor, &mut original, case);
}

/// A Member Channel told the value a Channel starts at, while its Manager Channel's is
/// another, chases at that value.
///
/// Spec: m1-100/rx/joining-channel-manager-state
#[test]
fn a_member_back_at_the_default_is_chased_back_to_it() {
    let steps = [Step::Voice(0, cc(7, 40)), Step::Voice(2, cc(7, 100))];
    assert_replays(&steps, "Channel Volume");
    let successor = successor_of(&after(&steps).receiver);
    assert_eq!(
        successor
            .state(2)
            .controller(ControllerNumber::CHANNEL_VOLUME),
        ControlValue::from(u7(100))
    );
}

/// A Member Channel's program that is not its Manager Channel's, taken in Mode 4, is chased
/// while the zone is in Mode 3.
#[test]
fn a_member_program_is_chased_through_mode_4() {
    assert_replays(
        &[
            Step::Voice(1, cc(126, 0)),
            Step::Voice(3, program(48)),
            Step::Voice(1, cc(127, 0)),
        ],
        "Mode 3 again",
    );
}

/// What a successor's routings return to the default on the way is written again.
#[test]
fn a_routing_replaced_in_the_chase_loses_no_value() {
    assert_replays(
        &[route(0, 1), route(1, 71), Step::Voice(1, cc(1, 1))],
        "a Member Channel routes another than its Manager Channel",
    );
    assert_replays(
        &[
            Step::Voice(0, cc(33, 64)),
            Step::Voice(0, cc(64, 100)),
            route(2, 64),
            route(0, 1),
        ],
        "a Member Channel routes what its Manager Channel does, after a pedal",
    );
    assert_replays(
        &[Step::Voice(0, cc(65, 1)), Step::Voice(2, cc(121, 0))],
        "Reset All Controllers leaves a switch where it is",
    );
}

/// A pedal that only routings set apart from the Manager Channel's is chased as it is.
#[test]
fn a_member_pedal_apart_from_its_managers_is_chased() {
    assert_replays(&[route(5, 64), Step::Voice(0, cc(64, 64))], "routed");
    assert_replays(
        &[
            Step::Zone(0, 15),
            route(9, 64),
            Step::Voice(0, cc(64, 100)),
            route(2, 64),
        ],
        "routed up beside one routed down",
    );
    assert_replays(
        &[Step::Voice(0, cc(64, 40)), route(3, 64), route(3, 1)],
        "returned to the default by another routing",
    );
    let mut again = vec![
        route(1, 64),
        Step::Voice(0, cc(64, 100)),
        route(0, 71),
        route(1, 64),
    ];
    assert_replays(&again, "routed again");
    again.push(Step::Voice(0, cc(1, 127)));
    assert_replays(&again, "routed again, then modulated");
}

/// The timbre a routed CC 74 leaves is chased past a System On and past a routing replaced.
#[test]
fn the_timbre_a_routed_channel_keeps_is_chased() {
    assert_replays(&[Step::Voice(0, cc(74, 40)), route(0, 74)], "manager");
    assert_replays(
        &[
            route(2, 64),
            Step::Voice(2, cc(74, 1)),
            Step::Voice(0, cc(64, 40)),
            route(0, 74),
        ],
        "member",
    );
}

/// A pedal that the Manager Channel routes is chased to every Channel of its zone as it is
/// there.
#[test]
fn a_pedal_the_manager_channel_routes_is_chased() {
    let empty = |on, controller| routing(route_nowhere(on, controller));
    assert_replays(
        &[route(2, 66), Step::Voice(0, cc(66, 40))],
        "lifted, before a Member Channel routes it",
    );
    assert_replays(
        &[Step::Voice(2, cc(65, 64)), route(0, 65)],
        "the Portamento switch of a Member Channel",
    );
    assert_replays(
        &[
            Step::Zone(15, 9),
            route(14, 64),
            Step::Voice(15, cc(64, 64)),
        ],
        "its position",
    );
    assert_replays(
        &[
            empty(0, 66),
            route(5, 7),
            Step::Voice(0, cc(66, 40)),
            route(0, 74),
        ],
        "kept by a Member Channel after the Manager Channel routed another",
    );
    assert_replays(
        &[
            route(0, 67),
            route(2, 65),
            Step::Voice(0, cc(67, 40)),
            empty(0, 65),
            route(0, 67),
        ],
        "kept, and routed again",
    );
    assert_replays(
        &[
            Step::Voice(1, cc(39, 64)),
            empty(0, 69),
            Step::Voice(0, cc(69, 64)),
            route(1, 7),
        ],
        "returned to the default on a Member Channel",
    );
    assert_replays(
        &[
            Step::Voice(0, cc(66, 1)),
            empty(2, 66),
            Step::Voice(0, cc(67, 127)),
            Step::Voice(0, cc(69, 64)),
            route(0, 67),
            route(1, 69),
        ],
        "returned on one Channel and given on another",
    );
    assert_replays(
        &[Step::Voice(2, cc(48, 1)), empty(0, 65)],
        "a controller of the Member Channel's own beside it",
    );
}

/// Whatever a receiver read, among it a Member Channel told the value a Channel starts at
/// while its Manager Channel's is another, a fresh receiver fed its chase reads the same on
/// every Channel.
///
/// Spec: m1-100/rx/joining-channel-manager-state
#[test]
fn a_fresh_receiver_fed_the_chase_reads_as_the_original_after_any_messages() {
    for seed in 0..600 {
        let mut random = Random(seed);
        let steps: Vec<Step> = (0..50).map(|_| step(&mut random)).collect();
        assert_replays(&steps, &format!("seed {seed}: {steps:#?}"));
    }
}

/// Two Member Channels route two pedals, and each needs a value of the other's that the
/// other's routing would overwrite if each pedal were rebuilt on its own.
#[test]
fn two_member_channels_keep_a_pedal_each() {
    assert_replays(
        &[
            routing(route_nowhere(2, 66)),
            Step::Voice(0, cc(66, 1)),
            Step::Voice(0, cc(69, 40)),
            route(0, 69),
            route(1, 66),
        ],
        "routings of CC 66 and CC 69",
    );
}

/// Over long histories every Channel has routed and returned its pedals many times, and the
/// chase rebuilds what is left of them.
#[test]
fn a_fresh_receiver_fed_the_chase_reads_as_the_original_after_long_histories() {
    // The history of seed 35436 ends with two Member Channels keeping a pedal each.
    for seed in (0..100).chain([35436]) {
        let mut random = Random(seed);
        let steps: Vec<Step> = (0..180).map(|_| step(&mut random)).collect();
        assert_replays(&steps, &format!("seed {seed}: {steps:#?}"));
    }
}

/// A step of a history that is mostly pedals and their routings, on a few Channels.
fn pedal_step(random: &mut Random) -> Step {
    let on = |random: &mut Random| random.pick(&[0, 0, 0, 1, 2, 3, 4, 5, 9, 15]);
    let pedals = [64, 66, 67, 69, 64, 66, 67, 69, 65, 68, 74, 1, 3, 71, 7];
    match random.below(40) {
        0 => Step::Zone(0, random.pick(&[0, 2, 5, 7, 15])),
        1 => Step::Zone(15, random.pick(&[0, 3, 9])),
        2 if random.below(3) == 0 => Step::Universal(Box::new(system(random))),
        2..=18 => {
            let controller = random.pick(&pedals);
            let on = on(random);
            if random.below(5) == 0 {
                routing(route_nowhere(on, controller))
            } else {
                route(on, controller)
            }
        }
        19 => Step::Voice(on(random), cc(121, 0)),
        _ => {
            let controller = random.pick(&pedals);
            let value = random.pick(&[0, 1, 40, 64, 100, 127]);
            Step::Voice(on(random), cc(controller, value))
        }
    }
}

/// Histories dense in pedals and routings: lifted and pressed values apart from the zone's on
/// several Channels, what either Channel returned to a default, and Manager Channel routings
/// among them.
#[test]
fn a_fresh_receiver_fed_the_chase_reads_as_the_original_after_pedal_histories() {
    for seed in 0..300 {
        let mut random = Random(seed);
        let length = 12 + usize::try_from(seed % 4).unwrap() * 60;
        let steps: Vec<Step> = (0..length).map(|_| pedal_step(&mut random)).collect();
        assert_replays(&steps, &format!("seed {seed}: {steps:#?}"));
    }
}

/// A Member Channel that routes what its Manager Channel does, returns another pedal past
/// that routing and keeps a lifted value is told the lift again before any Channel returns
/// it, so it overwrites no other Channel's default.
#[test]
fn a_lift_is_told_again_before_a_channel_returns_it() {
    let empty = |on, controller| routing(route_nowhere(on, controller));
    assert_replays(
        &[
            empty(0, 64),
            empty(1, 66),
            Step::Voice(0, cc(64, 40)),
            empty(2, 66),
            empty(2, 64),
            empty(3, 66),
            Step::Voice(0, cc(66, 64)),
            empty(1, 64),
            Step::Voice(0, cc(64, 100)),
        ],
        "one Channel keeps the lift, another a default",
    );
}

/// A Member Channel that routes what its Manager Channel does, past that routing, keeps the
/// value of its own that the routing shields, a controller's or the third dimension.
#[test]
fn a_member_keeps_its_own_value_of_what_its_manager_routes() {
    for controller in [1, 74] {
        assert_replays(
            &[
                route(0, controller),
                routing(route_nowhere(2, 64)),
                Step::Voice(2, cc(controller, 40)),
                route(1, 64),
                Step::Voice(0, cc(64, 64)),
                route(2, controller),
            ],
            &format!("CC {controller}"),
        );
    }
}

/// A lifted value a Member Channel keeps apart is taken before any value down of its pedal,
/// which the other Channels then take: no routing shields from a lift.
#[test]
fn a_lifted_value_is_taken_before_any_value_down() {
    assert_replays(
        &[
            Step::Voice(0, cc(64, 40)),
            routing(route_nowhere(2, 64)),
            Step::Voice(0, cc(64, 100)),
            routing(route_nowhere(0, 64)),
        ],
        "one Channel keeps the lift, the others the value down",
    );
}
