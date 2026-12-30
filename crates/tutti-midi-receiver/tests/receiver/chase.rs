//! What a receiver tells its successor.

use core::ops::ControlFlow;
use tutti_midi_receiver::ItemSet;
use tutti_midi_receiver::PutBacks;
use tutti_midi_receiver::{ChaseCursor, ChaseRecord, Checkpoint, Program, System};
use tutti_midi_set::Set;
use tutti_midi1::U14;
use tutti_midi1::channel_mode::{Mode, NumberOfChannels};
use tutti_midi1::channel_voice as midi1_voice;
use tutti_midi1::data_types::U4;
use tutti_midi1::parameter_number::Nrpn;
use tutti_midi1::system::{Common, MessageType, QuarterFrame};
use tutti_ump::Message;
use tutti_ump::midi2::{PerNoteManagement, RegisteredPerNoteController};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;

use super::*;

/// A Control Change of `number` with all 32 bits of `value`.
fn full_change(number: u8, value: ControlValue) -> ChannelVoice {
    ChannelVoice::control_change(ControllerNumber::new(number).unwrap(), value)
}

/// The messages a chase writes, as their channel and message.
fn chase(rig: &Rig) -> Vec<(u8, ChannelVoice)> {
    let mut messages = Vec::new();
    rig.receiver.chase(|ump| match ump.decode() {
        Ok(Message::Midi2ChannelVoice(address, voice)) => {
            assert_eq!(address.group, Group::MIN);
            messages.push((address.channel.get(), voice));
        }
        other => panic!("a chase message is MIDI 2.0 channel voice: {other:?}"),
    });
    messages
}

/// A receiver fed the chase has every channel's state, pedals, switches, waiting Portamento
/// Control and modes.
#[test]
fn a_fresh_receiver_fed_the_chase_has_the_same_channels() {
    let mut source = Rig::new(POLY);
    for (on, controller, value) in [
        (0, 7, 33),
        (0, 39, 5),
        (0, 10, 100),
        (0, 11, 60),
        (0, 1, 90),
        (0, 33, 17),
        (0, 5, 40),
        (0, 65, 127),
        (0, 67, 127),
        (0, 68, 127),
        (0, 69, 127),
        (0, 64, 127),
        (0, 84, 61),
        (3, 7, 12),
        (4, 126, 1),
        (15, 42, 99),
    ] {
        source.send(on, control_change(controller, value));
    }
    source.send(2, registered(0, (7 << 25) | (25 << 18)));
    source.send(2, registered(1, 0x1234 << 18));
    source.send(2, registered(2, 70 << 25));
    source.send(2, registered(3, 5 << 25));
    source.send(2, registered(4, 2 << 25));
    source.send(2, registered(5, (3 << 25) | (64 << 18)));
    source.send(2, bend(0xC000_0000));
    source.send(
        2,
        ChannelVoice::ChannelPressure(ControlValue::new(0x4000_0000)),
    );

    let messages = chase(&source);
    assert!(messages.len() <= source.receiver.config().chase_messages());
    let mut successor = Rig::new(POLY);
    for (on, voice) in messages {
        successor.send(on, voice);
    }
    for number in 0..16 {
        let on = channel(number);
        assert_eq!(
            successor.receiver.channel(on),
            source.receiver.channel(on),
            "{number}"
        );
        let (source, successor) = (
            source.receiver.channel_notes(),
            successor.receiver.channel_notes(),
        );
        assert_eq!(
            (
                successor.mode(on),
                successor.is_damper_down(on),
                successor.is_soft_down(on),
                successor.is_portamento_on(on),
                successor.is_hold_2_down(on),
                successor.is_legato_on(on),
                successor.portamento_source(on),
            ),
            (
                source.mode(on),
                source.is_damper_down(on),
                source.is_soft_down(on),
                source.is_portamento_on(on),
                source.is_hold_2_down(on),
                source.is_legato_on(on),
                source.portamento_source(on),
            ),
            "{number}"
        );
    }
}

/// A receiver nobody told anything has nothing to chase.
#[test]
fn a_fresh_receiver_chases_nothing() {
    assert_eq!(chase(&Rig::new(POLY)), []);
}

