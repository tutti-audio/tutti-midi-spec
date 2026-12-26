//! What takes a receiver back to an earlier position: what returns the settings it may have been
//! told past it, and then the chase of the position. Each is checked against a fresh receiver,
//! over seeded streams in either Protocol.

use tutti_general_midi::receiver::Touched;
use tutti_midi1::parameter_number::Nrpn;
use tutti_ump::{Ump, soundfont_nrpn};

use super::checkpoint::{Step, apply, end_notes};
use super::protocol::{SEEDS, chase, feed, history, small, tunings};
use super::*;

/// What `steps` set, as a player records it from the messages.
pub(super) fn touched(steps: &[Step]) -> Touched {
    let mut touched = Touched::default();
    let mut reader = Receiver::<u32>::new(Group::MIN, config());
    for step in steps {
        match step {
            Step::Voice(on, voice) => touched.record(channel(*on), voice),
            Step::Midi1(on, message) => {
                if let Some(voice) = reader.translate(channel(*on), *message) {
                    touched.record(channel(*on), &voice);
                }
            }
            Step::Universal(message) => record(&mut touched, ALL, message),
            Step::Own(message) => {
                record(&mut touched, Recipient::Device(DeviceId::DEFAULT), message);
            }
        }
    }
    touched
}

fn record(touched: &mut Touched, device_id: Recipient, message: &Universal) {
    let message = *message;
    touched.record_universal(DeviceId::DEFAULT, &Addressed { device_id, message });
}

/// What acts of each Channel, the effects, the Master settings and the tunings: all a receiver keeps that a chase can set, but for
/// Control Change 3, which has no work whatever routes it.
fn acting(receiver: &Receiver<u32>) -> Vec<String> {
    let mut acts = vec![format!(
        "{:?} {:?} {:?}",
        receiver.reverb(),
        receiver.chorus(),
        receiver.universal_receiver().master()
    )];
    acts.extend(tunings(receiver));
    for on in MidiChannel::all() {
        let keys: Vec<_> = (0..128)
            .map(|number| receiver.key_controls(on, key(number)))
            .collect();
        let voice = receiver.universal_receiver().channel_voice_receiver();
        let state = voice.channel(on);
        let notes = voice.channel_notes();
        let routing = receiver.controller_destinations(on);
        let routed = routing
            .control_change
            .map(|routed| (routed.controller.get(), routed.ranges))
            .filter(|&(controller, _)| controller != 3);
        let controllers: Vec<_> = (0..128)
            // The others are events, or have no work: no chase tells them.
            .filter(|number| !matches!(number, 3 | 6 | 38 | 84 | 88 | 96..=101))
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

/// A chase without the GM System On that an exclusively General MIDI device, which ignores System
/// Off (section 4.9.3), stays in whatever its position was in.
fn comparable(receiver: &Receiver<u32>, exclusively: bool) -> Vec<Ump> {
    let mut reader = universal::Reader::new(Group::MIN, DeviceId::DEFAULT);
    chase(receiver)
        .into_iter()
        .filter(|&ump| {
            let system = matches!(
                reader.push(ump),
                Some(universal::Received::Message(Addressed {
                    message: Universal::NonRealTime(universal::NonRealTime::GeneralMidi(_)),
                    ..
                }))
            );
            !(exclusively && system)
        })
        .collect()
}

/// Whether `ump` writes the value a number nothing told `receiver` already has.
fn says_nothing_new(receiver: &Receiver<u32>, ump: Ump) -> bool {
    let Ok(tutti_ump::Message::Midi2ChannelVoice(
        address,
        ChannelVoice::ControlChange { controller, value },
    )) = ump.decode()
    else {
        return false;
    };
    let voice = receiver.universal_receiver().channel_voice_receiver();
    let state = voice.channel(address.channel);
    state.last_told(controller).is_none() && state.controller(controller).to_u7() == value.to_u7()
}

/// A receiver that read a whole stream, sent back to a position of it: given what returns the
/// stream's settings and then the chase of the position, it is as a fresh receiver given the
/// same, and what returns the settings changes nothing that acts on a fresh one.
fn the_returns_and_a_chase_take_a_receiver_back(midi1: bool) {
    for config in [config(), own_mode(true), two_rhythm_channels(false)].map(small) {
        let exclusively = config.initialized_mode.is_none();
        for seed in 0..SEEDS {
            let steps = history(seed, midi1);
            let touched = touched(&steps);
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
                let mut back = Vec::new();
                position.chase_returns(&touched, |ump| back.push(ump));
                assert!(back.len() <= Receiver::<u32>::chase_return_messages(config.tuning));
                back.extend(chase(&position));
                feed(&mut downstream, &back, midi1);
                let mut returned = Receiver::new(Group::MIN, config);
                feed(&mut returned, &back, midi1);
                assert_eq!(acting(&downstream), acting(&returned), "{}", case());
                // No message makes a number untold: where only the downstream receiver was
                // told one, its chase writes the value the other starts with.
                let expected = comparable(&returned, exclusively);
                let mut moved = comparable(&downstream, exclusively);
                moved.retain(|&ump| expected.contains(&ump) || !says_nothing_new(&returned, ump));
                assert_eq!(moved, expected, "{}", case());
                let mut chased = Receiver::new(Group::MIN, config);
                feed(&mut chased, &chase(&position), midi1);
                assert_eq!(acting(&returned), acting(&chased), "{}", case());
            }
        }
    }
}

#[test]
fn the_returns_and_a_chase_take_a_receiver_back_in_midi2() {
    the_returns_and_a_chase_take_a_receiver_back(false);
}

#[test]
fn the_returns_and_a_chase_take_a_receiver_back_in_midi1() {
    the_returns_and_a_chase_take_a_receiver_back(true);
}
