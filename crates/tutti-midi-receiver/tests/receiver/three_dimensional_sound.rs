//! The 3D Sound Controllers of a channel (RP-049).

use core::ops::ControlFlow;

use tutti_midi_receiver::midi1::parameter_number::three_dimensional_sound::{Parameter, Value};
use tutti_midi_receiver::{ChaseCursor, Checkpoint, ResetList, ResetLists, ResetValues, Unlisted};
use tutti_midi1::channel_voice as midi1_voice;
use tutti_ump::Message;
use tutti_ump::stream::Protocol;
use tutti_units::{ArcDegrees, Azimuth, Db};

use super::*;

/// Feeds `message` as MIDI 1.0 input on channel 1.
fn feed(receiver: &mut Receiver<u32>, message: midi1_voice::Message) {
    if let Some(message) = receiver.translate(channel(1), message) {
        receiver.receive(channel(1), message, 1, |_| None);
    }
}

fn control(number: u8, value: u8) -> midi1_voice::Message {
    let number = ControllerNumber::new(number).unwrap();
    midi1_voice::Message::control_change(number, U7::new(value).unwrap())
}

fn set(receiver: &mut Receiver<u32>, value: Value) {
    for message in value.messages() {
        feed(receiver, message);
    }
}

fn read(receiver: &Receiver<u32>, parameter: Parameter) -> Value {
    receiver.three_dimensional_sound(channel(1), parameter)
}

/// A value of each parameter that is not its default.
fn moved() -> [Value; 9] {
    Parameter::ALL.map(|parameter| {
        let data = tutti_midi1::parameter_number::DataEntry::new(
            U7::new(0x10).unwrap(),
            U7::new(0x20).unwrap(),
        );
        Value::from_data_entry(parameter, data)
    })
}

/// Asserts that each parameter reads the default RP-049 gives its data.
fn assert_defaults(receiver: &Receiver<u32>) {
    let near = |got: f64, wanted: f64| assert!((got - wanted).abs() < 0.02, "{got} {wanted}");
    for parameter in Parameter::ALL {
        match read(receiver, parameter) {
            // 40 00, straight ahead and level.
            Value::Azimuth(azimuth) => near(azimuth.get(), 0.0),
            Value::Elevation(angle) | Value::RollAngle(angle) => near(angle.get(), 0.0),
            // 7F 7F.
            Value::Gain(gain) => near(gain.get(), 0.0),
            // 00 10 is 16 of 16384.
            Value::DistanceRatio(ratio) => assert_eq!(ratio.get(), 16.0 / 16_384.0),
            // 7F 7F means the whole 1000 units.
            Value::MaximumDistance(distance) => assert_eq!(distance.get(), 1_000.0),
            // 51 0F.
            Value::GainAtMaximumDistance(gain) => near(gain.get(), -60.0),
            // 00 10, one step above the same share: about 0.001.
            Value::ReferenceDistanceRatio(ratio) => assert_eq!(ratio.get(), 17.0 / 16_384.0),
            // 4A 55.
            Value::PanSpreadAngle(angle) => near(angle.get(), 30.0),
        }
    }
}

/// Spec: rp-049/p.4#3, rp-049/p.4#6, rp-049/p.5#3, rp-049/p.5#7, rp-049/p.6#3, rp-049/p.6#5,
/// rp-049/p.6#7, rp-049/p.7#2, rp-049/p.7#4
#[test]
fn a_channel_told_nothing_reads_the_defaults() {
    assert_defaults(&Rig::new(POLY).receiver);
}

/// Spec: rp-049/p.2#2
#[test]
fn a_3d_value_is_kept_apart_from_the_controls_it_works_with() {
    let mut rig = Rig::new(POLY);
    let receiver = &mut rig.receiver;
    for (number, value) in [(7, 90), (10, 20), (11, 80)] {
        feed(receiver, control(number, value));
    }
    let controls = |receiver: &Receiver<u32>| {
        let channel = receiver.channel(channel(1));
        [7, 10, 11].map(|number| channel.controller(ControllerNumber::new(number).unwrap()))
    };
    let before = controls(receiver);
    let pitch = receiver.channel_pitch(channel(1));
    let values = [
        Value::Azimuth(Azimuth::new(90.0)),
        Value::Gain(Db::new(-6.0)),
        Value::PanSpreadAngle(ArcDegrees::new(90.0)),
    ];
    for value in values {
        set(receiver, value);
        assert_eq!(read(receiver, value.parameter()), value);
    }
    assert_eq!(controls(receiver), before);
    assert_eq!(receiver.channel_pitch(channel(1)), pitch);
}