/// A chase writes what differs from its target, and a number told is not one told nothing. So
/// a fresh successor is told each controller moved and put back, once, at the value it has, and
/// no value that is not a number's; a successor that has been told the same is sent nothing.
#[test]
fn a_value_put_back_to_the_start_is_chased_as_told() {
    let mut source = Rig::new(POLY);
    // Modulation and Pan are put back as MIDI 1.0 pairs, which is how they start.
    for (controller, value) in [(1, 90), (1, 0), (33, 0), (10, 1), (10, 64), (42, 0)] {
        source.send(0, control_change(controller, value));
    }
    source.send(0, control_change(71, 40));
    source.send(0, control_change(71, 64));
    source.send(0, bend(u32::MAX));
    source.send(0, bend(0x8000_0000));
    source.send(0, ChannelVoice::ChannelPressure(ControlValue::MAX));
    source.send(0, ChannelVoice::ChannelPressure(ControlValue::MIN));
    source.send(0, registered(0, 12 << 25));
    source.send(0, registered(0, 2 << 25));
    let told = [(1, 0), (33, 0), (10, 64), (42, 0), (71, 64)];
    assert_eq!(
        chase(&source),
        told.map(|(number, value)| (0, control_change(number, value)))
    );

    let start = ChannelSettings::DEFAULT;
    let mut messages = Vec::new();
    let target = *source.receiver.channel(channel(0));
    source
        .receiver
        .channel(channel(0))
        .chase(&target, |voice| messages.push(voice));
    assert_eq!(messages, []);
    // A target told them that then moved is sent the value alone, not the others again.
    let mut moved = target;
    moved.set_controller_midi1(ControllerNumber::SOUND_CONTROLLER_2, U7::new(40).unwrap());
    source
        .receiver
        .channel(channel(0))
        .chase(&moved, |voice| messages.push(voice));
    assert_eq!(messages, [control_change(71, 64)]);
    assert_ne!(*source.receiver.channel(channel(0)), start);
}

/// A controller value an app or a format puts in the start counts as told there: a fresh
/// receiver reads it, two with the same start chase nothing to each other, and a return to the
/// start by `reset`, `reset_channel` or `reset_controller` takes what was told from the start.
#[test]
fn a_start_carries_told_numbers() {
    let given = ControllerNumber::SOUND_CONTROLLER_5;
    let other = ControllerNumber::new(20).unwrap();
    let mut start = ChannelSettings::DEFAULT;
    start.set_controller(given, ControlValue::CENTER);
    let config = Config { start, ..POLY };
    let mut rig = Rig::new(config);
    let told = |rig: &Rig, number| rig.receiver.channel(channel(0)).last_received(number);
    assert_eq!(told(&rig, given), Some(ControlValue::CENTER));
    assert_eq!(told(&rig, other), None);
    assert_eq!(chase(&rig), []);

    for return_to_start in [
        |rig: &mut Rig| {
            rig.receiver.reset();
        },
        |rig: &mut Rig| {
            rig.receiver.reset_channel(channel(0));
        },
    ] {
        rig.send(0, control_change(given.get(), 1));
        rig.send(0, control_change(other.get(), 1));
        assert!(told(&rig, other).is_some());
        return_to_start(&mut rig);
        assert_eq!(told(&rig, given), Some(ControlValue::CENTER));
        assert_eq!(told(&rig, other), None);
    }

    let mut settings = start;
    settings.set_controller(other, ControlValue::MIN);
    assert_ne!(settings, start, "told the value it started with");
    settings.reset_controller(other, &start);
    assert_eq!(settings, start);
}

/// The mode of the Basic Channel is carried both ways, Omni and Mono, and `reset` returns the
/// configured one.
#[test]
fn a_moved_mode_of_the_basic_channel_is_chased() {
    let one = |mode| Config {
        channel_notes: POLY
            .channel_notes
            .with_basic_channels(midi1::BasicChannels::One(
                midi1::Instrument::new(channel(2)).with_mode(mode),
            )),
        ..POLY
    };
    for (moved, mode) in [(125, Mode::OmniOnPoly), (126, Mode::OmniOffMono)] {
        let mut source = Rig::new(one(Mode::OmniOffPoly));
        source.send(2, control_change(moved, 1));
        let mut successor = Rig::new(one(Mode::OmniOffPoly));
        for (on, voice) in chase(&source) {
            successor.send(on, voice);
        }
        assert_eq!(successor.receiver.channel_notes().mode(channel(2)), mode);
        successor.receiver.reset();
        assert_eq!(
            successor.receiver.channel_notes().mode(channel(2)),
            Mode::OmniOffPoly
        );
    }
}

