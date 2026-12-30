//! A chase written a message at a time, from the record of what the target was told.

use core::ops::ControlFlow;

use tutti_midi_receiver::ChaseRecord;
use tutti_midi_receiver::{
    CapacityMismatch, ChannelItem, ChannelValue, ChaseCursor, Checkpoint, PerNote, PerNoteCapacity,
};
use tutti_midi1::parameter_number::Nrpn;
use tutti_ump::midi2::Bank;
use tutti_ump::stream::Protocol;
use tutti_ump::translation::Translation;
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
    /// alone, a parameter the source lacks, and a bank named where the source names none.
    fn assert_has(&self, source: &Receiver<u32>, what: &str) {
        assert_eq!(self.told, self.receiver.checkpoint(), "{what}");
        for on in MidiChannel::all() {
            let mut left = Vec::new();
            let wanted = source.channel(on);
            wanted.chase(self.receiver.channel(on), |voice| left.push(voice));
            // The program goes by the bank it plays, not by whether a message named it.
            left.retain(|voice| !matches!(voice, ChannelVoice::ProgramChange { .. }));
            assert_program(source, &self.receiver, on, what);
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

/// A stop that keeps the sound lifts the pedals the record has down and nothing else, in the
/// protocol and on the Group of the cursor, goes on where a `Break` left it, and then has
/// nothing to lift.
#[test]
fn lifting_the_switches_leaves_every_other_value() {
    let other = Group::new(3).unwrap();
    for (protocol, group) in [(Protocol::Midi2, Group::MIN), (Protocol::Midi1, other)] {
        let source = receiver();
        let mut target = Target::new();
        for (on, number, value) in [(0, 7, 33), (0, 64, 127), (0, 66, 127), (5, 67, 127)] {
            target.play(channel(on), control_change(number, value));
        }
        let cursor = ChaseCursor::new(protocol).with_group(group);
        let mut lifted = Vec::new();
        let mut lift = |target: &mut Target| {
            let receiver = &mut target.receiver;
            source
                .lift_switches(&mut target.told, &cursor, |packet| {
                    let (address, voice, midi1) = match packet.decode() {
                        Ok(Message::Midi2ChannelVoice(address, voice)) => {
                            (address, Some(voice), false)
                        }
                        Ok(Message::Midi1ChannelVoice(address, voice)) => {
                            let voice = receiver.translate(address.channel, voice);
                            (address, voice, true)
                        }
                        other => panic!("a channel voice message: {other:?}"),
                    };
                    assert_eq!(midi1, protocol == Protocol::Midi1);
                    assert_eq!(address.group, group);
                    let voice = voice.expect("a message by itself");
                    lifted.push((address.channel.get(), voice));
                    receiver.receive(address.channel, voice, 0, |_| None);
                    ControlFlow::Break(())
                })
                .unwrap()
        };
        while lift(&mut target).is_break() {}
        let up = |on: u8, number: u8| (on, control_change(number, 0));
        assert_eq!(lifted, [up(0, 64), up(0, 66), up(5, 67)]);
        let mut wanted = target.receiver.checkpoint();
        wanted.set_group(group);
        assert_eq!(target.told, wanted);
        let volume = ControllerNumber::CHANNEL_VOLUME;
        let kept = target.receiver.channel(channel(0)).controller(volume);
        assert_eq!(kept.to_u7(), U7::new(33).unwrap());
    }
}

fn feed_midi1(receiver: &mut Receiver<u32>, packet: Ump) {
    let Ok(Message::Midi1ChannelVoice(address, voice)) = packet.decode() else {
        panic!("a chase for MIDI 1.0 writes MIDI 1.0 channel voice");
    };
    if let Some(voice) = receiver.translate(address.channel, voice) {
        receiver.receive(address.channel, voice, 0, |_| None);
    }
}

/// The MIDI 1.0 packets `message` translates to.
fn as_midi1(message: Option<ChannelVoice>) -> Vec<tutti_midi1::channel_voice::Message> {
    let message = message.map(|voice| Message::midi2(MidiChannel::MIN, voice));
    let packets = message.and_then(|m| m.to_midi1_soundfont(Translation::Default).ok());
    packets
        .into_iter()
        .flatten()
        .filter_map(|message| match message {
            Message::Midi1ChannelVoice(_, voice) => Some(voice),
            _ => None,
        })
        .collect()
}

/// Asserts that a MIDI 1.0 target has the source's values as MIDI 1.0 carries them.
fn assert_carried(source: &Receiver<u32>, target: &Receiver<u32>, what: &str) {
    for on in MidiChannel::all() {
        let (wanted, had) = (source.items(on), target.items(on));
        // The program goes by the bank it plays, not by whether a message named it.
        assert_program(source, target, on, what);
        for item in ChannelItem::all() {
            if item == ChannelItem::Value(ChannelValue::Program) {
                continue;
            }
            let carried = as_midi1(wanted.message(item));
            if !carried.is_empty() {
                assert_eq!(
                    as_midi1(had.message(item)),
                    carried,
                    "{what}: {on:?} {item:?}"
                );
            }
        }
        for (parameter, value) in source.parameters(on) {
            let carried = |value| {
                as_midi1(Some(ChannelVoice::AssignableController {
                    controller: Nrpn::new(U7::MIN, U7::MIN),
                    value,
                }))
            };
            let had = target.parameter(on, parameter).map(carried);
            assert_eq!(had, Some(carried(value)), "{what}: {on:?} {parameter:?}");
        }
        for number in (0..128).filter_map(NoteNumber::new) {
            for (which, value) in source.per_note_values(on, number) {
                if which == PerNote::Pressure {
                    let had = target.per_note(on, number, which);
                    assert_eq!(
                        had.map(|value| value.to_u7()),
                        Some(value.to_u7()),
                        "{what}: {on:?} {number:?}"
                    );
                }
            }
        }
    }
    assert_eq!(switches(target), switches(source), "{what}");
}

/// A selection, a Data Entry, a Bank Select or a controller by MIDI 1.0, as a caller's own messages have them.
fn any_midi1(random: &mut SplitMix64) -> Vec<(u8, u8)> {
    let seven = random.below(128) as u8;
    let (rpn, nrpn) = (random.below(3) as u8, random.below(12) as u8);
    match random.below(9) {
        // A Bank Select with no Program Change.
        8 => vec![([0, 32][random.below(2) as usize], seven)],
        0 => vec![(101, 0), (100, rpn)],
        1 => vec![(101, 0), (100, rpn), (6, seven), (38, 0)],
        2 => vec![(99, 3), (98, nrpn)],
        3 => vec![(99, 3), (98, nrpn), (6, seven), (38, seven)],
        // Half a selection.
        4 => vec![[(101, 0), (100, rpn), (99, 3), (98, nrpn)][random.below(4) as usize]],
        // Data Increment and Decrement.
        5 => vec![(96 + random.below(2) as u8, 0)],
        6 => vec![(6, seven)],
        _ => vec![([1, 7, 10, 64][random.below(4) as usize], seven)],
    }
}

/// Takes the chase of `source` for a MIDI 1.0 `target` to its end, a packet at a time, and
/// starts it over at random.
fn chase_midi1(source: &Receiver<u32>, target: &mut Target, random: &mut SplitMix64) {
    let mut cursor = ChaseCursor::new(Protocol::Midi1);
    for _ in 0..20_000 {
        let receiver = &mut target.receiver;
        let flow = source
            .chase_paced(&mut target.told, &mut cursor, |packet| {
                feed_midi1(receiver, packet);
                ControlFlow::Break(())
            })
            .unwrap();
        if flow.is_continue() {
            return;
        }
        if random.below(4) == 0 {
            cursor = ChaseCursor::new(Protocol::Midi1);
        }
    }
    panic!("the chase does not end");
}

/// The bank `on` is on. A channel that was named none is on 0/0.
fn bank_of(receiver: &Receiver<u32>, on: MidiChannel) -> Bank {
    let power_up = Bank {
        msb: U7::MIN,
        lsb: U7::MIN,
    };
    let program = receiver.channel(on).program();
    program.and_then(|program| program.bank).unwrap_or(power_up)
}

/// Asserts that `target` is on the bank `source` is on and, where either was given a program,
/// plays `source`'s, which is 0 where it was given none.
fn assert_program(source: &Receiver<u32>, target: &Receiver<u32>, on: MidiChannel, what: &str) {
    assert_eq!(bank_of(target, on), bank_of(source, on), "{what}: {on:?}");
    let number = |receiver: &Receiver<u32>| {
        let program = receiver.channel(on).program();
        program.map(|program| program.number)
    };
    let (wanted, had) = (number(source), number(target));
    if wanted.is_some() || had.is_some() {
        let wanted = wanted.unwrap_or(U7::MIN);
        assert_eq!(had, Some(wanted), "{what}: {on:?}");
    }
}

/// What a Data Entry on `on` changes in `receiver`, as MIDI 1.0 carries it: the parameter it has
/// selected there, at the value it takes, or nothing.
fn entry_reaches(receiver: &Receiver<u32>, on: MidiChannel) -> Vec<String> {
    let mut entered = receiver.clone();
    // An LSB of its own, so that no value told before is the one entered.
    for (number, value) in [(6, 7), (38, 99)] {
        feed_midi1(&mut entered, midi1_control(on, number, value));
    }
    let items = ChannelItem::all().filter_map(|item| {
        let now = as_midi1(entered.items(on).message(item));
        (now != as_midi1(receiver.items(on).message(item))).then(|| format!("{item:?} {now:?}"))
    });
    let parameters = entered.parameters(on).filter_map(|(parameter, value)| {
        let carried = |value| {
            as_midi1(Some(ChannelVoice::AssignableController {
                controller: Nrpn::new(U7::MIN, U7::MIN),
                value,
            }))
        };
        let had = receiver.parameter(on, parameter).map(carried);
        (had != Some(carried(value))).then(|| format!("{parameter:?} {:?}", carried(value)))
    });
    items.chain(parameters).collect()
}

/// A MIDI 1.0 target behind the Translator, whose chase is stopped after packets and started
/// again from the beginning, ends with the source's values as MIDI 1.0 can carry them: no
/// message is left half sent. Data Entry then reaches what it reaches at the source. So it does
/// again after the caller sent the target selections, Data Entry and controllers of its own,
/// recorded through [`Checkpoint::translate`].
#[test]
fn a_midi1_chase_brings_the_selection_and_the_values_after_the_callers_own_messages() {
    for stream in 0..40_u64 {
        let mut random = SplitMix64(0x1D1 ^ (stream + 1));
        // Both read NRPN, as a synthesizer of the source's generators does.
        let config = Config {
            reads_nrpn: true,
            ..POLY
        };
        let mut source = with_room(config);
        play(&mut source, &mut random, 120);
        for on in (0..4).map(channel) {
            let selection = match random.below(3) {
                0 => vec![],
                1 => vec![(101, 0), (100, random.below(3) as u8)],
                _ => vec![(99, 3), (98, random.below(12) as u8)],
            };
            // Half the channels have a bank that waits for a Program Change to come.
            let bank = ([0, 32][random.below(2) as usize], random.below(128) as u8);
            let bank = (random.below(2) == 0).then_some(bank);
            for (number, value) in selection.into_iter().chain(bank) {
                feed_midi1(&mut source, midi1_control(on, number, value));
            }
        }
        let mut target = Target::with_room(config);
        for round in 0..4 {
            chase_midi1(&source, &mut target, &mut random);
            let what = format!("stream {stream}, round {round}");
            assert_carried(&source, &target.receiver, &what);
            for on in (0..4).map(channel) {
                assert_eq!(
                    entry_reaches(&target.receiver, on),
                    entry_reaches(&source, on),
                    "{what}: {on:?}"
                );
            }
            // The Program Change that follows finds one bank at both.
            for on in (0..4).map(channel) {
                let next = |receiver: &Receiver<u32>| {
                    let mut entered = receiver.clone();
                    let message = tutti_midi1::channel_voice::Message::ProgramChange(U7::MAX);
                    feed_midi1(&mut entered, Message::midi1(on, message).into());
                    bank_of(&entered, on)
                };
                assert_eq!(next(&target.receiver), next(&source), "{what}: {on:?}");
            }
            for _ in 0..random.below(12) {
                let on = channel(random.below(4) as u8);
                if random.below(4) == 0 {
                    // The caller's own program, which takes the bank that waits.
                    let sent = tutti_midi1::channel_voice::Message::ProgramChange(U7::MAX);
                    feed_midi1(&mut target.receiver, Message::midi1(on, sent).into());
                    if let Some(voice) = target.told.translate(on, sent) {
                        target.told.record_sent(on, voice);
                    }
                }
                for (number, value) in any_midi1(&mut random) {
                    let packet = midi1_control(on, number, value);
                    feed_midi1(&mut target.receiver, packet);
                    let Ok(Message::Midi1ChannelVoice(_, sent)) = packet.decode() else {
                        unreachable!("a MIDI 1.0 packet");
                    };
                    if let Some(voice) = target.told.translate(on, sent) {
                        target.told.record_sent(on, voice);
                    }
                }
            }
        }
    }
}

fn midi1_control(on: MidiChannel, number: u8, value: u8) -> Ump {
    let controller = ControllerNumber::new(number).unwrap();
    let voice =
        tutti_midi1::channel_voice::Message::control_change(controller, U7::new(value).unwrap());
    Message::midi1(on, voice).into()
}

/// An app gives a channel values of a start of its own, which no message told: the walk, which
/// passes over what was never written, still finds them.
#[test]
fn a_value_taken_from_another_start_is_chased() {
    let range = Semitones::new(12.0);
    let start = ChannelSettings::DEFAULT.with_pitch_bend_sensitivity(range);
    let channel = channel(5);
    let reset = |source: &mut Receiver<u32>| {
        source.set_start(channel, &start);
        source.reset_channel(channel);
    };
    let returned = |source: &mut Receiver<u32>| {
        let item = ChannelItem::Value(ChannelValue::PitchBendSensitivity);
        source.set_start(channel, &start);
        source.return_item(channel, item, |_, _| Semitones::new(0.0));
    };
    let ways: [&dyn Fn(&mut Receiver<u32>); 2] = [&reset, &returned];
    for (way, set) in ways.into_iter().enumerate() {
        let mut source = receiver();
        set(&mut source);
        let mut target = Target::new();
        assert!(target.take(&source, &mut ChaseCursor::default(), 100));
        let had = target.receiver.channel(channel).pitch_bend_sensitivity();
        assert_eq!(had, range, "way {way}");
    }
}

/// Plays `before` to a source by MIDI 1.0, chases a new target, then plays `after` to both.
fn after_a_jump(before: &[(u8, u8)], after: &[(u8, u8)]) -> (Receiver<u32>, Target, Vec<Ump>) {
    let mut source = receiver();
    for &(number, value) in before {
        feed_midi1(&mut source, midi1_control(channel(0), number, value));
    }
    let mut target = Target::new();
    target.told = Checkpoint::for_unknown_instrument(POLY);
    let mut cursor = ChaseCursor::new(Protocol::Midi1);
    let mut sent = Vec::new();
    let flow = source.chase_paced(&mut target.told, &mut cursor, |packet| {
        feed_midi1(&mut target.receiver, packet);
        sent.push(packet);
        ControlFlow::Continue(())
    });
    assert_eq!(flow, Ok(ControlFlow::Continue(())));
    for &(number, value) in after {
        let packet = midi1_control(channel(0), number, value);
        feed_midi1(&mut source, packet);
        feed_midi1(&mut target.receiver, packet);
    }
    (source, target, sent)
}

/// M1 4.2.1, the rules for parameter numbers, 4: a transmitter may send one half alone.
#[test]
fn half_a_parameter_number_is_chased() {
    // The Coarse Tuning is RPN 0/2.
    let (source, target, _) = after_a_jump(&[(101, 0)], &[(100, 2), (6, 65)]);
    let coarse = |of: &Receiver<u32>| of.channel(channel(0)).channel_tuning();
    assert_eq!(coarse(&source), Semitones::new(1.0));
    assert_eq!(coarse(&target.receiver), Semitones::new(1.0));
}

/// A number the source was told and the target was not is written at its start's value too.
#[test]
fn a_value_stated_as_the_start_has_it_is_chased() {
    for (before, last) in [
        // The Fine Tuning at its centre, Omni Off, Poly.
        (&[(101, 0), (100, 1), (6, 64), (38, 0)][..], (38, 0)),
        (&[(124, 0)], (124, 0)),
        (&[(127, 0)], (127, 0)),
    ] {
        let (_, _, sent) = after_a_jump(before, &[]);
        let wanted = midi1_control(channel(0), last.0, last.1);
        assert!(sent.contains(&wanted), "{sent:?}");
    }
    // This receiver has no Omni On, and does not say the opposite of what it heard.
    assert_eq!(after_a_jump(&[(124, 0), (125, 0)], &[]).2, []);
}

/// RP-015: a Reset All Controllers states a value for each control it names, also where the
/// source had it there before, so an instrument that stood elsewhere gets it.
#[test]
fn what_a_reset_all_controllers_puts_back_is_chased() {
    let (_, _, sent) = after_a_jump(&[(121, 0)], &[]);
    let mut heard = receiver();
    for (number, value) in [(11, 5), (1, 90), (64, 127)] {
        feed_midi1(&mut heard, midi1_control(channel(0), number, value));
    }
    let bend = ChannelVoice::PitchBend(BendValue::MAX);
    heard.receive(channel(0), bend, 0, |_| None);
    for &packet in &sent {
        feed_midi1(&mut heard, packet);
    }
    let settings = heard.channel(channel(0));
    let value = |number| {
        settings
            .controller(ControllerNumber::new(number).unwrap())
            .to_u7()
            .get()
    };
    assert_eq!([1, 11, 64].map(value), [0, 127, 0], "{sent:?}");
    assert_eq!(settings.pitch_bend().get(), 0.0);
}

/// A device keeps the halves of an RPN and of an NRPN apart, so both are chased, the one that
/// came last after the other.
#[test]
fn the_halves_of_both_kinds_of_number_are_chased() {
    // Half of the Fine Tuning (RPN 0/1), then half of an NRPN, then the rest of the first.
    let (source, target, _) = after_a_jump(&[(101, 0), (98, 2)], &[(100, 1), (6, 96), (38, 0)]);
    let fine = |of: &Receiver<u32>| of.channel(channel(0)).channel_tuning();
    assert_eq!(fine(&source), Semitones::new(0.5));
    assert_eq!(fine(&target.receiver), Semitones::new(0.5));
    // An RPN selected whole, with half an NRPN after it: Data Entry reaches nothing.
    let before = [(101, 0), (100, 2), (99, 3)];
    let (source, target, _) = after_a_jump(&before, &[(6, 70), (38, 0)]);
    assert_eq!(fine(&source), Semitones::new(0.0));
    assert_eq!(fine(&target.receiver), Semitones::new(0.0));
}

/// The kind of record it is counts, for two that were told the same.
#[test]
fn a_record_of_an_unknown_instrument_is_no_fresh_one() {
    let mut unknown = Checkpoint::for_unknown_instrument(POLY);
    assert_ne!(unknown, Checkpoint::new(POLY));
    unknown.reset();
    assert_eq!(unknown, Checkpoint::for_unknown_instrument(POLY));
}

/// A jump anywhere in a stream of parameter numbers and Data Entry leaves the tunings and the
/// bend range where playing it through does, on an instrument at the start.
#[test]
fn a_jump_anywhere_leaves_the_registered_parameters_as_playing_through_does() {
    let mut random = SplitMix64(0x5E1EC7);
    let mut any = |most: u64| -> Vec<(u8, u8)> {
        let count = random.below(most);
        (0..count)
            .flat_map(|_| match random.below(7) {
                at @ 0..4 => vec![(98 + at as u8, random.below(3) as u8)],
                // The MSB and the LSB together: an LSB alone after a step joins the last MSB
                // entered, which no message carries.
                4 => vec![
                    (6, 60 + random.below(9) as u8),
                    (38, random.below(128) as u8),
                ],
                at => vec![(91 + at as u8, 0)],
            })
            .collect()
    };
    for jump in 0..4_000 {
        let (before, after) = (any(8), any(6));
        let (source, target, sent) = after_a_jump(&before, &after);
        let told = |of: &Receiver<u32>| {
            let settings = of.channel(channel(0));
            (settings.channel_tuning(), settings.pitch_bend_sensitivity())
        };
        assert_eq!(
            told(&target.receiver),
            told(&source),
            "jump {jump}: {before:?}, then {after:?}: {sent:?}"
        );
    }
}
