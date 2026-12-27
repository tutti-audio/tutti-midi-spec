//! A fresh receiver fed the chase.

use core::ops::ControlFlow;

use tutti_general_midi::channel::Role;
use tutti_general_midi::mpe::{ChaseCursor, Checkpoint, Receiver};
use tutti_general_midi::receiver::{GeneralMidi, InitializedMode, Level2, Modes};
use tutti_midi_receiver::{ChannelItem, ChannelValue, ItemSet};
use tutti_midi1::U7;
use tutti_midi1::channel_voice;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_ump::midi2::ChannelVoice;
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;
use tutti_ump::{Address, Group, Message, Ump};
use tutti_universal_sysex::controller_destination_setting::{
    self as setting, ControlSource, ControlledParameter, Destination,
};
use tutti_universal_sysex::tuning::{
    FrequencyData, KeyChange, KeyChanges, NonRealTime, SingleNoteTuningChangeBank,
};
use tutti_universal_sysex::{DeviceId, Universal, device_control, gm, universal};

use crate::support::*;

fn packets(rig: &Rig) -> Vec<Ump> {
    let mut packets = Vec::new();
    rig.receiver.chase(|ump| packets.push(ump));
    packets
}

/// A change of key 64 of tuning program 1 of bank 0 to the pitch of key 67.
fn one_key_of_program_1() -> NonRealTime {
    let mut changes = KeyChanges::new();
    let change = KeyChange {
        key: NoteNumber::new(64).unwrap(),
        frequency: FrequencyData::equal_tempered(NoteNumber::new(67).unwrap()),
    };
    changes.push_within_capacity(change).unwrap();
    NonRealTime::SingleNoteTuningChangeWithBank(SingleNoteTuningChangeBank {
        bank: U7::MIN,
        program: u7(1),
        changes,
    })
}

/// The chase of a zone of 14 Member Channels with every controller, value, routing and tuning
/// set, and of the channel outside it, is within what
/// [`Receiver::chase_messages`] allows.
#[test]
fn a_full_zones_chase_is_within_its_bound() {
    let mut rig = Rig::lower_zone(14);
    for on in 0..16 {
        for number in 0..120 {
            rig.send(on, control_change(number, 100));
        }
        rig.send(on, channel_voice::Message::ProgramChange(u7(5)));
        rig.send(on, bend(0x3000));
        rig.send(on, pressure(90));
    }
    for on in 0..16 {
        for source in [
            ControlSource::ChannelPressure,
            ControlSource::PolyKeyPressure,
            ControlSource::ControlChange(setting::ControllerNumber::new(16).unwrap()),
        ] {
            let pitch = Destination {
                parameter: MaybeReserved::Value(ControlledParameter::Pitch),
                range: u7(0x4C),
            };
            let message = setting::Message::new(source, channel(on))
                .with_destination(pitch)
                .unwrap();
            let message = universal::RealTime::ControllerDestinationSetting(message);
            rig.universal(Universal::RealTime(message));
        }
    }
    rig.universal(real_time(device_control::Message::MasterCoarseTuning(u7(
        0x42,
    ))));
    let chased = packets(&rig).len();
    let bound = Receiver::<u32>::chase_messages(&config());
    assert!(chased > 16 * 100, "{chased}");
    assert!(chased <= bound, "{chased} of {bound}");
}