/// [`Receiver::chase_from`] writes what tells a successor whose channels were given other
/// initial values and modes: here every channel in Mono with a narrower Volume, told of a
/// writer in Poly, whose channel 4 alone is in Mono.
#[test]
fn a_chase_from_a_status_brings_a_successor_in_that_status_here() {
    let status = ChannelSettings::DEFAULT.with_midi1(
        ControllerNumber::CHANNEL_VOLUME,
        const { U7::new(10).unwrap() },
    );
    let every: Set<MidiChannel> = MidiChannel::all().collect();
    let mut source = Rig::new(POLY);
    let mut successor = Rig::new(POLY);
    for on in MidiChannel::all() {
        source.receiver.set_start(on, &status);
        source.receiver.reset_channel(on);
        successor.receiver.set_start(on, &status);
        successor.receiver.reset_channel(on);
        successor.receiver.set_mono(on, true);
    }
    source.send(4, control_change(126, 1));
    source.send(2, control_change(7, 90));
    let mut messages = Vec::new();
    source.receiver.chase_from(every, |ump| messages.push(ump));
    for ump in messages {
        let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() else {
            panic!("a chase message is MIDI 2.0 channel voice")
        };
        successor.send(address.channel.get(), voice);
    }
    for on in MidiChannel::all() {
        let differs = successor
            .receiver
            .items(on)
            .differences(&source.receiver.items(on));
        assert_eq!(differs, ItemSet::EMPTY, "{on:?}");
        assert_eq!(
            successor.receiver.channel_notes().mode(on),
            source.receiver.channel_notes().mode(on),
            "{on:?}"
        );
    }
}

/// A pedal or switch is chased in the position the channel notes have it in: with the value the
/// channel was told where that says the same, and not at all once the position was forgotten.
#[test]
fn a_pedal_is_chased_in_the_position_the_notes_have_it() {
    let mut source = Rig::new(POLY);
    source.send(0, control_change(64, 100));
    source.send(0, control_change(66, 90));
    let fed_from = |source: &Rig| {
        let mut successor = Rig::new(POLY);
        for (on, voice) in chase(source) {
            successor.send(on, voice);
        }
        successor
    };
    let successor = fed_from(&source);
    let notes = successor.receiver.channel_notes();
    assert!(notes.is_damper_down(channel(0)) && notes.is_sostenuto_down(channel(0)));
    for controller in [ControllerNumber::DAMPER_PEDAL, ControllerNumber::SOSTENUTO] {
        assert_eq!(
            successor
                .receiver
                .channel(channel(0))
                .controller(controller),
            source.receiver.channel(channel(0)).controller(controller)
        );
    }
    source.receiver.forget_notes();
    let successor = fed_from(&source);
    assert!(
        !successor
            .receiver
            .channel_notes()
            .is_damper_down(channel(0))
    );
}

