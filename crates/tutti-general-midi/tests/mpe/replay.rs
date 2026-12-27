//! A fresh receiver fed the chase reads what the original does: after named sequences and
//! after fixed-seed ones, short and long.

use core::ops::ControlFlow;

use tutti_general_midi::mpe::{ChaseCursor, Receiver};
use tutti_midi1::MidiChannel;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{Cents, PitchBendSensitivity};
use tutti_midi1::parameter_number::{Nrpn, Rpn};
use tutti_mpe::zone::{Configuration, Kind, MemberCount};
use tutti_mpe::{Layout, Zone, Zones, mcm};
use tutti_ump::midi2::{Bank, BendValue, ChannelVoice, ControlValue};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;
use tutti_ump::{Group, Message, Ump};
use tutti_universal_sysex::controller_destination_setting::{
    self as setting, ControlChange, ControlSource, ControlledParameter, Destination, Ranges,
};
use tutti_universal_sysex::{DeviceId, Universal, gm, universal};

use crate::support::*;

/// A linear congruential generator.
pub(crate) struct Random(pub(crate) u64);

impl Random {
    pub(crate) fn below(&mut self, below: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % below
    }

    pub(crate) fn pick<T: Copy>(&mut self, of: &[T]) -> T {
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
pub(crate) enum Step {
    /// An MPE Configuration Message on a Manager Channel, for so many Member Channels.
    Zone(u8, u8),
    Universal(Box<Universal>),
    Voice(u8, ChannelVoice),
}

pub(crate) fn step(random: &mut Random) -> Step {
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

/// Gives `rig` one step.
pub(crate) fn play<L: Layout>(rig: &mut Rig<L>, step: &Step) {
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

/// A Lower Zone of five Member Channels that has read `steps`.
fn after(steps: &[Step]) -> Rig {
    let mut rig = Rig::lower_zone(5);
    for step in steps {
        play(&mut rig, step);
    }
    rig
}

/// What `rig` reads of channel `on`, each reading with its name.
fn reading<L: Layout>(rig: &Rig<L>, on: u8) -> Vec<(String, String)> {
    let at: MidiChannel = channel(on);
    let general_midi = rig.receiver.general_midi();
    let notes = rig.channel_notes();
    let lower = general_midi.universal_receiver().channel_voice_receiver();
    let mut read: Vec<(String, String)> = (0..128)
        .filter_map(ControllerNumber::new)
        // Events, which no chase replays.
        .filter(|cc| ![84, 88, 96, 97].contains(&cc.get()))
        .map(|cc| {
            (
                format!("cc{}", cc.get()),
                // As it acts: a routed controller's own value acts nowhere.
                format!(
                    "{:?}",
                    general_midi.universal_receiver().acting_controller(at, cc)
                ),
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
pub(crate) fn assert_same<L: Layout + PartialEq + core::fmt::Debug>(
    successor: &mut Rig<L>,
    original: &mut Rig<L>,
    case: &str,
) {
    for on in 0..16 {
        for (now, then) in reading(successor, on)
            .into_iter()
            .zip(reading(original, on))
        {
            assert_eq!(now, then, "channel {on}, {case}");
        }
    }
    assert_sounds_same(successor, original, case);
}

/// Whether `routing` is one that only puts a routing away.
fn put_away(routing: ControlChange) -> bool {
    routing.ranges == Ranges::default() && [3, 9, 14, 15, 20].contains(&routing.controller.get())
}

/// What `rig` reads of channel `on` that a target with a history can be brought to: a
/// portamento source is taken by the next note and no message takes it back, and no message
/// removes a routing, which a walk puts away on an undefined controller with no destination.
fn reached<L: Layout>(rig: &Rig<L>, wanted: &Rig<L>, on: u8) -> Vec<(String, String)> {
    let universal = |rig: &Rig<L>| {
        let general_midi = rig.receiver.general_midi();
        general_midi
            .universal_receiver()
            .controller_destinations(channel(on))
    };
    let mut routing = universal(rig);
    if universal(wanted).control_change.is_none() && routing.control_change.is_some_and(put_away) {
        routing.control_change = None;
    }
    let none = wanted
        .channel_notes()
        .portamento_source(channel(on))
        .is_none();
    reading(rig, on)
        .into_iter()
        .filter(|(name, _)| !(none && name == "source"))
        .map(|(name, value)| match name.as_str() {
            "routes" => (name, format!("{routing:?}")),
            _ => (name, value),
        })
        .collect()
}

/// [`assert_same`] for a target that had a history of its own.
fn assert_brought<L: Layout + PartialEq + core::fmt::Debug>(
    target: &mut Rig<L>,
    wanted: &mut Rig<L>,
    case: &str,
) {
    for on in 0..16 {
        for (now, then) in reached(target, wanted, on)
            .into_iter()
            .zip(reached(wanted, wanted, on))
        {
            assert_eq!(now, then, "channel {on}, {case}");
        }
    }
    assert_sounds_same(target, wanted, case);
}

fn assert_sounds_same<L: Layout + PartialEq + core::fmt::Debug>(
    successor: &mut Rig<L>,
    original: &mut Rig<L>,
    case: &str,
) {
    assert_eq!(
        successor.receiver.layout(),
        original.receiver.layout(),
        "{case}"
    );
    for on in 0..16 {
        let of = |rig: &mut Rig<L>| {
            let id = 1000 + u32::from(on);
            let voice = ChannelVoice::note_on(key(60), tutti_ump::midi2::Velocity::CENTER);
            rig.receiver.receive(channel(on), voice, id, |_| None);
            let read = (
                rig.pitch(id),
                rig.receiver.expression(id),
                rig.receiver.routed_control(id).filter(|&of| !put_away(of)),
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
    let mut successor = original.successor(config());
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
    let successor = after(&steps).successor(config());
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

/// Feeds `rig` a packet of a chase, as a target reads it.
fn feed<L: Layout>(rig: &mut Rig<L>, reader: &mut universal::Reader, ump: Ump) {
    if let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() {
        rig.receiver.receive(address.channel, voice, 0, |_| None);
    } else if let Some(universal::Received::Message(heard)) = reader.push(ump) {
        rig.receiver.receive_universal(heard);
    }
}

/// Feeds `target` what `walk` writes, asking for a packet at a time, and returns how many
/// there were. `walk` is one call of a paced chase.
fn drive<L: Layout>(
    target: &mut Rig<L>,
    mut walk: impl FnMut(&mut dyn FnMut(Ump) -> ControlFlow<()>) -> ControlFlow<()>,
) -> usize {
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    let mut packets = 0;
    loop {
        let mut one = None;
        let flow = walk(&mut |ump| {
            one = Some(ump);
            ControlFlow::Break(())
        });
        if let Some(ump) = one {
            feed(target, &mut reader, ump);
            packets += 1;
            assert!(packets < 4000, "the walk does not end");
        }
        if flow.is_continue() {
            return packets;
        }
    }
}

fn history(random: &mut Random) -> Vec<Step> {
    let length = random.below(24);
    (0..length).map(|_| step(random)).collect()
}

/// A target that has read one history, its record taken from it, is brought to where a source
/// that has read another is, a packet at a time; a second walk has nothing left to say.
#[test]
fn a_paced_chase_brings_any_target_to_where_the_source_is() {
    for seed in 0..400u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (wanted, had) = (history(&mut random), history(&mut random));
        let (mut source, mut target) = (after(&wanted), after(&had));
        let case = format!("seed {seed}: {wanted:?} over {had:?}");
        let mut told = target.receiver.checkpoint();
        let mut cursor = ChaseCursor::default();
        drive(&mut target, |emit| {
            source
                .receiver
                .chase_paced(&mut told, &mut cursor, emit)
                .unwrap()
        });
        let mut again = ChaseCursor::default();
        let left = drive(&mut target, |emit| {
            source
                .receiver
                .chase_paced(&mut told, &mut again, emit)
                .unwrap()
        });
        assert_eq!(left, 0, "{case}");
        assert_brought(&mut target, &mut source, &case);
    }
}

/// The same back to the start.
#[test]
fn a_paced_chase_to_the_start_leaves_any_target_as_a_fresh_receiver() {
    for seed in 0..600u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let had = history(&mut random);
        let mut target = after(&had);
        let mut fresh = Rig::new(config());
        let case = format!("seed {seed}: {had:?}");
        let mut told = target.receiver.checkpoint();
        let mut cursor = ChaseCursor::default();
        let source = Receiver::<u32>::new(Group::MIN, config());
        drive(&mut target, |emit| {
            source
                .chase_to_start_paced(&mut told, &mut cursor, emit)
                .unwrap()
        });
        assert_brought(&mut target, &mut fresh, &case);
    }
}

/// A MIDI 1.0 target has its values at 7 and 14 bits, and is not told them again: a second walk
/// finds no zone to lift and set again.
#[test]
fn a_second_walk_on_midi_1_0_has_nothing_left_to_say() {
    for seed in 0..400u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (wanted, had) = (history(&mut random), history(&mut random));
        let (source, target) = (after(&wanted), after(&had));
        let mut told = target.receiver.checkpoint();
        let mut walk = || {
            let mut cursor = ChaseCursor::new(Protocol::Midi1);
            let mut packets = 0;
            let _ = source
                .receiver
                .chase_paced(&mut told, &mut cursor, |_| {
                    packets += 1;
                    ControlFlow::Continue(())
                })
                .unwrap();
            packets
        };
        walk();
        assert_eq!(walk(), 0, "seed {seed}: {wanted:?} over {had:?}");
    }
}

/// A Member Channel takes its Bank Select in Mono Mode alone, so the walk puts a Mono Mode zone
/// in that mode before it gives one and gives none to a Poly Mode zone, and a second walk has
/// nothing left to say.
#[test]
fn a_member_channels_bank_select_is_given_once_the_zone_is_monophonic() {
    let mono = ChannelVoice::control_change(ControllerNumber::MONO_MODE_ON, ControlValue::MIN);
    let bank = Some(Bank {
        msb: u7(121),
        lsb: u7(0),
    });
    let program = ChannelVoice::ProgramChange {
        program: u7(0),
        bank,
    };
    let poly = ChannelVoice::control_change(ControllerNumber::POLY_MODE_ON, ControlValue::MIN);
    let monophonic = [Step::Voice(1, mono), Step::Voice(2, program)];
    let polyphonic_again = [
        Step::Voice(1, mono),
        Step::Voice(2, program),
        Step::Voice(1, poly),
    ];
    for steps in [&monophonic[..], &polyphonic_again] {
        let mut source = after(steps);
        let mut target = after(&[]);
        let mut told = target.receiver.checkpoint();
        let mut walk = |target: &mut Rig| {
            let mut cursor = ChaseCursor::new(Protocol::Midi1);
            drive(target, |emit| {
                source
                    .receiver
                    .chase_paced(&mut told, &mut cursor, emit)
                    .unwrap()
            })
        };
        walk(&mut target);
        assert_eq!(walk(&mut target), 0, "{steps:?}");
        assert_brought(&mut target, &mut source, &format!("{steps:?}"));
    }
}

/// Zones a receiver may be initialized with, whose Member Channels may start in Mono Mode.
#[derive(Clone, Copy, Debug)]
struct Started {
    zones: Zones,
    monophonic: bool,
}

/// The same zones: the mode a receiver starts in is read from its initialized layout alone.
impl PartialEq for Started {
    fn eq(&self, other: &Self) -> bool {
        self.zones == other.zones
    }
}

impl Layout for Started {
    fn manager_of(&self, channel: MidiChannel) -> Option<MidiChannel> {
        self.zones.manager_of(channel)
    }

    fn pitch_bend_sensitivity(&self, channel: MidiChannel) -> Option<PitchBendSensitivity> {
        self.zones.pitch_bend_sensitivity(channel)
    }

    fn set_pitch_bend_sensitivity(&mut self, channel: MidiChannel, to: PitchBendSensitivity) {
        self.zones.set_pitch_bend_sensitivity(channel, to);
    }

    fn is_monophonic(&self, manager: MidiChannel) -> bool {
        self.monophonic && self.zones.manager_of(manager) == Some(manager)
    }

    fn mode_switch(&self, channel: MidiChannel, controller: ControllerNumber) -> Option<bool> {
        self.zones.mode_switch(channel, controller)
    }

    fn filter_received(
        &self,
        channel: MidiChannel,
        monophonic: bool,
        voice: ChannelVoice,
    ) -> Option<ChannelVoice> {
        self.zones.filter_received(channel, monophonic, voice)
    }

    fn take_over(&mut self, before: Option<&Self>) {
        self.zones.take_over(before.map(|before| &before.zones));
    }

    fn apply_configuration(current: Option<Self>, message: mcm::Message) -> Option<Option<Self>> {
        let monophonic = current.is_some_and(|current| current.monophonic);
        let zones = Zones::apply_configuration(current.map(|current| current.zones), message)?;
        Some(zones.map(|zones| Self { zones, monophonic }))
    }

    fn configuration_messages(&self) -> [Option<mcm::Message>; 2] {
        self.zones.configuration_messages()
    }

    fn filter_transmitted(
        &self,
        channel: MidiChannel,
        voice: ChannelVoice,
    ) -> Option<ChannelVoice> {
        self.zones.filter_transmitted(channel, voice)
    }
}

/// An initialized layout: none, a Lower Zone, an Upper Zone or both, at the default Pitch Bend
/// Sensitivities or others, its Member Channels in Poly or Mono Mode.
fn initialized(random: &mut Random) -> Option<Started> {
    let other = random.below(2) == 0;
    let of = |semitones| PitchBendSensitivity::new(u7(semitones), Cents::new(0).unwrap());
    let zone = |kind, members| {
        let zone = Zone::from(Configuration::new(kind, MemberCount::new(members).unwrap()));
        match (other, kind) {
            (false, _) => zone,
            (true, Kind::Lower) => zone.with_member_channel_pitch_bend_sensitivity(of(12)),
            (true, Kind::Upper) => zone.with_manager_channel_pitch_bend_sensitivity(of(7)),
        }
    };
    let (lower, upper) = (zone(Kind::Lower, 5), zone(Kind::Upper, 9));
    let zones = match random.below(4) {
        0 => return None,
        1 => Zones::from_zone(lower),
        2 => Zones::from_zone(upper),
        _ => Zones::from_zone(lower).with(upper).unwrap(),
    };
    let monophonic = random.below(3) == 0;
    Some(Started { zones, monophonic })
}

/// A receiver initialized with `layout` that has read `steps`.
fn started(layout: Option<Started>, steps: &[Step]) -> Rig<Started> {
    let mut rig = Rig::initialized(config(), layout);
    for step in steps {
        play(&mut rig, step);
    }
    rig
}

/// With an initialized layout that source and target share, the paced chase brings the target
/// to where the source is, the chase brings a new receiver there, and the walk to the start
/// leaves the target as a new one.
#[test]
fn receivers_that_share_an_initialized_layout_are_chased_and_returned() {
    for seed in 0..150u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let layout = initialized(&mut random);
        let (wanted, had) = (history(&mut random), history(&mut random));
        let case = format!("seed {seed}, {layout:?}: {wanted:?} over {had:?}");

        let mut source = started(layout, &wanted);
        let mut successor = Rig::initialized(config(), layout);
        source.feed_chase(&mut successor);
        assert_same(&mut successor, &mut source, &case);

        let mut target = started(layout, &had);
        let mut told = target.receiver.checkpoint();
        let mut cursor = ChaseCursor::default();
        drive(&mut target, |emit| {
            source
                .receiver
                .chase_paced(&mut told, &mut cursor, emit)
                .unwrap()
        });
        assert_brought(&mut target, &mut source, &format!("paced, {case}"));

        let mut target = started(layout, &had);
        let mut fresh = Rig::initialized(config(), layout);
        let mut told = target.receiver.checkpoint();
        let mut cursor = ChaseCursor::default();
        drive(&mut target, |emit| {
            fresh
                .receiver
                .chase_to_start_paced(&mut told, &mut cursor, emit)
                .unwrap()
        });
        assert_brought(&mut target, &mut fresh, &format!("to the start, {case}"));
    }
}