/// Spec: rp-049/p.3#5
#[test]
fn a_lone_lsb_joins_the_msb_kept_for_its_parameter() {
    let mut rig = Rig::new(POLY);
    let receiver = &mut rig.receiver;
    let select = |receiver: &mut Receiver<u32>, parameter: Parameter| {
        feed(receiver, control(101, 0x3D));
        feed(receiver, control(100, parameter.rpn().index().get()));
    };
    select(receiver, Parameter::Azimuth);
    feed(receiver, control(6, 0x60));
    feed(receiver, control(38, 0));
    select(receiver, Parameter::Elevation);
    feed(receiver, control(6, 0x10));
    feed(receiver, control(38, 0));
    select(receiver, Parameter::Azimuth);
    feed(receiver, control(38, 0x40));
    let data = tutti_midi1::parameter_number::DataEntry::new(
        U7::new(0x60).unwrap(),
        U7::new(0x40).unwrap(),
    );
    let wanted = Value::from_data_entry(Parameter::Azimuth, data);
    assert_eq!(read(receiver, Parameter::Azimuth), wanted);
}

/// Spec: rp-049/p.3#7
#[test]
fn reset_all_controllers_returns_every_3d_value_to_its_default() {
    let mut rig = Rig::new(POLY);
    for value in moved() {
        set(&mut rig.receiver, value);
        assert_eq!(read(&rig.receiver, value.parameter()), value);
    }
    feed(&mut rig.receiver, control(121, 0));
    assert_defaults(&rig.receiver);
}

/// A target told a 3D value the source never was goes back to the default, and keeps a
/// parameter no specification gives a default.
#[test]
fn a_chase_writes_the_default_of_a_parameter_the_source_was_not_told() {
    for protocol in [Protocol::Midi1, Protocol::Midi2] {
        for to_start in [false, true] {
            let what = format!("{protocol:?} {to_start}");
            let config = Config {
                reads_nrpn: true,
                ..POLY
            };
            let source = Rig::new(config);
            let mut target = Rig::new(config);
            let mut told = Checkpoint::new(config);
            let own = [
                control(99, 3),
                control(98, 4),
                control(6, 5),
                control(38, 6),
            ];
            let sent = moved().into_iter().flat_map(Value::messages).chain(own);
            for message in sent {
                feed(&mut target.receiver, message);
                if let Some(message) = told.translate(channel(1), message) {
                    told.record_sent(channel(1), message);
                }
            }
            let mut packets = Vec::new();
            let mut cursor = ChaseCursor::new(protocol);
            let emit = |packet| {
                packets.push(packet);
                ControlFlow::Continue(())
            };
            let done = if to_start {
                source
                    .receiver
                    .chase_to_start_paced(&mut told, &mut cursor, emit)
            } else {
                source.receiver.chase_paced(&mut told, &mut cursor, emit)
            };
            assert_eq!(done, Ok(ControlFlow::Continue(())), "{what}");
            for packet in packets {
                match packet.decode() {
                    Ok(Message::Midi1ChannelVoice(_, message)) => {
                        feed(&mut target.receiver, message);
                    }
                    Ok(Message::Midi2ChannelVoice(address, message)) => {
                        target
                            .receiver
                            .receive(address.channel, message, 1, |_| None);
                    }
                    other => panic!("{other:?}"),
                }
            }
            assert_defaults(&target.receiver);
            let mut kept = target.receiver.parameters(channel(1));
            assert!(
                kept.any(|(parameter, _)| parameter.nrpn().is_some()),
                "{what}"
            );
        }
    }
}