/// A receiver fed the chase starts a note with every per-note value the source's note would
/// start with: all 256 assignable controllers of one number, a registered one, the pitch, the
/// bend and the pressure. A pressure of 0 and a centred bend that were told are values too.
///
/// Spec: m2-104/rx/per-note-controllers
#[test]
fn a_chase_carries_the_per_note_values() {
    let mut source = Rig::new(POLY);
    let note = key(60);
    for controller in 0..=u8::MAX {
        let value = ControlValue::new(1 + u32::from(controller));
        source.send(
            2,
            ChannelVoice::AssignablePerNoteController {
                note,
                controller,
                value,
            },
        );
    }
    let told = [
        ChannelVoice::RegisteredPerNoteController {
            note,
            controller: MaybeReserved::Value(RegisteredPerNoteController::Pitch7_25),
            value: ControlValue::new(62 << 25),
        },
        ChannelVoice::PerNotePitchBend {
            note,
            value: BendValue::new(0xC000_0000),
        },
        ChannelVoice::PolyPressure {
            note,
            value: ControlValue::MAX,
        },
    ];
    for message in told {
        source.send(2, message);
    }
    let messages = chase(&source);
    assert_eq!(messages.len(), 256 + 3);
    assert!(messages.len() <= source.receiver.config().chase_messages());
    let mut successor = Rig::new(POLY);
    for (on, voice) in messages {
        successor.send(on, voice);
    }
    assert!(
        successor
            .receiver
            .per_note_values(channel(2), note)
            .eq(source.receiver.per_note_values(channel(2), note))
    );
    assert_eq!(successor.send(2, note_on(60)), source.send(2, note_on(60)));

    let mut quiet = Rig::new(POLY);
    quiet.send(
        0,
        ChannelVoice::PolyPressure {
            note,
            value: ControlValue::MIN,
        },
    );
    quiet.send(
        0,
        ChannelVoice::PerNotePitchBend {
            note,
            value: BendValue::CENTER,
        },
    );
    let mut successor = Rig::new(POLY);
    for (on, voice) in chase(&quiet) {
        successor.send(on, voice);
    }
    let values = |rig: &Rig| -> Vec<_> { rig.receiver.per_note_values(channel(0), note).collect() };
    assert_eq!(values(&quiet).len(), 2);
    assert_eq!(values(&successor), values(&quiet));
}

/// A target that was fed the chase, then what a return to the start writes, has every value of
/// the start again: the settings, the modes, the pedals and no per-note value. A parameter has
/// no value at the start and no message takes one away, so the target keeps it.
#[test]
fn a_return_to_the_start_puts_a_chased_target_back() {
    let fresh = Rig::new(POLY);
    assert_eq!(to_start(&fresh), []);

    let mut source = Rig::new(POLY);
    for (on, controller, value) in [
        (0, 7, 33),
        (0, 39, 5),
        (0, 64, 127),
        (0, 65, 127),
        (4, 126, 1),
    ] {
        source.send(on, control_change(controller, value));
    }
    source.send(2, registered(0, 7 << 25));
    source.send(2, registered(2, 70 << 25));
    source.send(2, bend(0xC000_0000));
    source.send(2, ChannelVoice::ChannelPressure(ControlValue::MAX));
    let note = key(60);
    source.send(
        3,
        ChannelVoice::PerNotePitchBend {
            note,
            value: BendValue::MAX,
        },
    );
    source.send(
        3,
        ChannelVoice::PolyPressure {
            note,
            value: ControlValue::MAX,
        },
    );
    source.send(
        5,
        ChannelVoice::AssignableController {
            controller: Nrpn::new(U7::new(1).unwrap(), U7::new(2).unwrap()),
            value: ControlValue::MAX,
        },
    );

    let mut target = Rig::new(POLY);
    for (on, message) in chase(&source) {
        target.send(on, message);
    }
    for (on, message) in to_start(&source) {
        target.send(on, message);
    }
    for number in 0..16 {
        let on = channel(number);
        let mut left = Vec::new();
        let start = fresh.receiver.channel(on);
        start.chase(target.receiver.channel(on), |voice| left.push(voice));
        assert_eq!(left, [], "channel {number}");
        assert_eq!(
            target.receiver.items(on).mode,
            fresh.receiver.items(on).mode,
            "channel {number}"
        );
    }
    // The damper is up: a note released now does not sustain.
    target.send(0, note_on(60));
    let off = target.send(0, note_off(60));
    assert!(
        off.iter()
            .any(|event| matches!(event, Event::Note(midi1::Event::Release { .. }))),
        "{off:?}"
    );
    assert_eq!(target.receiver.per_note_values(channel(3), note).count(), 0);
    assert_eq!(target.receiver.parameters(channel(5)).count(), 1);

    // One channel's alone, for before a `reset_channel`.
    let mut one = Vec::new();
    source.receiver.chase_channel_to_start(channel(3), |ump| {
        one.push(ump.decode());
    });
    let [Ok(Message::Midi2ChannelVoice(address, voice))] = one[..] else {
        panic!("one message: {one:?}");
    };
    assert_eq!(address.channel, channel(3));
    assert_eq!(voice, PerNoteManagement::Reset.voice(note));
}

