//! What each channel starts with: [`Receiver::set_start`], and what reads it.

use tutti_midi_receiver::PutBacks;
use tutti_midi_receiver::{
    ChaseCursor, ChaseRecord, Checkpoint, Program, Reset, ResetList, ResetLists, ResetValues,
    Unlisted,
};
use tutti_midi1::control_change::ControllerNumber;
use tutti_ump::midi2::Bank;
use tutti_ump::stream::Protocol;

use super::*;

const VOLUME: ControllerNumber = ControllerNumber::CHANNEL_VOLUME;

/// A start of its own: Volume 10, a bend range of 12 semitones and program 40 of bank 121.
fn other() -> ChannelSettings {
    let u7 = |value| U7::new(value).unwrap();
    ChannelSettings::DEFAULT
        .with_midi1(VOLUME, u7(10))
        .with_pitch_bend_sensitivity(Semitones::new(12.0))
        .with_program(Program {
            bank: Some(Bank {
                msb: u7(121),
                lsb: U7::MIN,
            }),
            number: u7(40),
        })
}

fn volume(receiver: &Receiver<u32>, on: u8) -> u8 {
    receiver
        .channel(channel(on))
        .controller(VOLUME)
        .to_u7()
        .get()
}

/// Reads each MIDI 2.0 channel voice packet of `packets` into `receiver`.
fn feed(receiver: &mut Receiver<u32>, packets: &[tutti_ump::Ump]) {
    for packet in packets {
        let Ok(tutti_ump::Message::Midi2ChannelVoice(address, voice)) = packet.decode() else {
            panic!("{packet:?}");
        };
        receiver.receive(address.channel, voice, 1, |_| None);
    }
}

/// What a channel was told stays; the rest reads as its new start, which a reset of the channel
/// goes back to. No other channel moves.
#[test]
fn a_new_start_keeps_what_the_channel_was_told() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    receiver.receive(channel(0), control_change(7, 3), 1, |_| None);
    receiver.set_start(channel(0), &other());
    assert_eq!(receiver.start(channel(0)), &other());
    assert_eq!(volume(&receiver, 0), 3);
    let range = receiver.channel(channel(0)).pitch_bend_sensitivity();
    assert_eq!(range, Semitones::new(12.0));
    assert_eq!(receiver.start(channel(1)), &INITIAL);
    receiver.reset_channel(channel(0));
    assert_eq!(volume(&receiver, 0), 10);
}

/// A checkpoint has each channel's start, and a reset gives every channel the configuration's.
#[test]
fn a_checkpoint_carries_each_channels_start() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    receiver.set_start(channel(3), &other());
    let saved = receiver.checkpoint();
    assert_ne!(saved, Checkpoint::new(POLY));
    receiver.reset();
    assert_eq!(receiver.start(channel(3)), &INITIAL);
    receiver.set_start(channel(4), &other());
    receiver.restore(&saved).unwrap();
    assert_eq!(receiver.start(channel(3)), &other());
    assert_eq!(receiver.start(channel(4)), &INITIAL);
}

/// A return to the start takes the target back to what its record says it started with, not
/// what the receiver that writes it starts with.
#[test]
fn a_return_to_the_start_goes_to_the_records_start() {
    let receiver = Receiver::<u32>::new(Group::MIN, POLY);
    let mut told = Checkpoint::new(POLY);
    told.set_start(channel(0), &other());
    told.record_sent(channel(0), control_change(7, 3));
    let mut back = Vec::new();
    receiver
        .chase_to_start_paced(&mut told, &mut ChaseCursor::default(), |packet| {
            back.push(packet);
            core::ops::ControlFlow::Continue(())
        })
        .unwrap()
        .continue_value()
        .unwrap();
    let mut target = Receiver::<u32>::new(Group::MIN, POLY);
    target.set_start(channel(0), &other());
    target.reset_channel(channel(0));
    target.receive(channel(0), control_change(7, 3), 1, |_| None);
    feed(&mut target, &back);
    assert_eq!(volume(&target, 0), 10);
}

/// A new receiver starts with the configuration's start, so a chase to one writes what a
/// channel's own start gave it; a return to the start has nothing to say.
#[test]
fn a_start_of_the_sources_own_is_chased_to_a_new_receiver() {
    let mut source = Receiver::<u32>::new(Group::MIN, POLY);
    source.set_start(channel(5), &other());
    source.reset_channel(channel(5));
    let mut packets = Vec::new();
    source.chase(|packet| packets.push(packet));
    let mut target = Receiver::<u32>::new(Group::MIN, POLY);
    feed(&mut target, &packets);
    assert_eq!(volume(&target, 5), 10);
    assert_eq!(target.channel(channel(5)).program(), other().program());
    source.chase_to_start(|packet| panic!("{packet:?}"));
}