/// A target told several parameters, some the source has too, and what says so of it.
fn heard_elsewhere() -> (Rig, Checkpoint) {
    let mut target = Rig::new(Config {
        reads_nrpn: true,
        ..POLY
    });
    let mut told = Checkpoint::new(Config {
        reads_nrpn: true,
        ..POLY
    });
    let values = [
        Value::Azimuth(Azimuth::new(90.0)),
        Value::Gain(Db::new(-6.0)),
        Value::PanSpreadAngle(ArcDegrees::new(90.0)),
    ];
    let own = [
        control(99, 3),
        control(98, 4),
        control(6, 5),
        control(38, 6),
    ];
    for message in values.into_iter().flat_map(Value::messages).chain(own) {
        feed(&mut target.receiver, message);
        if let Some(message) = told.translate(channel(1), message) {
            told.record_sent(channel(1), message);
        }
    }
    (target, told)
}

/// A chase that stops after every message hands out what an unbroken one does, between two
/// receivers and to the start, with parameters on both ends.
#[test]
fn a_chase_stopped_at_every_message_hands_out_what_an_unbroken_one_does() {
    let mut source = Rig::new(Config {
        reads_nrpn: true,
        ..POLY
    });
    let values = [
        Value::Elevation(ArcDegrees::new(45.0)),
        Value::PanSpreadAngle(ArcDegrees::new(45.0)),
    ];
    let own = [
        control(99, 3),
        control(98, 9),
        control(6, 1),
        control(38, 2),
    ];
    for message in values.into_iter().flat_map(Value::messages).chain(own) {
        feed(&mut source.receiver, message);
    }
    for protocol in [Protocol::Midi1, Protocol::Midi2] {
        for to_start in [false, true] {
            let what = format!("{protocol:?} {to_start}");
            let run = |stop: bool| {
                let (mut target, mut told) = heard_elsewhere();
                let mut cursor = ChaseCursor::new(protocol);
                let mut packets = Vec::new();
                loop {
                    let emit = |packet| {
                        packets.push(packet);
                        if stop {
                            ControlFlow::Break(())
                        } else {
                            ControlFlow::Continue(())
                        }
                    };
                    let flow = if to_start {
                        source
                            .receiver
                            .chase_to_start_paced(&mut told, &mut cursor, emit)
                    } else {
                        source.receiver.chase_paced(&mut told, &mut cursor, emit)
                    };
                    if flow == Ok(ControlFlow::Continue(())) {
                        break;
                    }
                }
                for packet in &packets {
                    match packet.decode() {
                        Ok(Message::Midi1ChannelVoice(_, message)) => {
                            feed(&mut target.receiver, message);
                        }
                        Ok(Message::Midi2ChannelVoice(address, message)) => {
                            target
                                .receiver
                                .receive(address.channel, message, 1, |_| None);
                        }
                        other => panic!("{other:?}"),
                    }
                }
                (packets, target)
            };
            let (whole, _) = run(false);
            let (stopped, target) = run(true);
            assert_eq!(stopped, whole, "{what}");
            // A default before the source's own numbers, and one between them.
            for parameter in [Parameter::Azimuth, Parameter::Gain] {
                let wanted = read(&Rig::new(POLY).receiver, parameter);
                assert_eq!(read(&target.receiver, parameter), wanted, "{what}");
            }
        }
    }
}

/// A list that covers what it does not name and resets on no value of the message keeps the 3D
/// Sound Controllers with the rest; on its own value they go to their defaults.
#[test]
fn a_reset_a_list_keeps_everything_on_keeps_the_3d_values() {
    static EVERYTHING: ResetList = ResetList {
        controllers: &[],
        parameters: &[],
        settings: &[],
        unlisted: Unlisted::Start,
        values: ResetValues::Max,
    };
    let mut rig = Rig::new(POLY);
    let mut lists = ResetLists::NONE;
    lists.push(&EVERYTHING).unwrap();
    rig.receiver.set_reset_lists(channel(1), lists);
    let value = Value::Azimuth(Azimuth::new(90.0));
    set(&mut rig.receiver, value);
    feed(&mut rig.receiver, control(121, 0));
    assert_eq!(read(&rig.receiver, Parameter::Azimuth), value);
    feed(&mut rig.receiver, control(121, 127));
    assert_eq!(
        read(&rig.receiver, Parameter::Azimuth),
        Value::Azimuth(Azimuth::new(0.0))
    );
}
