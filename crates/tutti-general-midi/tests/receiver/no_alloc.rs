//! Nothing allocates after `new`, on the receiver or on its clone, and no call reports more
//! than [`Config::max_events`].

use core::ops::ControlFlow;

use assert_no_alloc::assert_no_alloc;
use tutti_general_midi::receiver::{ChaseCursor, Checkpoint};
use tutti_universal_sysex::tuning::{NonRealTime, Offsets, RealTime, ScaleOctave};

use super::*;

fn scale_octave(cents: u8) -> Universal {
    let mut offsets = [u7(0x40); 12];
    offsets[0] = u7(0x40 + cents);
    let tuning = RealTime::ScaleOctaveTuning1Byte(ScaleOctave {
        channels: Set::masked(0xFFFF),
        offsets: Offsets(offsets),
    });
    Universal::RealTime(universal::RealTime::MidiTuningStandard(tuning))
}

/// The longest calls: a tuning message that retunes every note whose tuning is kept, and a
/// Master Tuning, which tells every channel it tunes its pitch.
#[test]
fn no_call_reports_more_than_max_events() {
    let config = config();
    let max = config.max_events();
    let mut rig = Rig::new(config);
    for round in 0..2 {
        for number in 0..64 {
            let id = rig.strike(0, 12 * (number % 10));
            if round == 0 {
                rig.receiver.stop_fading(id);
            }
        }
    }
    let events = rig.universal(ALL, scale_octave(5));
    assert_eq!(events.len(), 128);
    assert!(events.len() <= max, "{max}");
    // With no Rhythm Channel before, 15 channels stay tuned and one is left.
    let mut rig = Rig::new(super::config());
    rig.call(|receiver| receiver.set_role(channel(9), Role::Melody));
    rig.universal(ALL, coarse_tuning(0x42));
    let events = rig.drum_set(10, 0);
    assert_eq!(events.len(), 2, "a role and the one pitch that moved");
    let events = rig.universal(ALL, coarse_tuning(0x43));
    assert_eq!(events.len(), 15, "the pitch of each tuned channel");
    assert!(events.len() <= max, "{max}");
}

/// Every entry point, past capacity: notes, pedals, modes, role changes, tuning, master and
/// System messages, ends. A linear congruential generator with a fixed seed picks them.
fn play(receiver: &mut Receiver<u32>, told: &mut Checkpoint) -> usize {
    let mut seed = 0x2545_F491_u64;
    let mut random = |below: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % below
    };
    let messages = [
        scale_octave(5),
        coarse_tuning(0x42),
        volume(0x2000),
        general_midi(gm::Mode::Level2SystemOn),
        general_midi(gm::Mode::SystemOff),
        Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(
            NonRealTime::BulkTuningDumpRequest { program: U7::MIN },
        )),
    ];
    let controllers = [64, 65, 66, 68, 71, 84, 120, 121, 123, 126, 127];
    let max = receiver.config().max_events();
    let mut events = 0;
    for id in 0..6_000_u32 {
        let on = channel(8 + random(3) as u8);
        let number = 45 + random(8) as u8;
        let message = match random(40) {
            0..=14 => note_on(number),
            15..=20 => note_off(number),
            21..=26 => {
                let controller = controllers[random(controllers.len() as u64) as usize];
                let value = if controller == 126 {
                    1
                } else {
                    random(128) as u8
                };
                control_change(controller, value)
            }
            27 => bend(random(1 << 32) as u32),
            28 | 29 => {
                let bank = [PERCUSSION_BANK, SOUND_SET_BANK][random(2) as usize];
                program_change([0, 48, 56][random(3) as usize], Some(bank))
            }
            30 if random(4) == 0 => {
                let message = messages[random(messages.len() as u64) as usize];
                receiver.receive_universal(Addressed {
                    device_id: ALL,
                    message,
                });
                let asked = drained(receiver);
                assert!(asked <= max);
                events += asked;
                continue;
            }
            31 => {
                receiver.stop_fading(id.saturating_sub(random(16) as u32));
                receiver.release(id.saturating_sub(random(16) as u32));
                receiver.end(id.saturating_sub(random(16) as u32));
                continue;
            }
            _ => note_on(number),
        };
        receiver.receive(on, message, id, |mut keys| keys.next().map(|key| key.id));
        let asked = drained(receiver);
        assert!(asked <= max);
        events += asked;
    }
    let mut cursor = ChaseCursor::default();
    let done = receiver.chase_paced(told, &mut cursor, |_| ControlFlow::Continue(()));
    assert_eq!(done, Ok(ControlFlow::Continue(())));
    receiver.forget_notes();
    receiver.reset();
    events
}

/// The events of the last call, none of them lost.
fn drained(receiver: &mut Receiver<u32>) -> usize {
    let events = core::iter::from_fn(|| receiver.next_event()).count();
    let _ = receiver.take_changes();
    assert_eq!(receiver.losses().lost, 0);
    events
}

/// The most notes one Note On mutes: every kept note, all of one exclusive group.
#[test]
fn muting_a_whole_group_neither_allocates_nor_passes_max_events() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, config());
    let mut copy = receiver.clone();
    for receiver in [&mut receiver, &mut copy] {
        let max = receiver.config().max_events();
        assert_no_alloc(|| {
            for id in 0..200 {
                let number = [42, 44, 46][id as usize % 3];
                receiver.receive(channel(9), note_on(number), id, |_| None);
                assert!(drained(receiver) <= max);
            }
        });
        assert_eq!(
            receiver
                .universal_receiver()
                .channel_voice_receiver()
                .channel_notes()
                .sounding_notes()
                .count(),
            1
        );
    }
}

#[test]
fn no_message_allocates() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, own_mode(false));
    let mut copy = receiver.clone();
    let mut told = [receiver.checkpoint(), copy.checkpoint()];
    let [first, second] = &mut told;
    let (events, copied) =
        assert_no_alloc(|| (play(&mut receiver, first), play(&mut copy, second)));
    assert!(events > 1_000, "the stream does something: {events}");
    assert_eq!(copied, events);
    assert_ne!(receiver.losses(), Losses::ZERO, "and fills the receiver");
}
