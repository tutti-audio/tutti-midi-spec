//! Nothing allocates after `new`, on the receiver or on its clone.

use core::num::NonZeroUsize;

use assert_no_alloc::assert_no_alloc;
use tutti_midi_receiver::{
    Checkpoint, ParameterCapacity, ReportAmount, ReportCursor, ReportRequest, ReportState,
};
use tutti_midi1::parameter_number::{Nrpn, Rpn};
use tutti_ump::midi2::PerNoteManagement;
use tutti_units::Losses;

use super::*;

/// With 512 notes, four on each key of a Channel, all kept by the damper pedal and each key
/// given a Poly Pressure, Reset All Controllers releases every note, moves the channel's pitch
/// and returns the pressure of every one: the longest call, which
/// [`Config::max_events`] covers.
#[test]
fn no_call_reports_more_than_max_events() {
    let config = Config {
        channel_notes: midi1::Config::new(NonZeroUsize::new(512).unwrap()),
        ..POLY
    };
    let mut rig = Rig::new(config);
    rig.send(0, control_change(64, 127));
    for _ in 0..4 {
        for number in 0..128 {
            rig.send(0, note_on(number));
        }
    }
    for number in 0..128 {
        for _ in 0..4 {
            rig.send(0, note_off(number));
        }
        let note = key(number);
        let value = ControlValue::MAX;
        rig.send(0, ChannelVoice::PolyPressure { note, value });
    }
    // So that the reset moves the channel's pitch too.
    rig.send(0, ChannelVoice::PitchBend(BendValue::MAX));
    let events = rig.send(0, control_change(121, 0));
    assert_eq!(events.len(), 512 + 1 + 512);
    assert!(
        events.len() <= config.max_events(),
        "{}",
        config.max_events()
    );
}

/// A Manager Channel returned to its start moves the pitch, the pressure and the third
/// dimension of every Member Channel's note: the most events a note, which
/// [`Config::max_events`] covers, with no allocation.
#[test]
fn a_manager_channels_messages_allocate_nothing() {
    let config = Config {
        channel_notes: midi1::Config::new(NonZeroUsize::new(4096).unwrap()),
        ..POLY
    };
    let manager = channel(0);
    let mut rig = Rig::new(config);
    for number in 0..=8 {
        rig.receiver.set_manager(channel(number), Some(manager));
    }
    for on in 1..=8 {
        for _ in 0..4 {
            for number in 0..128 {
                rig.send(on, note_on(number));
            }
        }
    }
    rig.send(0, bend(u32::MAX));
    rig.send(0, ChannelVoice::ChannelPressure(ControlValue::MAX));
    rig.send(0, control_change(74, 127));
    let events = assert_no_alloc(|| {
        rig.receiver.reset_channel(manager);
        rig.receiver.count_events()
    });
    assert_eq!(events, 3 * 4096);
    assert!(events <= config.max_events(), "{}", config.max_events());
}