/// A tuning program no channel selects is the last of the chase: the zone, a Member Channel's
/// own bend and routing among it, is where the original has it before the first packet of it.
#[test]
fn an_unselected_tuning_program_comes_after_the_zone() {
    let mut original = Rig::lower_zone(5);
    original.send(2, bend(0x3000));
    let pitch = Destination {
        parameter: MaybeReserved::Value(ControlledParameter::Pitch),
        range: u7(0x4C),
    };
    let routing = setting::Message::new(ControlSource::ChannelPressure, channel(2))
        .with_destination(pitch)
        .unwrap();
    original.universal(Universal::RealTime(
        universal::RealTime::ControllerDestinationSetting(routing),
    ));
    let mut changes = KeyChanges::new();
    let change = KeyChange {
        key: NoteNumber::new(64).unwrap(),
        frequency: FrequencyData::equal_tempered(NoteNumber::new(67).unwrap()),
    };
    changes.push_within_capacity(change).unwrap();
    let program = u7(1);
    let stored = NonRealTime::SingleNoteTuningChangeWithBank(SingleNoteTuningChangeBank {
        bank: U7::MIN,
        program,
        changes,
    });
    original.universal(Universal::NonRealTime(
        universal::NonRealTime::MidiTuningStandard(stored),
    ));

    let offset = |of: &Rig| {
        let general_midi = of.receiver.general_midi();
        let tuning = general_midi.universal_receiver().tuning();
        let key = NoteNumber::new(64).unwrap();
        tuning.program_offset(U7::MIN, program, key).get()
    };
    let chased = packets(&original);
    let mut successor = Rig::new(config());
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    let mut first = 0;
    let mut stored_from = None;
    for (at, &ump) in chased.iter().enumerate() {
        if let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() {
            successor
                .receiver
                .receive(address.channel, voice, 0, |_| None);
            first = at + 1;
        } else if let Some(universal::Received::Message(heard)) = reader.push(ump) {
            successor.receiver.receive_universal(heard);
            if stored_from.is_none() && offset(&successor) != 0.0 {
                stored_from = Some(first);
            }
            first = at + 1;
        }
    }
    assert_eq!(offset(&successor), 3.0);
    let stored_from = stored_from.unwrap();

    let mut before = Rig::new(config());
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    for &ump in &chased[..stored_from] {
        if let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() {
            before.receiver.receive(address.channel, voice, 0, |_| None);
        } else if let Some(universal::Received::Message(heard)) = reader.push(ump) {
            before.receiver.receive_universal(heard);
        }
    }
    assert_eq!(before.receiver.layout(), original.receiver.layout());
    for on in 0..16 {
        assert_eq!(before.differs(on, &original, on), ItemSet::EMPTY, "{on}");
        let routes = |of: &Rig| {
            let general_midi = of.receiver.general_midi();
            let universal = general_midi.universal_receiver();
            universal.controller_destinations(channel(on))
        };
        assert_eq!(routes(&before), routes(&original), "{on}");
    }
}

/// A cursor without the unselected tuning programs ends where notes may start, and a second,
/// whole one then writes those programs alone, though the source and the target were both sent
/// a Control Change and a Program Change in between.
#[test]
fn the_unselected_programs_go_by_a_second_walk_while_you_play() {
    let mut original = Rig::lower_zone(5);
    original.send(2, bend(0x3000));
    original.universal(Universal::NonRealTime(
        universal::NonRealTime::MidiTuningStandard(one_key_of_program_1()),
    ));
    let mut told = Checkpoint::new(config());
    let mut successor = Rig::new(config());
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    let mut walk = |original: &Rig, told: &mut Checkpoint, successor: &mut Rig, cursor| {
        let mut cursor: ChaseCursor = cursor;
        let mut written = Vec::new();
        let done = original.receiver.chase_paced(told, &mut cursor, |ump| {
            written.push(ump);
            ControlFlow::Continue(())
        });
        assert_eq!(done, Ok(ControlFlow::Continue(())));
        for &ump in &written {
            if let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() {
                successor
                    .receiver
                    .receive(address.channel, voice, 0, |_| None);
            } else if let Some(universal::Received::Message(heard)) = reader.push(ump) {
                successor.receiver.receive_universal(heard);
            }
        }
        written
    };
    let offset = |of: &Rig| {
        let tuning = of.receiver.general_midi().universal_receiver().tuning();
        tuning
            .program_offset(U7::MIN, u7(1), NoteNumber::new(64).unwrap())
            .get()
    };

    let first = ChaseCursor::default().without_unselected_tuning();
    walk(&original, &mut told, &mut successor, first);
    assert_eq!(offset(&successor), 0.0);
    for on in 0..16 {
        assert_eq!(successor.differs(on, &original, on), ItemSet::EMPTY, "{on}");
    }

    let volume = ControllerNumber::CHANNEL_VOLUME;
    for voice in [
        ChannelVoice::control_change(volume, u7(33).into()),
        ChannelVoice::ProgramChange {
            program: u7(12),
            bank: None,
        },
    ] {
        for rig in [&mut original, &mut successor] {
            rig.receiver.receive(channel(15), voice, 0, |_| None);
        }
        told.record_sent(channel(15), voice);
    }

    let second = walk(&original, &mut told, &mut successor, ChaseCursor::default());
    assert!(!second.is_empty());
    for ump in second {
        assert!(matches!(ump.decode(), Ok(Message::SysEx7(..))), "{ump:?}");
    }
    assert_eq!(offset(&successor), 3.0);
    assert_eq!(successor.differs(15, &original, 15), ItemSet::EMPTY);
}