/// The messages a return to the start writes, as their channel and message.
fn to_start(rig: &Rig) -> Vec<(u8, ChannelVoice)> {
    let mut messages = Vec::new();
    rig.receiver.chase_to_start(|ump| match ump.decode() {
        Ok(Message::Midi2ChannelVoice(address, voice)) => {
            messages.push((address.channel.get(), voice));
        }
        other => panic!("a chase message is MIDI 2.0 channel voice: {other:?}"),
    });
    messages
}

/// Local Control is a value a channel keeps: a chase carries it where it was told,
/// Reset All Controllers leaves it (RP-015), and a return to the start writes it only where it
/// differs from the start, so that a keyboard's own sound is not switched by surprise.
#[test]
fn local_control_is_chased_and_returned_only_where_told() {
    let local = ControllerNumber::LOCAL_CONTROL;
    let off = control_change(local.get(), 0);
    let on = |rig: &Rig| rig.receiver.channel(channel(0)).local_control();

    let mut source = Rig::new(POLY);
    source.send(0, control_change(7, 3));
    let of_local = |messages: Vec<(u8, ChannelVoice)>| -> Vec<(u8, ChannelVoice)> {
        let is_local = |message: &ChannelVoice| matches!(message, ChannelVoice::ControlChange { controller, .. } if *controller == local);
        messages.into_iter().filter(|(_, m)| is_local(m)).collect()
    };
    assert_eq!(of_local(to_start(&source)), []);

    source.send(0, off);
    assert!(!on(&source));
    source.send(0, control_change(121, 0));
    assert!(!on(&source), "Reset All Controllers leaves Local Control");
    assert_eq!(of_local(chase(&source)), [(0, off)]);
    let mut target = Rig::new(POLY);
    for (number, message) in chase(&source) {
        target.send(number, message);
    }
    assert!(!on(&target));
    let back = of_local(to_start(&source));
    assert_eq!(
        back,
        [(0, ChannelVoice::control_change(local, ControlValue::MAX))]
    );
    for (number, message) in back {
        target.send(number, message);
    }
    assert!(on(&target));
}

/// What System Common messages told is in the checkpoint, and no chase writes it: a Song
/// Position would move another sequencer.
#[test]
fn a_chase_writes_nothing_of_the_system() {
    let mut source = Rig::new(POLY);
    source
        .receiver
        .receive_system(Common::SongSelect(U7::new(3).unwrap()));
    source
        .receiver
        .receive_system(Common::SongPositionPointer(U14::new(96).unwrap()));
    for piece in 0..8 {
        let frame = QuarterFrame::new(MessageType::new(piece).unwrap(), U4::new(1).unwrap());
        source.receiver.receive_system(Common::QuarterFrame(frame));
    }

    let mut packets = 0;
    source.receiver.chase(|_| packets += 1);
    source.receiver.chase_to_start(|_| packets += 1);
    let mut told = Checkpoint::new(source.receiver.config());
    let paced = source
        .receiver
        .chase_paced(&mut told, &mut ChaseCursor::default(), |_| {
            packets += 1;
            ControlFlow::Continue(())
        });
    assert_eq!(paced, Ok(ControlFlow::Continue(())));
    assert_eq!(packets, 0);
    assert_eq!(told.system(), System::default());

    let saved = source.receiver.checkpoint();
    assert_eq!(saved.system(), source.receiver.system());
    source.receiver.reset();
    assert_eq!(source.receiver.system(), System::default());
    assert_eq!(source.receiver.restore(&saved), Ok(()));
    assert_eq!(source.receiver.system(), saved.system());
}

/// Mono Mode On says on how many channels an instrument plays (MIDI 1.0 p. 22), so a count that
/// alone differs from the one it started with is a mode to chase. One that has no Mode 4 and
/// ignores the request starts in Poly, and a fresh one chases nothing.
///
/// Spec: m2-101/9.7.2#6
#[test]
fn a_count_of_channels_that_alone_differs_from_the_start_is_chased() {
    let four = NumberOfChannels::new(4).unwrap();
    let config = |mode_4| {
        let instrument = midi1::Instrument::new(channel(0))
            .with_mode(Mode::OmniOffMono)
            .with_mode_4(mode_4);
        Config {
            channel_notes: POLY
                .channel_notes
                .with_basic_channels(midi1::BasicChannels::One(instrument)),
            ..POLY
        }
    };
    let ignored = Rig::new(config(midi1::Mode4::Ignored));
    assert_eq!(chase(&ignored), []);

    let mut rig = Rig::new(config(midi1::Mode4::Voices(four)));
    assert_eq!(chase(&rig), []);
    rig.send(0, control_change(126, 3));
    assert_eq!(chase(&rig), [(0, control_change(126, 3))]);
}

