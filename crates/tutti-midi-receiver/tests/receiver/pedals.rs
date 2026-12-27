//! A receiver whose pedals and mode messages are only kept.

use core::ops::ControlFlow;

use tutti_midi_receiver::{ChaseCursor, Checkpoint};
use tutti_midi1::receiver::PedalsAndModes;
use tutti_ump::Message;
use tutti_ump::stream::Protocol;

use super::*;

const PEDALS: [u8; 6] = [64, 65, 66, 67, 68, 69];

fn kept() -> Config {
    Config {
        channel_notes: POLY
            .channel_notes
            .with_pedals_and_modes(PedalsAndModes::Keep),
        ..POLY
    }
}

fn values(receiver: &Receiver<u32>) -> [ControlValue; 6] {
    let settings = receiver.channel(channel(0));
    PEDALS.map(|number| settings.controller(ControllerNumber::new(number).unwrap()))
}

/// The values are kept and named, and neither All Sound Off nor All Notes Off ends a note or
/// says that the sound is over.
#[test]
fn a_kept_pedal_or_mode_message_keeps_its_value_and_moves_nothing() {
    let mut rig = Rig::new(kept());
    rig.send(0, note_on(60));
    for number in PEDALS {
        assert!(rig.send(0, control_change(number, 127)).is_empty());
        assert!(
            rig.receiver
                .take_changes()
                .controllers
                .contains(ControllerNumber::new(number).unwrap())
        );
    }
    assert_eq!(values(&rig.receiver), [ControlValue::new(127 << 25); 6]);
    let off = rig.send(0, note_off(60));
    assert!(
        matches!(off[..], [Event::Note(midi1::Event::Release { id: 1, .. })]),
        "{off:?}"
    );
    rig.send(0, note_on(62));
    for number in 120..=127 {
        let events = rig.send(0, control_change(number, 1));
        // 121 still resets the values, and says where the channel's pitch is.
        let moved = events
            .iter()
            .any(|event| matches!(event, Event::Note(_) | Event::SoundOff { .. }));
        assert!(!moved, "{number}: {events:?}");
    }
}

/// A chase carries the pedals that are down and those let up, on either protocol, and leaves a
/// target that only keeps them with the values the messages themselves give.
#[test]
fn a_chase_carries_kept_pedals() {
    for protocol in [Protocol::Midi1, Protocol::Midi2] {
        let mut source = Rig::new(kept());
        let mut told = Checkpoint::new(kept());
        let mut target = Rig::new(kept());
        let mut messages = Rig::new(kept());
        let mut chase = |source: &Rig, target: &mut Rig| {
            let mut cursor = ChaseCursor::new(protocol);
            let done = source
                .receiver
                .chase_paced(&mut told, &mut cursor, |packet| {
                    match packet.decode() {
                        Ok(Message::Midi1ChannelVoice(address, message)) => {
                            let on = address.channel;
                            if let Some(message) = target.receiver.translate(on, message) {
                                target.receiver.receive(on, message, 1, |_| None);
                            }
                        }
                        Ok(Message::Midi2ChannelVoice(address, message)) => {
                            target
                                .receiver
                                .receive(address.channel, message, 1, |_| None);
                        }
                        other => panic!("{other:?}"),
                    }
                    ControlFlow::Continue(())
                });
            assert_eq!(done, Ok(ControlFlow::Continue(())));
        };
        // Values both protocols carry exactly, one a pedal pressed half way to its switch.
        let half = ControlValue::new(32 << 25);
        for value in [
            ControlValue::MAX,
            half,
            ControlValue::CENTER,
            ControlValue::MIN,
        ] {
            for number in PEDALS {
                let number = ControllerNumber::new(number).unwrap();
                let message = ChannelVoice::control_change(number, value);
                source.send(0, message);
                messages.send(0, message);
            }
            chase(&source, &mut target);
            let wanted = values(&messages.receiver);
            assert_eq!(wanted, [value; 6]);
            assert_eq!(values(&target.receiver), wanted, "{protocol:?}");
        }
    }
}