/// A fresh receiver fed the chase has the zones, the mode, the sensitivities, what the Manager
/// Channel gave every channel and what each Member Channel has of its own, and the channels in
/// no zone: a note struck on each sounds as on the original, and it chases the same packets.
#[test]
fn a_fresh_receiver_fed_the_chase_is_as_the_original() {
    let mut original = Rig::lower_zone(5);
    original.configure(15, 3);
    original.registered(2, 0, 24);
    original.send(1, control_change(126, 1));
    for (on, message) in [
        (0, control_change(7, 40)),
        (0, control_change(64, 127)),
        (2, control_change(121, 0)),
        (3, control_change(7, 99)),
        (0, bend(0x3FFF)),
        (2, bend(0x0000)),
        (3, pressure(77)),
        (15, control_change(74, 100)),
        (7, control_change(7, 90)),
        (7, bend(0x3000)),
    ] {
        original.send(on, message);
    }
    let chased = packets(&original);
    assert!(chased.len() <= tutti_general_midi::mpe::Receiver::<u32>::chase_messages(&config()));
    let mut successor = Rig::new(config());
    for ump in &chased {
        match ump.decode() {
            Ok(Message::Midi2ChannelVoice(address, voice)) => {
                successor
                    .receiver
                    .receive(address.channel, voice, 0, |_| None);
            }
            _ => panic!("{ump:?}"),
        }
    }
    for on in 0..16 {
        assert_eq!(
            successor.differs(on, &original, on),
            ItemSet::EMPTY,
            "channel {on}"
        );
    }
    for rig in [&mut original, &mut successor] {
        assert!(rig.channel_notes().is_damper_down(channel(1)));
    }
    let strike = |rig: &mut Rig| {
        [(2, 60), (3, 60), (14, 60), (7, 60)].map(|(on, number)| {
            let id = rig.strike(on, number);
            (rig.pitch(id), rig.pressure_and_timbre(id))
        })
    };
    assert_eq!(strike(&mut successor), strike(&mut original));
    let first = successor.strike(1, 64);
    assert_eq!(stopped(&successor.send(1, note_on(65))), [first]);
}

/// The chase of a receiver in no zone is the General MIDI 2 receiver's.
#[test]
fn a_receiver_in_no_zone_chases_what_the_general_midi_receiver_does() {
    let mut rig = Rig::new(config());
    rig.send(0, control_change(7, 40));
    rig.send(9, bend(0x3000));
    let mut plain = Vec::new();
    rig.receiver.general_midi().chase(|ump| plain.push(ump));
    let chased = packets(&rig);
    assert_eq!(chased.len(), plain.len());
    assert_eq!(chased, plain);
}

/// A value moved and put back on a Manager Channel, or on a channel in no zone, has been told,
/// which a fresh receiver has not: the chase sends it once, at the value it has.
#[test]
fn a_value_put_back_to_the_initial_status_is_sent_as_told() {
    let mut rig = Rig::general_midi_zone(5);
    for on in [0, 9] {
        for (controller, value) in [(1, 90), (1, 0), (33, 0), (71, 40), (71, 64)] {
            rig.send(on, control_change(controller, value));
        }
    }
    let moved: Vec<_> = packets(&rig)
        .into_iter()
        .filter_map(|ump| match ump.decode() {
            Ok(Message::Midi2ChannelVoice(
                address,
                ChannelVoice::ControlChange { controller, value },
            )) if [1, 33, 71].contains(&controller.get()) => {
                Some((address.channel.get(), controller.get(), value.to_u7().get()))
            }
            _ => None,
        })
        .collect();
    // Channel 10 is a Rhythm Channel, which takes none of the three: it was told nothing.
    assert_eq!(moved, [(0, 1, 0), (0, 33, 0), (0, 71, 64)]);
}

