//! A receiver restored from a checkpoint is, apart from its notes, the one that read the
//! whole stream.

use assert_no_alloc::assert_no_alloc;

use tutti_midi1::channel_mode::Mode;

use tutti_midi1::receiver::Instrument;

use super::*;

/// Every Channel its own, and one instrument on the first Channel's Basic Channel, whose Mode
/// messages move Omni too.
const CONFIGS: [Config; 2] = [
    POLY,
    POLY.with_basic_channels(BasicChannels::One(
        Instrument::new(MidiChannel::MIN).with_mode(Mode::OmniOffPoly),
    )),
];

#[derive(Clone, Copy)]
enum Step {
    On(u8, u8),
    Off(u8, u8),
    Control(u8, u8, u8),
}

/// `length` messages on three Channels and six keys, picked by a linear congruential generator
/// from `seed`.
fn stream(mut seed: u64, length: usize) -> Vec<Step> {
    let mut random = move |below: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 33) % below) as u8
    };
    // The pedals and switches, Portamento Control, Reset All Controllers and the Mode messages.
    let controllers = [64, 65, 66, 67, 68, 69, 84, 121, 123, 124, 125, 126, 127];
    (0..length)
        .map(|_| {
            let on = random(3);
            match random(10) {
                0..=2 => Step::On(on, 40 + random(6)),
                3 | 4 => Step::Off(on, 40 + random(6)),
                _ => {
                    let controller = controllers[usize::from(random(controllers.len() as u64))];
                    let value = match controller {
                        84 => 40 + random(6),
                        126 => 1,
                        _ => random(2) * 127,
                    };
                    Step::Control(on, controller, value)
                }
            }
        })
        .collect()
}

fn apply(receiver: &mut Receiver<u32>, step: Step, id: u32) -> Vec<Event<u32>> {
    match step {
        Step::On(on, number) => receiver
            .note_on(channel(on), key(number), VELOCITY, id)
            .events
            .to_vec(),
        Step::Off(on, number) => receiver
            .note_off(channel(on), key(number), VELOCITY, last)
            .events
            .to_vec(),
        Step::Control(on, controller, value) => receiver
            .control_change(
                channel(on),
                ControllerNumber::new(controller).unwrap(),
                U7::new(value).unwrap(),
            )
            .to_vec(),
    }
}

/// A receiver that has read `steps`, the note of step `n` having the id `first + n`.
fn after(config: Config, steps: &[Step], first: u32) -> Receiver<u32> {
    let mut receiver = Receiver::new(config);
    for (id, &step) in (first..).zip(steps) {
        apply(&mut receiver, step, id);
    }
    receiver
}

/// Lifts every key and ends every sound of the ids below `ids`, which leaves what the Channels
/// were told.
fn end_notes(receiver: &mut Receiver<u32>, ids: u32) {
    for on in MidiChannel::all() {
        let down: Vec<NoteNumber> = receiver.keys_down(on).map(|down| down.key).collect();
        for number in down {
            receiver.note_off(on, number, VELOCITY, |_| None);
        }
    }
    for id in 0..ids {
        receiver.end(id);
    }
}

/// What each Channel says of itself.
fn told(receiver: &Receiver<u32>) -> Vec<String> {
    MidiChannel::all()
        .map(|on| {
            format!(
                "{:?}",
                (
                    receiver.mode(on),
                    receiver.is_mono(on),
                    receiver.is_damper_down(on),
                    receiver.is_sostenuto_down(on),
                    receiver.is_soft_down(on),
                    receiver.is_hold_2_down(on),
                    receiver.is_portamento_on(on),
                    receiver.is_legato_on(on),
                    receiver.portamento_source(on),
                )
            )
        })
        .collect()
}

/// M1's modes, pedals, switches and Portamento Control, and the key a portamento glides from,
/// after a jump.
#[test]
fn a_restored_receiver_goes_on_as_the_one_that_read_everything() {
    const PREFIX: u32 = 1_000;
    let steps = stream(1, PREFIX as usize);
    let follow_up = stream(2, 300);
    for config in CONFIGS {
        for split in (0..PREFIX as usize).step_by(37) {
            let mut full = after(config, &steps[..split], 0);
            let checkpoint = full.checkpoint();
            // One that was elsewhere, with notes sounding.
            let mut jumped = after(config, &stream(3 + split as u64, 40), 0);
            let sounding = jumped.sounding_notes().count();
            let stops = assert_no_alloc(|| jumped.restore(&checkpoint).len());
            assert!(stops >= sounding, "{stops} of {sounding}");
            assert_eq!(jumped.sounding_notes().count(), 0);
            assert_eq!(jumped.checkpoint(), checkpoint);
            end_notes(&mut full, PREFIX);
            assert_eq!(told(&jumped), told(&full), "at {split}");
            for (id, &step) in (PREFIX..).zip(&follow_up) {
                assert_eq!(
                    apply(&mut jumped, step, id),
                    apply(&mut full, step, id),
                    "step {id} after {split}"
                );
            }
        }
    }
}

/// A restore reports a Stop for every sound, a faded one's too, and keeps the losses.
#[test]
fn a_restore_stops_every_sound() {
    let mut receiver = Receiver::<u32>::new(Config::new(NonZeroUsize::new(2).unwrap()));
    let checkpoint = receiver.checkpoint();
    for (id, number) in [(1, 40), (2, 41), (3, 42)] {
        receiver.note_on(channel(0), key(number), VELOCITY, id);
    }
    receiver.stop_fading(3);
    let losses = receiver.losses();
    let mut stops = receiver.restore(&checkpoint).to_vec();
    stops.sort_by_key(|event| format!("{event:?}"));
    assert_eq!(stops, [Event::Stop(2), Event::Stop(3)]);
    assert_eq!(receiver.losses(), losses);
    assert_eq!(receiver.keys_down(channel(0)).count(), 0);
}
