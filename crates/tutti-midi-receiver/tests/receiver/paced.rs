//! A chase written a message at a time, from the record of what the target was told.

use core::ops::ControlFlow;

use tutti_midi_receiver::{CapacityMismatch, ChaseCursor, Checkpoint, PerNoteCapacity};
use tutti_midi1::parameter_number::Nrpn;
use tutti_ump::{Message, Ump};
use tutti_units::Losses;

use super::record::{any, lists, small};
use super::*;

/// With the room of [`POLY`], so that no refusal hides a difference.
fn receiver() -> Receiver<u32> {
    with_room(POLY)
}

fn with_room(config: Config) -> Receiver<u32> {
    let mut receiver = Receiver::new(Group::MIN, config);
    receiver.set_reset_lists(channel(1), lists());
    receiver
}

/// A target: what it has, and the record of it.
struct Target {
    receiver: Receiver<u32>,
    told: Checkpoint,
}

impl Target {
    fn new() -> Self {
        Self::with_room(POLY)
    }

    fn with_room(config: Config) -> Self {
        let mut told = Checkpoint::new(config);
        told.set_reset_lists(channel(1), lists());
        Self {
            receiver: with_room(config),
            told,
        }
    }

    /// Takes a message the caller sends it, outside a chase.
    fn play(&mut self, on: MidiChannel, message: ChannelVoice) {
        self.receiver.receive(on, message, 0, |_| None);
        self.told.record_sent(on, message);
    }

    /// Takes at most `count` messages of the chase from `source`, one for each call. Returns
    /// whether the chase is over.
    fn take(&mut self, source: &Receiver<u32>, cursor: &mut ChaseCursor, count: usize) -> bool {
        for _ in 0..count {
            let receiver = &mut self.receiver;
            let flow = source
                .chase_paced(&mut self.told, cursor, |packet| {
                    feed(receiver, packet);
                    ControlFlow::Break(())
                })
                .unwrap();
            if flow.is_continue() {
                return true;
            }
        }
        false
    }

    /// The same for the return to the start.
    fn return_to_start(&mut self, source: &Receiver<u32>) {
        let receiver = &mut self.receiver;
        let flow = source
            .chase_to_start_paced(&mut self.told, &mut ChaseCursor::default(), |packet| {
                feed(receiver, packet);
                ControlFlow::Continue(())
            })
            .unwrap();
        assert!(flow.is_continue());
    }

    /// Asserts that the target has all that a message can give it of what `source` has, and that
    /// the record is of the target. What it may have beside: a controller number told to it
    /// alone, and a parameter or a program the source lacks.
    fn assert_has(&self, source: &Receiver<u32>, what: &str) {
        assert_eq!(self.told, self.receiver.checkpoint(), "{what}");
        for on in MidiChannel::all() {
            let mut left = Vec::new();
            let wanted = source.channel(on);
            wanted.chase(self.receiver.channel(on), |voice| left.push(voice));
            assert_eq!(left, [], "{what}: {on:?}");
            let (had, wanted) = (self.receiver.items(on).mode, source.items(on).mode);
            assert_eq!(
                (had.omni, had.mono),
                (wanted.omni, wanted.mono),
                "{what}: {on:?}"
            );
            for (parameter, value) in source.parameters(on) {
                let had = self.receiver.parameter(on, parameter);
                assert_eq!(had, Some(value), "{what}: {on:?} {parameter:?}");
            }
            for number in (0..128).filter_map(NoteNumber::new) {
                let wanted: Vec<_> = source.per_note_values(on, number).collect();
                let had: Vec<_> = self.receiver.per_note_values(on, number).collect();
                assert_eq!(had, wanted, "{what}: {on:?} {number:?}");
            }
        }
        assert_eq!(switches(&self.receiver), switches(source), "{what}");
    }
}

/// Which pedals and switches are down or on, as a chase of the receiver says.
fn switches(receiver: &Receiver<u32>) -> Vec<(u8, u8, bool)> {
    let mut on = [[false; 6]; 16];
    receiver.chase(|packet| {
        if let Ok(Message::Midi2ChannelVoice(
            address,
            ChannelVoice::ControlChange { controller, value },
        )) = packet.decode()
            && let Some(at) = usize::from(controller.get()).checked_sub(64)
            && at < 6
        {
            on[address.channel.index()][at] = value.to_u7().is_on();
        }
    });
    let down = (0..16_u8).flat_map(|channel| (0..6_u8).map(move |at| (channel, at)));
    down.map(|(channel, at)| (channel, at + 64, on[usize::from(channel)][usize::from(at)]))
        .collect()
}

fn feed(receiver: &mut Receiver<u32>, packet: Ump) {
    let Ok(Message::Midi2ChannelVoice(address, voice)) = packet.decode() else {
        panic!("a chase message is MIDI 2.0 channel voice");
    };
    receiver.receive(address.channel, voice, 0, |_| None);
}

fn play(source: &mut Receiver<u32>, random: &mut SplitMix64, count: u64) {
    for id in 0..random.below(count) as u32 {
        let (on, message) = any(random);
        source.receive(on, message, id, |_| None);
    }
}