/// A zone's Channel 10 is a melody Channel, after a GM System On too, which would make it a
/// drum Channel out of the zone, and a chase leads a successor to the same.
#[test]
fn a_zones_channel_10_stays_a_melody_channel() {
    let mut original = Rig::general_midi_zone(15);
    original.universal(Universal::NonRealTime(universal::NonRealTime::GeneralMidi(
        gm::Mode::Level2SystemOn,
    )));
    let mut successor = original.successor(general_midi());
    for rig in [&mut original, &mut successor] {
        let members = rig.receiver.layout().map(|zones| zones.zones().count());
        assert_eq!(members, Some(1));
        assert_eq!(rig.receiver.general_midi().role(channel(9)), Role::Melody);
        let id = rig.strike(9, 60);
        rig.send(9, bend(0x3FFF));
        assert_eq!(rig.pitch(id), Some(108.0));
    }
}

/// The lift writes a zone's pedals on its Manager Channel alone, since a Member Channel takes
/// none of its own, in the protocol of the cursor and on its Group.
#[test]
fn the_lift_writes_a_zones_pedals_on_its_manager_channel() {
    let mut source = Rig::lower_zone(5);
    source.configure(15, 3);
    for manager in [0, 15] {
        source.send(manager, control_change(64, 127));
    }
    let mut target = Rig::new(config());
    source.feed_chase(&mut target);
    let mut told = target.receiver.checkpoint();
    let group = Group::new(5).unwrap();
    let cursor = ChaseCursor::new(Protocol::Midi1).with_group(group);
    let mut lift = || {
        let mut lifted = Vec::new();
        let flow = source
            .receiver
            .lift_switches(&mut told, &cursor, |ump| {
                lifted.push(ump);
                ControlFlow::Continue(())
            })
            .unwrap();
        assert!(flow.is_continue());
        lifted
    };
    let lifted: Vec<_> = lift()
        .into_iter()
        .map(|ump| match ump.decode() {
            Ok(Message::Midi1ChannelVoice(address, message)) => (address, message),
            other => panic!("MIDI 1.0 voice: {other:?}"),
        })
        .collect();
    let up = |on| {
        (
            Address {
                group,
                channel: channel(on),
            },
            control_change(64, 0),
        )
    };
    assert_eq!(lifted, [up(0), up(15)]);
    assert_eq!(lift(), []);
    for (address, message) in lifted {
        target.send(address.channel.get(), message);
    }
    for on in 0..16 {
        assert!(!target.channel_notes().is_damper_down(channel(on)), "{on}");
    }
}

/// Feeds `target` a chase's packet in either protocol, and notes in `selected` the Control
/// Changes 99, 98, 101 and 100 each channel was last sent.
fn hear(
    target: &mut Rig,
    reader: &mut universal::Reader,
    selected: &mut [[u8; 2]; 16],
    packet: Ump,
) {
    match packet.decode() {
        Ok(Message::Midi1ChannelVoice(address, voice)) => {
            if let channel_voice::Message::ControlChange { controller, value } = voice {
                let at = usize::from(address.channel.get());
                match controller.get() {
                    99 | 101 => selected[at][0] = value.get(),
                    98 | 100 => selected[at][1] = value.get(),
                    _ => {}
                }
            }
            let on = address.channel;
            if let Some(voice) = target.receiver.translate(on, voice) {
                target.receiver.receive(on, voice, 0, |_| None);
            }
        }
        Ok(Message::Midi2ChannelVoice(address, voice)) => {
            target.receiver.receive(address.channel, voice, 0, |_| None);
        }
        _ => {
            if let Some(universal::Received::Message(heard)) = reader.push(packet) {
                target.receiver.receive_universal(heard);
            }
        }
    }
}