/// A target that was just reset was told nothing, so the record of it is a new one, made
/// without allocating.
#[test]
fn a_reset_record_is_a_new_one() {
    let mut source = Rig::new(POLY);
    source.send(1, control_change(7, 1));
    source.send(1, control_change(126, 1));
    source.send(2, bend(u32::MAX));
    source.send(2, registered(0, 12 << 25));
    source.send(3, control_change(64, 127));
    let new = Checkpoint::new(source.receiver.config());
    let record = |record: &mut Checkpoint| {
        let mut cursor = ChaseCursor::default();
        let done = source
            .receiver
            .chase_paced(record, &mut cursor, |_| ControlFlow::Continue(()));
        assert_eq!(done, Ok(ControlFlow::Continue(())));
    };
    let mut sent = new.clone();
    record(&mut sent);
    assert_ne!(sent, new);
    let as_new = sent.clone();

    assert_no_alloc::assert_no_alloc(|| sent.reset());
    assert_eq!(sent, new);
    record(&mut sent);
    assert_eq!(sent, as_new);
}

/// A record that skips a channel is sent nothing of it, the parameter selection MIDI 1.0 ends on
/// included, and keeps nothing of it: the next walk that does not skip the channel writes it all.
#[test]
fn a_skipped_channel_is_written_by_the_next_walk() {
    let mut source = Rig::new(POLY);
    for (number, value) in [(101, 0), (100, 0), (6, 12), (7, 20), (101, 0), (100, 1)] {
        let message = midi1_voice::Message::control_change(
            ControllerNumber::new(number).unwrap(),
            U7::new(value).unwrap(),
        );
        if let Some(message) = source.receiver.translate(channel(1), message) {
            source.receiver.receive(channel(1), message, 1, |_| None);
        }
    }
    let mut record = Skipping {
        sent: Checkpoint::new(source.receiver.config()),
        channel: Some(channel(1)),
    };
    let walk = |record: &mut Skipping| {
        let mut packets = 0;
        let mut cursor = ChaseCursor::new(Protocol::Midi1);
        let done = source.receiver.chase_paced(record, &mut cursor, |_| {
            packets += 1;
            ControlFlow::Continue(())
        });
        assert_eq!(done, Ok(ControlFlow::Continue(())));
        packets
    };
    assert_eq!(walk(&mut record), 0);
    assert_eq!(record.sent, Checkpoint::new(source.receiver.config()));
    record.channel = None;
    assert!(walk(&mut record) > 0);
    assert_eq!(walk(&mut record), 0);
}

struct Skipping {
    sent: Checkpoint,
    channel: Option<MidiChannel>,
}

impl ChaseRecord for Skipping {
    fn channel_voice(&self) -> &Receiver<u8> {
        self.sent.channel_voice()
    }

    fn record_put_backs(&mut self, put_backs: PutBacks) {
        self.sent.record_put_backs(put_backs);
    }

    fn set_group(&mut self, group: Group) {
        self.sent.set_group(group);
    }

    fn translate(
        &mut self,
        channel: MidiChannel,
        message: midi1_voice::Message,
    ) -> Option<ChannelVoice> {
        self.sent.translate(channel, message)
    }

    fn record_sent(&mut self, channel: MidiChannel, message: ChannelVoice) {
        self.sent.record_sent(channel, message);
    }

    fn skips_channel(&self, channel: MidiChannel) -> bool {
        self.channel == Some(channel)
    }
}