/// Every entry point, past capacity: notes, pedals, modes, bends, per-note messages, MIDI 1.0
/// sequences and ends. A linear congruential generator with a fixed seed picks them.
fn play(receiver: &mut Receiver<u32>, saved: &mut Checkpoint, reported: &mut ReportState) -> usize {
    let mut seed = 0x2545_F491_u64;
    let mut random = |below: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % below
    };
    let controllers = [1, 64, 66, 65, 68, 84, 120, 121, 123, 126, 127];
    let mut events = 0;
    for id in 0..5_000_u32 {
        let on = channel(random(2) as u8);
        let number = 60 + random(8) as u8;
        let message = match random(21) {
            0..=6 => note_on(number),
            7..=10 => note_off(number),
            11 | 12 => {
                let controller = controllers[random(controllers.len() as u64) as usize];
                let value = if controller == 126 {
                    1
                } else {
                    random(128) as u8
                };
                control_change(controller, value)
            }
            13 => bend(random(1 << 32) as u32),
            14 => ChannelVoice::PolyPressure {
                note: key(number),
                value: ControlValue::MAX,
            },
            15 => ChannelVoice::PerNotePitchBend {
                note: key(number),
                value: BendValue::new(random(1 << 32) as u32),
            },
            16 => PerNoteManagement::Reset.voice(key(number)),
            17 => ChannelVoice::RegisteredController {
                controller: Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
                value: ControlValue::new(12 << 25),
            },
            18 => {
                receiver.release(id.saturating_sub(random(16) as u32));
                receiver.stop_fading(id.saturating_sub(random(16) as u32));
                receiver.end(id.saturating_sub(random(16) as u32));
                receiver.receive_ignored_note_off(on, key(number));
                let tuned = MidiChannel::all().filter(|&c| c != on).collect();
                events += {
                    receiver.set_master_tuning(Semitones::new(0.5), tuned);
                    receiver.count_events()
                };
                events += {
                    receiver.retune(id.saturating_sub(1), Semitones::new(0.25));
                    receiver.count_events()
                };
                continue;
            }
            19 => ChannelVoice::AssignableController {
                controller: Nrpn::new(U7::new(3).unwrap(), U7::new(random(128) as u8).unwrap()),
                value: ControlValue::new(random(1 << 32) as u32),
            },
            _ => {
                let entry = tutti_midi1::channel_voice::Message::ControlChange {
                    controller: ControllerNumber::new([101, 100, 6, 96][random(4) as usize])
                        .unwrap(),
                    value: U7::MIN,
                };
                match receiver.translate(on, entry) {
                    Some(voice) => voice,
                    None => continue,
                }
            }
        };
        events += {
            receiver.receive(on, message, id, |mut keys| keys.next().map(|key| key.id));
            receiver.count_events()
        };
        events += {
            receiver.recapture(on);
            receiver.count_events()
        };
        let _: Option<Semitones> = receiver.pitch(id);
    }
    receiver.chase(|_| {});
    receiver.chase_to_start(|_| {});
    let _ = receiver.chase_paced(saved, &mut Default::default(), |_| {
        core::ops::ControlFlow::Continue(())
    });
    let _ = receiver.chase_to_start_paced(saved, &mut Default::default(), |_| {
        core::ops::ControlFlow::Continue(())
    });
    let midi1 = tutti_ump::stream::Protocol::Midi1;
    let mut cursor = tutti_midi_receiver::ChaseCursor::new(midi1);
    let _ = receiver.chase_paced(saved, &mut cursor, |_| core::ops::ControlFlow::Continue(()));
    receiver.report_state_into(reported).unwrap();
    for protocol in [midi1, tutti_ump::stream::Protocol::Midi2] {
        let request = ReportRequest {
            amount: ReportAmount::Full,
            kinds: reported.reportable(protocol),
            protocol,
            defaults: &INITIAL,
        };
        let mut cursor = ReportCursor::default();
        while reported
            .next_report(channel(0), &request, &mut cursor)
            .is_some()
        {}
    }
    receiver.checkpoint_into(saved).unwrap();
    events += {
        receiver.copy_channel(channel(0), channel(1), |_, _| Semitones::new(0.0));
        receiver.count_events()
    };
    receiver.restore(saved).unwrap();
    events += receiver.count_events();
    receiver.forget_notes();
    receiver.reset();
    events
}

#[test]
fn no_message_allocates() {
    let config = Config {
        channel_notes: midi1::Config::new(NonZeroUsize::new(12).unwrap()),
        parameters: ParameterCapacity::new(16).unwrap(),
        ..POLY
    };
    let mut saved = Checkpoint::new(config);
    let mut reported = ReportState::new(config);
    let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    let mut copy = receiver.clone();
    let (events, copied) = assert_no_alloc(|| {
        (
            play(&mut receiver, &mut saved, &mut reported),
            play(&mut copy, &mut saved, &mut reported),
        )
    });
    assert!(events > 1_000, "the stream does something: {events}");
    assert_eq!(copied, events);
    assert_ne!(receiver.losses(), Losses::ZERO, "and fills the receiver");
}

/// With every number it has room for taken by a note left fading, further notes drop the oldest,
/// with no allocation, on the receiver and on its clone.
#[test]
fn a_full_per_note_room_allocates_nothing() {
    let notes = midi1::Config::new(NonZeroUsize::new(2).unwrap());
    let config = Config::new(notes, INITIAL);
    let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    let mut copy = receiver.clone();
    assert_no_alloc(|| {
        for receiver in [&mut receiver, &mut copy] {
            let mut dropped = 0;
            for id in 0..200 {
                let on = channel((id % 3) as u8);
                let number = 40 + (id % 7) as u8;
                for message in [
                    note_on(number),
                    ChannelVoice::PolyPressure {
                        note: key(number),
                        value: ControlValue::MAX,
                    },
                    note_off(number),
                    PerNoteManagement::Reset.voice(key(number)),
                ] {
                    receiver.receive(on, message, id, |_| None);
                    let mut count = 0;
                    while let Some(event) = receiver.next_event() {
                        count += 1;
                        dropped +=
                            usize::from(matches!(event, Event::PerNote(NoteEvent::Dropped { .. })));
                    }
                    assert!(count <= config.max_events());
                }
                if id % 50 == 49 {
                    receiver.reset();
                }
            }
            assert!(dropped > 100);
        }
    });
}