/// A walk broken after any one of its packets has its message finished by the cursor, in either
/// protocol, and the return to the start by a new cursor then leaves the start and no
/// parameter selected.
#[test]
fn a_walk_dropped_after_its_message_is_finished_leaves_nothing_half_sent() {
    let mut original = Rig::lower_zone(2);
    original.send(3, control_change(0, 0x79));
    original.send(3, control_change(32, 1));
    original.send(3, channel_voice::Message::ProgramChange(u7(5)));
    for (controller, value) in [(101, 0), (100, 0), (6, 7), (38, 3)] {
        original.send(9, control_change(controller, value));
    }
    original.universal(Universal::NonRealTime(
        universal::NonRealTime::MidiTuningStandard(one_key_of_program_1()),
    ));
    let start = Rig::new(config());
    for protocol in [Protocol::Midi1, Protocol::Midi2] {
        for after in 1.. {
            let mut told = Checkpoint::new(config());
            let mut target = Rig::new(config());
            let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
            let mut selected = [[127; 2]; 16];
            let mut cursor = ChaseCursor::new(protocol);
            let mut taken = 0;
            let flow = original
                .receiver
                .chase_paced(&mut told, &mut cursor, |packet| {
                    hear(&mut target, &mut reader, &mut selected, packet);
                    taken += 1;
                    if taken == after {
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                })
                .unwrap();
            if flow.is_continue() {
                assert!(after > 4, "{protocol:?}: {after}");
                break;
            }
            // A packet at a time, so that it is broken off and goes on too.
            loop {
                let flow = original
                    .receiver
                    .finish_message(&mut told, &mut cursor, |packet| {
                        hear(&mut target, &mut reader, &mut selected, packet);
                        ControlFlow::Break(())
                    })
                    .unwrap();
                if flow.is_continue() {
                    break;
                }
            }
            assert!(!reader.is_receiving(), "{protocol:?} after {after}");
            let done = original.receiver.chase_to_start_paced(
                &mut told,
                &mut ChaseCursor::new(protocol),
                |packet| {
                    hear(&mut target, &mut reader, &mut selected, packet);
                    ControlFlow::Continue(())
                },
            );
            assert_eq!(done, Ok(ControlFlow::Continue(())));
            assert_eq!(selected, [[127; 2]; 16], "{protocol:?} after {after}");
            for on in 0..16 {
                // A target that was told a program is returned to the start program by name,
                // where a fresh one names none.
                let differs: Vec<_> = target
                    .differs(on, &start, on)
                    .iter()
                    .filter(|&item| item != ChannelItem::Value(ChannelValue::Program))
                    .collect();
                assert_eq!(differs, [], "{protocol:?} after {after}: {on}");
                let program = Reading::notes(&target.receiver)
                    .channel(channel(on))
                    .program();
                let number = program.map(|program| program.number);
                let lsb = program
                    .and_then(|program| program.bank)
                    .map(|bank| bank.lsb);
                assert_eq!(number.unwrap_or(U7::MIN), U7::MIN, "{after}: {on}");
                assert_eq!(lsb.unwrap_or(U7::MIN), U7::MIN, "{after}: {on}");
            }
        }
    }
}

/// The message that puts a device in General MIDI 2.
fn gm2_on() -> Universal {
    Universal::NonRealTime(universal::NonRealTime::GeneralMidi(
        gm::Mode::Level2SystemOn,
    ))
}

/// Two General MIDI 2 devices: one that is that alone and ignores GM System Off, and one with
/// that for its own mode too, which takes it (GM2 section 4.9.3).
fn either_kind() -> [Rig; 2] {
    let level = GeneralMidi::Level2(Level2::new());
    let own = Modes::OwnAndGeneralMidi(InitializedMode::general_midi_2(), level);
    [
        Rig::new(general_midi()),
        Rig::new(general_midi().with_modes(own)),
    ]
}

/// Feeds `targets` a walk's packet.
fn hear_both(targets: &mut [Rig; 2], readers: &mut [universal::Reader; 2], packet: Ump) {
    for (target, reader) in targets.iter_mut().zip(readers) {
        hear(target, reader, &mut [[127; 2]; 16], packet);
    }
}

/// Asserts that `target` sounds as `wanted` does.
fn assert_sounds_as(target: &Rig, wanted: &Rig, what: &str) {
    assert_eq!(target.receiver.layout(), wanted.receiver.layout(), "{what}");
    for on in 0..16 {
        let differs: Vec<_> = target
            .differs(on, wanted, on)
            .iter()
            .filter(|&item| item != ChannelItem::Value(ChannelValue::Program))
            .collect();
        assert_eq!(differs, [], "{what}: {on}");
    }
}

/// What a device told General MIDI 2 System On, a lower zone and some settings has.
fn after_system_on() -> Rig {
    let mut rig = Rig::new(general_midi());
    rig.universal(gm2_on());
    for (controller, value) in [(101, 0), (100, 6), (6, 3)] {
        rig.send(0, control_change(controller, value));
    }
    rig.send(5, control_change(7, 50));
    rig.send(6, control_change(10, 30));
    rig.send(1, bend(0x3000));
    rig
}

/// The same settings with no System On, and one that the first did not change from its start.
fn without_system_on() -> Rig {
    let mut rig = Rig::new(general_midi());
    for (controller, value) in [(101, 0), (100, 6), (6, 3)] {
        rig.send(0, control_change(controller, value));
    }
    rig.send(5, control_change(7, 50));
    rig.send(7, control_change(11, 60));
    rig
}

/// A walk to a source that was told no System On, over a target that was told one, leaves a
/// device that ignores the System Off and one that takes it where the source is, though the
/// cursor is dropped after any one of its packets, and so does the return to the start.
#[test]
fn a_target_told_system_on_is_returned_whether_it_takes_the_off_or_not() {
    let had = after_system_on();
    let start = Rig::new(general_midi());
    let wanted = without_system_on();
    for (source, to_start) in [(&wanted, false), (&start, true)] {
        for after in 1.. {
            let mut targets = either_kind();
            let mut readers =
                [(); 2].map(|()| universal::Reader::new(Group::MIN, DeviceId::DEFAULT));
            let mut told = Checkpoint::new(general_midi());
            let done = had
                .receiver
                .chase_paced(&mut told, &mut ChaseCursor::default(), |packet| {
                    hear_both(&mut targets, &mut readers, packet);
                    ControlFlow::Continue(())
                });
            assert_eq!(done, Ok(ControlFlow::Continue(())));
            for target in &targets {
                assert_sounds_as(target, &had, "before");
            }

            let mut cursor = ChaseCursor::default();
            let mut taken = 0;
            let mut walk = |cursor: &mut ChaseCursor,
                            told: &mut Checkpoint,
                            targets: &mut [Rig; 2],
                            most: usize| {
                let emit = |packet| {
                    hear_both(targets, &mut readers, packet);
                    taken += 1;
                    if taken == most {
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                };
                let flow = if to_start {
                    source.receiver.chase_to_start_paced(told, cursor, emit)
                } else {
                    source.receiver.chase_paced(told, cursor, emit)
                };
                flow.unwrap()
            };
            let flow = walk(&mut cursor, &mut told, &mut targets, after);
            if flow.is_break() {
                let done = source
                    .receiver
                    .finish_message(&mut told, &mut cursor, |packet| {
                        let mut readers =
                            [(); 2].map(|()| universal::Reader::new(Group::MIN, DeviceId::DEFAULT));
                        hear_both(&mut targets, &mut readers, packet);
                        ControlFlow::Continue(())
                    });
                assert_eq!(done, Ok(ControlFlow::Continue(())));
                let rest = walk(
                    &mut ChaseCursor::default(),
                    &mut told,
                    &mut targets,
                    usize::MAX,
                );
                assert!(rest.is_continue());
            }
            let what = format!("to the start {to_start}, dropped after {after}");
            for target in &targets {
                assert_sounds_as(target, source, &what);
            }
            if flow.is_continue() {
                assert!(after > 4, "{after}");
                break;
            }
        }
    }
}