/// A channel named no program is on its start's: a target told another is written it.
#[test]
fn a_chase_writes_a_channels_own_start_program() {
    let mut source = Receiver::<u32>::new(Group::MIN, POLY);
    source.set_start(channel(2), &other());
    source.reset_channel(channel(2));
    let mut told = Checkpoint::new(POLY);
    told.set_start(channel(2), &other());
    let program = ChannelVoice::ProgramChange {
        program: U7::new(7).unwrap(),
        bank: None,
    };
    told.record_sent(channel(2), program);
    let mut packets = Vec::new();
    source
        .chase_paced(&mut told, &mut ChaseCursor::default(), |packet| {
            packets.push(packet);
            core::ops::ControlFlow::Continue(())
        })
        .unwrap()
        .continue_value()
        .unwrap();
    let mut target = Receiver::<u32>::new(Group::MIN, POLY);
    target.receive(channel(2), program, 1, |_| None);
    feed(&mut target, &packets);
    let now = target.channel(channel(2)).program().unwrap();
    assert_eq!(now.number, U7::new(40).unwrap());
}

/// A list that returns a number to its start returns it to the channel's.
#[test]
fn a_reset_to_the_start_is_to_the_channels_start() {
    static TO_START: ResetList = ResetList {
        controllers: &[(VOLUME, Reset::Start)],
        parameters: &[],
        settings: &[],
        unlisted: Unlisted::Rp015,
        values: ResetValues::Any,
    };
    let mut lists = ResetLists::NONE;
    lists.push(&TO_START).unwrap();
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    receiver.set_start(channel(0), &other());
    receiver.set_reset_lists(channel(0), lists);
    receiver.receive(channel(0), control_change(7, 3), 1, |_| None);
    receiver.receive(channel(0), control_change(121, 0), 2, |_| None);
    assert_eq!(volume(&receiver, 0), 10);
}

/// A record whose target is to be sent no Program Change.
struct NoProgramChange(Checkpoint);

impl ChaseRecord for NoProgramChange {
    fn channel_voice(&self) -> &Receiver<u8> {
        self.0.channel_voice()
    }

    fn record_put_backs(&mut self, put_backs: PutBacks) {
        self.0.record_put_backs(put_backs);
    }

    fn set_group(&mut self, group: Group) {
        self.0.set_group(group);
    }

    fn translate(
        &mut self,
        channel: MidiChannel,
        message: tutti_midi1::channel_voice::Message,
    ) -> Option<ChannelVoice> {
        self.0.translate(channel, message)
    }

    fn record_sent(&mut self, channel: MidiChannel, message: ChannelVoice) {
        self.0.record_sent(channel, message);
    }

    fn skips(&self, _channel: MidiChannel, message: &ChannelVoice, _protocol: Protocol) -> bool {
        matches!(message, ChannelVoice::ProgramChange { .. })
    }
}

/// A Program Change that the record skips takes no bank to the target, so the bank that waits
/// for the next one is written all the same.
#[test]
fn a_skipped_program_change_leaves_the_bank_that_waits_to_be_written() {
    let mut source = Receiver::<u32>::new(Group::MIN, POLY);
    source.set_start(channel(0), &other());
    source.reset_channel(channel(0));
    let mut told = NoProgramChange(Checkpoint::new(POLY));
    let mut banks = Vec::new();
    source
        .chase_paced(
            &mut told,
            &mut ChaseCursor::new(Protocol::Midi1),
            |packet| {
                if let Ok(tutti_ump::Message::Midi1ChannelVoice(_, sent)) = packet.decode()
                    && let tutti_midi1::channel_voice::Message::ControlChange { controller, value } =
                        sent
                    && controller == ControllerNumber::BANK_SELECT
                {
                    banks.push(value.get());
                }
                core::ops::ControlFlow::Continue(())
            },
        )
        .unwrap()
        .continue_value()
        .unwrap();
    assert_eq!(banks, [121]);
}

/// A number the channel's start was already given a value, written again, is chased: what the
/// start gave is passed over, the write is not.
#[test]
fn a_number_the_start_gave_a_value_is_chased_once_written() {
    let start = other();
    for message in [control_change(7, 3), control_change(39, 3)] {
        let mut source = Receiver::<u32>::new(Group::MIN, POLY);
        source.set_start(channel(0), &start);
        source.reset_channel(channel(0));
        let mut told = source.checkpoint();
        let mut target = Receiver::<u32>::new(Group::MIN, POLY);
        target.restore(&told).unwrap();
        source.receive(channel(0), message, 1, |_| None);
        let mut packets = Vec::new();
        source
            .chase_paced(&mut told, &mut ChaseCursor::default(), |packet| {
                packets.push(packet);
                core::ops::ControlFlow::Continue(())
            })
            .unwrap()
            .continue_value()
            .unwrap();
        feed(&mut target, &packets);
        let volume = |receiver: &Receiver<u32>| receiver.channel(channel(0)).controller(VOLUME);
        assert_eq!(volume(&target), volume(&source), "{message:?}");
    }
}
