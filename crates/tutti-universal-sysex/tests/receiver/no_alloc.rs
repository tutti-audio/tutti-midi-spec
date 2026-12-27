//! Nothing allocates after `new`, on the receiver or on its clone.

use core::ops::ControlFlow;

use assert_no_alloc::assert_no_alloc;
use tutti_midi1::channel_voice::Message as Midi1;
use tutti_ump::midi2::BendValue;
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;
use tutti_units::Losses;
use tutti_universal_sysex::controller_destination_setting::{
    self as setting, ControlledParameter, Destination,
};
use tutti_universal_sysex::dls;
use tutti_universal_sysex::key_based_instrument_control;
use tutti_universal_sysex::receiver::{ChaseCursor, Checkpoint};
use tutti_universal_sysex::scalable_polyphony::{ChannelMip, MipTable, MipValue};
use tutti_universal_sysex::tuning::KeyTable;

use super::*;

fn control(number: u8) -> setting::ControlSource {
    setting::ControlSource::ControlChange(setting::ControllerNumber::new(number).unwrap())
}

fn real_time_routing(source: setting::ControlSource) -> Universal {
    let message = setting::Message::new(source, channel(0))
        .with_destination(Destination {
            parameter: MaybeReserved::Value(ControlledParameter::Pitch),
            range: U7::new(0x42).unwrap(),
        })
        .unwrap();
    Universal::RealTime(universal::RealTime::ControllerDestinationSetting(message))
}

fn key_based(on: u8, number: u8) -> Universal {
    let message = key_based_instrument_control::Message::new(channel(on), key(number))
        .with_control(key_based_instrument_control::Control {
            controller: key_based_instrument_control::ControllerNumber::PAN,
            value: U7::MAX,
        })
        .unwrap();
    Universal::RealTime(universal::RealTime::KeyBasedInstrumentControl(message))
}

fn mip(pairs: &[(u8, u8)]) -> Universal {
    let table = pairs
        .iter()
        .try_fold(MipTable::new(), |table, &(on, polyphony)| {
            table.with_pair(ChannelMip {
                channel: channel(on),
                polyphony: MipValue::new(polyphony).unwrap(),
            })
        })
        .unwrap();
    Universal::RealTime(universal::RealTime::ScalablePolyphony(table))
}

/// The messages a stream picks from, built before anything is measured.
fn messages() -> Vec<Universal> {
    let changes: Vec<KeyChange> = (60..68)
        .map(|k| key_change(k, frequency_data(k + 1, 0)))
        .collect();
    let back: Vec<KeyChange> = (60..68)
        .map(|k| key_change(k, frequency_data(k, 0)))
        .collect();
    vec![
        note_change(Timing::RealTime, None, 0, &changes),
        note_change(Timing::RealTime, Some(0), 0, &back),
        note_change(Timing::NonRealTime, Some(0), 1, &changes),
        note_change(Timing::NonRealTime, Some(1), 0, &changes),
        scale_octave(Timing::RealTime, 0xFFFF, cents(&[(0, 50), (4, -20)])),
        scale_octave(Timing::RealTime, 0xFFFF, cents(&[])),
        scale_octave(Timing::NonRealTime, 3, cents(&[(2, 10)])),
        non_real_time(NonRealTime::BulkTuningDumpRequest { program: U7::MIN }),
        non_real_time(NonRealTime::BulkTuningDumpRequestBank {
            bank: U7::MIN,
            program: U7::MIN,
        }),
        coarse_tuning(0x42),
        fine_tuning(0),
        real_time_routing(setting::ControlSource::ChannelPressure),
        real_time_routing(setting::ControlSource::PolyKeyPressure),
        real_time_routing(control(1)),
        real_time_routing(control(7)),
        key_based(0, 60),
        key_based(1, 61),
        Universal::NonRealTime(universal::NonRealTime::Dls(dls::Message::On)),
        mip(&[(0, 8)]),
        mip(&[(1, 8)]),
        mip(&[(0, 8), (1, 8)]),
    ]
}

/// A real-time change of 64 keys with 1024 notes sounding them, half fading, each with a bent
/// Per-Note Pitch, retunes every one: the longest call, which
/// [`Config::max_events`] covers.
#[test]
fn no_call_reports_more_than_max_events() {
    let config = config(poly(512));
    let mut rig = Rig::new(config);
    for on in 0..8 {
        for number in 0..64 {
            let note = key(number);
            let value = BendValue::MAX;
            rig.send(on, ChannelVoice::PerNotePitchBend { note, value });
        }
    }
    for _ in 0..2 {
        for on in 0..8 {
            for number in 0..64 {
                let id = rig.strike(on, number);
                rig.receiver.stop_fading(id);
            }
        }
    }
    let changes: Vec<KeyChange> = (0..64)
        .map(|k| key_change(k, frequency_data(k + 1, 0)))
        .collect();
    let events = rig.universal(note_change(Timing::RealTime, None, 0, &changes));
    assert_eq!(events.len(), 1024);
    assert!(
        events.len() <= config.max_events(),
        "{}",
        config.max_events()
    );
}