/// A chase taken one message at a time brings a fresh target to the source, and then has
/// nothing to write. The source plays on, the caller sends the target messages of its own, and
/// the chase starts over: it brings the target to the source again, though it was stopped half
/// way. A return to the start from there, however far the chase came, leaves no per-note value
/// and every pedal up.
#[test]
fn a_paced_chase_follows_the_record_through_stops_and_jumps() {
    for stream in 0..40_u64 {
        let mut random = SplitMix64(0x5EED ^ (stream + 1));
        let mut source = receiver();
        let mut target = Target::new();
        play(&mut source, &mut random, 120);
        assert!(target.take(&source, &mut ChaseCursor::default(), 10_000));
        target.assert_has(&source, "the first chase");
        let mut again = 0;
        let flow = source.chase_paced(&mut target.told, &mut ChaseCursor::default(), |_| {
            again += 1;
            ControlFlow::Continue(())
        });
        assert_eq!(
            (flow, again),
            (Ok(ControlFlow::Continue(())), 0),
            "stream {stream}"
        );

        play(&mut source, &mut random, 120);
        let count = random.below(8) as usize;
        target.take(&source, &mut ChaseCursor::default(), count);
        for _ in 0..random.below(10) {
            let (on, message) = any(&mut random);
            target.play(on, message);
        }
        // A target keeps what no message takes away, so a fresh one is where values are equal.
        let mut fresh = Target::new();
        let mut cursor = ChaseCursor::default();
        fresh.take(&source, &mut cursor, random.below(8) as usize);
        assert!(fresh.take(&source, &mut cursor, 10_000));
        fresh.assert_has(&source, "a chase that went on");

        assert!(target.take(&source, &mut ChaseCursor::default(), 10_000));
        target.assert_has(&source, &format!("stream {stream}, after the jump"));
        target.return_to_start(&source);
        assert_eq!(target.told, target.receiver.checkpoint(), "stream {stream}");
        for on in MidiChannel::all() {
            for number in (0..128).filter_map(NoteNumber::new) {
                assert_eq!(target.receiver.per_note_values(on, number).count(), 0);
            }
            let damper = ControllerNumber::DAMPER_PEDAL;
            assert!(!target.receiver.channel(on).controller(damper).is_on());
        }
    }
}

/// A target that has parameters the source lacks has no room for the source's: each is handed
/// out once and counted, and the chase ends.
#[test]
fn a_chase_ends_where_the_record_has_no_room() {
    let mut source = with_room(small());
    let mut target = Target::with_room(small());
    let nrpn = |index: u8| ChannelVoice::AssignableController {
        controller: Nrpn::new(U7::new(3).unwrap(), U7::new(index).unwrap()),
        value: ControlValue::MAX,
    };
    for index in 0..8 {
        source.receive(channel(0), nrpn(index), 0, |_| None);
        target.play(channel(0), nrpn(100 + index));
    }
    assert_eq!(target.told.losses(), Losses::ZERO);
    assert!(target.take(&source, &mut ChaseCursor::default(), 9));
    assert_eq!(target.told.losses(), Losses::lost(8));
}

/// A record with other room is refused at the call, and nothing is written.
#[test]
fn a_record_of_other_room_is_refused() {
    let source = with_room(small());
    let other = Config {
        per_note_values: PerNoteCapacity::new(25).unwrap(),
        ..small()
    };
    let mut told = Checkpoint::new(other);
    let flow = source.chase_paced(&mut told, &mut ChaseCursor::default(), |_| {
        panic!("a message")
    });
    assert!(matches!(flow, Err(CapacityMismatch::PerNoteValues { .. })));
}

/// A stop that keeps the sound lifts the pedals the record has down and nothing else, goes on
/// where a `Break` left it, and then has nothing to lift.
#[test]
fn lifting_the_switches_leaves_every_other_value() {
    let source = receiver();
    let mut target = Target::new();
    for (on, number, value) in [(0, 7, 33), (0, 64, 127), (0, 66, 127), (5, 67, 127)] {
        target.play(channel(on), control_change(number, value));
    }
    let mut lifted = Vec::new();
    let mut lift = |target: &mut Target| {
        let receiver = &mut target.receiver;
        source
            .lift_switches(&mut target.told, |packet| {
                let Ok(Message::Midi2ChannelVoice(address, voice)) = packet.decode() else {
                    panic!("a channel voice message");
                };
                lifted.push((address.channel.get(), voice));
                feed(receiver, packet);
                ControlFlow::Break(())
            })
            .unwrap()
    };
    while lift(&mut target).is_break() {}
    let up = |on: u8, number: u8| (on, control_change(number, 0));
    assert_eq!(lifted, [up(0, 64), up(0, 66), up(5, 67)]);
    assert_eq!(target.told, target.receiver.checkpoint());
    let volume = ControllerNumber::CHANNEL_VOLUME;
    let kept = target.receiver.channel(channel(0)).controller(volume);
    assert_eq!(kept.to_u7(), U7::new(33).unwrap());
}