/// A pair comes out of a chase as a pair, so each number of it reads there as it does here, in
/// both protocols. A value only MIDI 2.0 can carry is told at full width there.
#[test]
fn a_chase_leaves_each_number_told_as_the_source_was() {
    let seven = |value| ControlValue::from(U7::new(value).unwrap());
    let word = ControlValue::new(0x8123_4567);
    let number = |raw| ControllerNumber::new(raw).unwrap();
    for protocol in [Protocol::Midi1, Protocol::Midi2] {
        let mut source = Rig::new(POLY);
        // Reset All Controllers leaves Expression a pair; Volume becomes one by its LSB.
        source.send(0, full_change(121, ControlValue::MIN));
        source.send(0, full_change(7, seven(100)));
        source.send(0, full_change(39, seven(65)));
        if protocol == Protocol::Midi2 {
            source.send(0, full_change(10, word));
        }

        let mut target = Rig::new(POLY);
        let mut told = Checkpoint::new(source.receiver.config());
        let mut cursor = ChaseCursor::new(protocol);
        let done = source
            .receiver
            .chase_paced(&mut told, &mut cursor, |packet| {
                match packet.decode() {
                    Ok(Message::Midi1ChannelVoice(address, message)) => {
                        if let Some(message) = target.receiver.translate(address.channel, message) {
                            target
                                .receiver
                                .receive(address.channel, message, 1, |_| None);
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

        let read = |rig: &Rig, raw| rig.receiver.channel(channel(0)).last_received(number(raw));
        assert_eq!(read(&source, 7), Some(seven(100)));
        assert_eq!(read(&source, 11), Some(seven(127)));
        for raw in [7, 39, 10, 11, 43] {
            assert_eq!(
                read(&target, raw),
                read(&source, raw),
                "{protocol:?} CC {raw}"
            );
        }
    }
}

/// A Bank Select waits for its Program Change (M2-104 Appendix D.3.4), so a chase between the two
/// writes it, after the program the channel has now. A MIDI 2.0 target keeps no such state.
#[test]
fn a_chase_between_bank_select_and_program_change_brings_the_waiting_bank() {
    let feed = |receiver: &mut Receiver<u32>, message| {
        if let Some(message) = receiver.translate(channel(1), message) {
            receiver.receive(channel(1), message, 1, |_| None);
        }
    };
    let program = |number| midi1_voice::Message::ProgramChange(U7::new(number).unwrap());
    let select = |number, value| {
        let number = ControllerNumber::new(number).unwrap();
        midi1_voice::Message::control_change(number, U7::new(value).unwrap())
    };
    let mut source = Rig::new(POLY);
    for message in [select(0, 1), program(10), select(0, 121), select(32, 2)] {
        feed(&mut source.receiver, message);
    }
    for protocol in [Protocol::Midi1, Protocol::Midi2] {
        let mut target = Rig::new(POLY);
        let mut told = Checkpoint::new(source.receiver.config());
        let mut chase = |target: &mut Receiver<u32>| {
            let mut packets = Vec::new();
            let mut cursor = ChaseCursor::new(protocol);
            let done = source
                .receiver
                .chase_paced(&mut told, &mut cursor, |packet| {
                    packets.push(packet);
                    ControlFlow::Continue(())
                });
            assert_eq!(done, Ok(ControlFlow::Continue(())));
            for &packet in &packets {
                match packet.decode() {
                    Ok(Message::Midi1ChannelVoice(_, message)) => feed(target, message),
                    Ok(Message::Midi2ChannelVoice(address, message)) => {
                        target.receive(address.channel, message, 1, |_| None);
                    }
                    other => panic!("{other:?}"),
                }
            }
            packets.len()
        };
        assert!(chase(&mut target.receiver) > 0);
        assert_eq!(chase(&mut target.receiver), 0);
        if protocol == Protocol::Midi1 {
            // The record read the two halves as the target did.
            assert_eq!(told.translate(channel(1), program(11)), {
                let mut heard = source.receiver.clone();
                heard.translate(channel(1), program(11))
            });
            let mut heard = source.receiver.clone();
            feed(&mut heard, program(11));
            feed(&mut target.receiver, program(11));
            assert_eq!(
                target.receiver.channel(channel(1)).program(),
                heard.channel(channel(1)).program()
            );
        }
    }
}

/// A Program Change that names no bank plays the bank the channel is on. So a chase from a
/// source that names none, which is a song back at its start, takes the target off another: off
/// the bank of its program, and off a Bank Select that waits.
#[test]
fn a_chase_from_a_source_without_a_bank_takes_the_target_back_to_the_start_bank() {
    let on = channel(1);
    let feed = |receiver: &mut Receiver<u32>, message| {
        if let Some(message) = receiver.translate(on, message) {
            receiver.receive(on, message, 1, |_| None);
        }
    };
    let program = |number| midi1_voice::Message::ProgramChange(U7::new(number).unwrap());
    let select =
        midi1_voice::Message::control_change(ControllerNumber::BANK_SELECT, U7::new(8).unwrap());
    // Channels that start on 0/0, which no message names, and on bank 3.
    let bank = tutti_ump::midi2::Bank {
        msb: U7::new(3).unwrap(),
        lsb: U7::MIN,
    };
    let start = ChannelSettings::DEFAULT.with_program(Program {
        bank: Some(bank),
        number: U7::MIN,
    });
    let on_bank = Config { start, ..POLY };
    let ways: [(Config, u8); 2] = [(POLY, 0), (on_bank, 3)];
    // The target got a program of bank 8, or only the Bank Select for one, or both.
    let later: [&[_]; 3] = [
        &[select, program(9)],
        &[select],
        &[select, program(9), select],
    ];
    for ((config, start), sent) in ways
        .into_iter()
        .flat_map(|way| later.map(|sent| (way, sent)))
    {
        for protocol in [Protocol::Midi1, Protocol::Midi2] {
            for to_start in [false, true] {
                if protocol == Protocol::Midi2 && sent.len() == 1 {
                    // A MIDI 2.0 Program Change names its bank, so none waits.
                    continue;
                }
                let what = format!("{start} {sent:?} {protocol:?} {to_start}");
                let mut source = Rig::new(config);
                if !to_start {
                    feed(&mut source.receiver, program(5));
                }
                let mut target = Rig::new(config);
                let mut told = Checkpoint::new(config);
                for &message in sent {
                    feed(&mut target.receiver, message);
                    if let Some(message) = told.translate(on, message) {
                        told.record_sent(on, message);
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
                // The song's own Program Change, which names no bank.
                if protocol == Protocol::Midi1 {
                    feed(&mut target.receiver, program(5));
                } else {
                    let message = ChannelVoice::ProgramChange {
                        program: U7::new(5).unwrap(),
                        bank: None,
                    };
                    target.receiver.receive(on, message, 1, |_| None);
                }
                let played = target.receiver.channel(on).program().unwrap();
                let msb = played.bank.map_or(0, |bank| bank.msb.get());
                assert_eq!((played.number.get(), msb), (5, start), "{what}");
            }
        }
    }
}

/// A channel given no program plays the one it starts with, or else program 0. So a chase from
/// a source given none, which is a song back before its first Program Change, takes a target
/// that was told another back to it, and writes a target told none no program.
#[test]
fn a_chase_from_a_source_without_a_program_takes_the_target_back_to_the_start_program() {
    let on = channel(1);
    let own = ChannelSettings::DEFAULT.with_program(Program {
        bank: None,
        number: U7::new(40).unwrap(),
    });
    let ways = [(POLY, 0), (Config { start: own, ..POLY }, 40)];
    for (config, start) in ways {
        for protocol in [Protocol::Midi1, Protocol::Midi2] {
            for told_one in [false, true] {
                let what = format!("{start} {protocol:?} {told_one}");
                let source = Rig::new(config);
                let mut told = Checkpoint::new(config);
                if told_one {
                    told.record_sent(
                        on,
                        ChannelVoice::ProgramChange {
                            program: U7::new(9).unwrap(),
                            bank: None,
                        },
                    );
                }
                let mut sent = Vec::new();
                let mut cursor = ChaseCursor::new(protocol);
                let done = source
                    .receiver
                    .chase_paced(&mut told, &mut cursor, |packet| {
                        sent.push(packet);
                        ControlFlow::Continue(())
                    });
                assert_eq!(done, Ok(ControlFlow::Continue(())), "{what}");
                let programs: Vec<u8> = sent
                    .iter()
                    .filter_map(|packet| match packet.decode() {
                        Ok(Message::Midi1ChannelVoice(
                            _,
                            midi1_voice::Message::ProgramChange(program),
                        )) => Some(program.get()),
                        Ok(Message::Midi2ChannelVoice(
                            _,
                            ChannelVoice::ProgramChange { program, .. },
                        )) => Some(program.get()),
                        _ => None,
                    })
                    .collect();
                let expected: &[u8] = if told_one { &[start] } else { &[] };
                assert_eq!(programs, expected, "{what}");
            }
        }
    }
}