/// Every entry point, past capacity: notes, pedals, modes, selections, per-note bends, tuning
/// and master messages, MIDI 1.0 sequences and ends. A linear congruential generator with a
/// fixed seed picks them.
fn play(receiver: &mut Receiver<u32>, messages: &[Universal], table: KeyTable) -> usize {
    let mut seed = 0x2545_F491_u64;
    let mut random = |below: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % below
    };
    let controllers = [1, 7, 64, 65, 84, 120, 121, 123, 126, 127];
    let max = receiver.config().max_events();
    let mut retuned = 0;
    for id in 0..4_000_u32 {
        let on = channel(random(2) as u8);
        let number = 60 + random(8) as u8;
        let message = match random(20) {
            0..=6 => note_on(number),
            7 | 8 => ChannelVoice::note_off(key(number), Velocity::CENTER),
            9 => {
                let controller = controllers[random(controllers.len() as u64) as usize];
                let value = if controller == 126 {
                    1
                } else {
                    random(128) as u8
                };
                control_change(ControllerNumber::new(controller).unwrap(), value)
            }
            10 => ChannelVoice::PerNotePitchBend {
                note: key(number),
                value: BendValue::new(random(1 << 32) as u32),
            },
            11 => registered(Rpn::TUNING_PROGRAM_SELECT, (random(3) as u32) << 25),
            12 => ChannelVoice::RelativeRegisteredController {
                controller: Rpn::TUNING_BANK_SELECT,
                data: if random(2) == 0 { 1 << 25 } else { -(1 << 25) },
            },
            13 | 14 => {
                let message = messages[random(messages.len() as u64) as usize];
                let response = receiver.receive_universal(Addressed {
                    device_id: Recipient::AllCall,
                    message,
                });
                retuned += retunes_of(receiver, max);
                if let Some(reply) = response {
                    assert!(!reply.payload().as_slice().is_empty());
                }
                continue;
            }
            15 => {
                receiver.stop_fading(id.saturating_sub(random(16) as u32));
                receiver.release(id.saturating_sub(random(16) as u32));
                receiver.end(id.saturating_sub(random(16) as u32));
                receiver.receive_ignored_note_off(on, key(number));
                receiver.set_tuned_channels(MidiChannel::all().filter(|&c| c != on).collect());
                receiver.set_tuned_channels(MidiChannel::all().collect());
                continue;
            }
            16 => {
                let entry = Midi1::ControlChange {
                    controller: ControllerNumber::new([101, 100, 6, 96][random(4) as usize])
                        .unwrap(),
                    value: U7::MIN,
                };
                match receiver.translate(on, entry) {
                    Some(voice) => voice,
                    None => continue,
                }
            }
            17 => ChannelVoice::PolyPressure {
                note: key(number),
                value: ControlValue::new(random(1 << 32) as u32),
            },
            18 => ChannelVoice::ProgramChange {
                program: U7::new(random(2) as u8).unwrap(),
                bank: None,
            },
            _ => note_on(number),
        };
        receiver.receive(on, message, id, |mut keys| keys.next().map(|key| key.id));
        retuned += retunes_of(receiver, max);
        assert!(
            {
                receiver.recapture(on);
                receiver.count_events()
            } <= max
        );
        let _: Option<Semitones> = receiver.note_tuning(id);
        let _: Semitones = receiver.key_tuning(on, key(number));
    }
    let _ = receiver.set_table(U7::MIN, U7::MIN, table);
    receiver.forget_notes();
    receiver.receive(channel(0), note_on(60), 9_000, |_| None);
    receiver.clear_tunings();
    receiver.reset();
    retuned
}

/// Takes the events of the call just made, at most `max` of them, and counts the retunes.
fn retunes_of(receiver: &mut Receiver<u32>, max: usize) -> usize {
    let (mut events, mut retunes) = (0, 0);
    while let Some(event) = receiver.next_event() {
        events += 1;
        retunes += usize::from(matches!(event, Event::Retune { .. }));
    }
    assert!(events <= max);
    retunes
}

#[test]
fn no_message_allocates() {
    let messages = messages();
    let notes = poly(12);
    let mut receiver = Receiver::<u32>::new(
        Group::MIN,
        Config {
            tuning: with_room(1, 2).tuning,
            ..config(notes)
        },
    );
    let mut copy = receiver.clone();
    let table = KeyTable::equal_temperament();
    let (retuned, copied) = assert_no_alloc(|| {
        (
            play(&mut receiver, &messages, table),
            play(&mut copy, &messages, table),
        )
    });
    assert!(retuned > 500, "the stream retunes: {retuned}");
    assert_eq!(copied, retuned);
    assert_ne!(receiver.losses(), Losses::ZERO, "and fills the receiver");
}

/// A paced chase, the record with it, runs on the audio thread: no call allocates.
#[test]
fn a_paced_chase_allocates_nothing() {
    let mut source = Receiver::<u32>::new(Group::MIN, config(poly(16)));
    for message in messages() {
        source.receive_universal(Addressed {
            device_id: Recipient::AllCall,
            message,
        });
    }
    source.receive(channel(0), note_on(60), 1, |_| None);
    for protocol in [Protocol::Midi1, Protocol::Midi2] {
        let mut told = Checkpoint::new(source.config());
        let mut cursor = ChaseCursor::new(protocol);
        let mut start = ChaseCursor::new(protocol);
        let mut packets = 0;
        assert_no_alloc(|| {
            let mut one = |_| {
                packets += 1;
                ControlFlow::Break(())
            };
            while source.chase_paced(&mut told, &mut cursor, &mut one) == Ok(ControlFlow::Break(()))
            {
            }
            while source.chase_to_start_paced(&mut told, &mut start, &mut one)
                == Ok(ControlFlow::Break(()))
            {}
            assert!(source.lift_switches(&mut told, &cursor, &mut one).is_ok());
        });
        assert!(packets > 40, "{protocol:?}: {packets}");
    }
}
