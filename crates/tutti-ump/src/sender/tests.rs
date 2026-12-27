use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;
use alloc::vec::Vec;

use super::*;
use crate::Group;
use crate::midi2::{BendValue, ChannelVoice, Velocity};
use tutti_midi1::{MidiChannel, U7};
use tutti_units::Losses;

fn note(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

fn address(channel: u8) -> Address {
    Address {
        group: Group::MIN,
        channel: MidiChannel::new(channel).unwrap(),
    }
}

fn voice(channel: u8, voice: channel_voice::Message) -> Ump {
    Message::midi1(address(channel), voice).into()
}

fn note_on(channel: u8, key: u8) -> Ump {
    voice(
        channel,
        channel_voice::Message::note_on(note(key), U7::new(100).unwrap()),
    )
}

fn note_off(channel: u8, key: u8) -> Ump {
    voice(
        channel,
        channel_voice::Message::note_off(note(key), U7::new(64).unwrap()),
    )
}

fn control_change(channel: u8, number: u8, value: u8) -> Ump {
    voice(
        channel,
        channel_voice::Message::control_change(
            ControllerNumber::new(number).unwrap(),
            U7::new(value).unwrap(),
        ),
    )
}

fn system(message: RealTime) -> Ump {
    Message::System(Group::MIN, system::Message::RealTime(message)).into()
}

fn words<R: Role>(sender: &mut NoteSender<R>, packet: Ump) -> (Result<(), SendError>, Vec<u32>) {
    let mut wire = Vec::new();
    let result = sender.send(packet, |ump| {
        wire.push(ump.words()[0]);
        true
    });
    (result, wire)
}

fn sent<R: Role>(sender: &mut NoteSender<R>, packet: Ump) -> Vec<u32> {
    words(sender, packet).1
}

/// MIDI 1.0 p. A-4: one Note Off for each Note On, also for a key struck twice.
///
/// Spec: m1/tx/redundant-note-off
#[test]
fn each_note_on_gets_one_note_off() {
    let mut sender = Sender::new(4);
    sent(&mut sender, note_on(0, 60));
    sent(&mut sender, note_on(0, 60));
    assert_eq!(sent(&mut sender, note_off(0, 60)), Vec::<u32>::new());
    // The first lifts when the second does: both Offs go then.
    assert_eq!(
        sent(&mut sender, note_off(0, 60)),
        [0x2080_3C40, 0x2080_3C40]
    );
    assert_eq!(
        words(&mut sender, note_off(0, 60)),
        (Err(SendError::NoNote), vec![])
    );
}

/// MIDI 1.0 p. 20, p. 24 and 25: every note has its own Note Off, sent before the All Notes
/// Off, All Sound Off or mode message, which never replaces them.
///
/// Spec: m1/tx/note-offs-before-all-notes-off
#[test]
fn an_all_notes_off_follows_the_note_offs() {
    for controller in [120, 123, 124, 125, 126, 127] {
        let mut sender = Sender::new(4);
        sent(&mut sender, note_on(0, 60));
        sent(&mut sender, note_on(1, 61));
        assert_eq!(
            sent(&mut sender, control_change(0, controller, 0)),
            [0x2080_3C40, 0x20B0_0000 | u32::from(controller) << 8],
            "{controller}: the note on channel 2 goes on"
        );
    }
}

/// MIDI 1.0 p. 31: at a Stop the Note Off of every note still on is sent, and the controllers
/// away from their normal position go back; Stop goes first, at once.
///
/// Spec: m1/tx/stop-note-offs, m1/tx/stop-restores-controllers, m1/tx/stop-at-once
#[test]
fn a_stop_is_followed_by_note_offs_and_the_controls_at_rest() {
    let mut sender = Sender::new(4);
    sent(&mut sender, note_on(0, 60));
    sent(&mut sender, control_change(0, 64, 127));
    sent(
        &mut sender,
        voice(1, channel_voice::Message::PitchBend(tutti_midi1::U14::MAX)),
    );
    // A value at rest needs nothing: expression full, the wheel centred.
    sent(&mut sender, control_change(2, 11, 127));
    assert_eq!(
        sent(&mut sender, system(RealTime::Stop)),
        [0x10FC_0000, 0x2080_3C40, 0x20B0_4000, 0x20E1_0040]
    );
    assert_eq!(
        sent(&mut sender, system(RealTime::Stop)),
        [0x10FC_0000],
        "nothing is put back twice"
    );
}

/// MIDI 1.0 p. 25: the initial value of each controller goes before Reset All Controllers, for
/// a receiver that does not know it.
///
/// Spec: m1/tx/reset-all-controllers-initial-state
#[test]
fn reset_all_controllers_follows_the_values_it_resets_to() {
    let mut sender = Sender::new(4);
    sent(&mut sender, control_change(0, 1, 90));
    sent(&mut sender, control_change(0, 11, 10));
    assert_eq!(
        sent(&mut sender, control_change(0, 121, 0)),
        [0x20B0_0100, 0x20B0_0B7F, 0x20B0_7900]
    );
}

/// A control moved in the MIDI 2.0 Protocol goes back in it.
///
/// Spec: m1/tx/stop-restores-controllers
#[test]
fn a_control_goes_back_in_the_protocol_it_moved_in() {
    let mut sender = Sender::new(1);
    let bend = Message::midi2(address(0), ChannelVoice::PitchBend(BendValue::new(1)));
    sent(&mut sender, bend.into());
    let mut wire = Vec::new();
    sender.release(|ump| {
        wire.push(ump.words().to_vec());
        true
    });
    assert_eq!(wire, [vec![0x40E0_0000, 0x8000_0000]]);
}

/// A refused Note Off is the sender's to send again. A System Reset is passed, each note of
/// its Group gets its Note Off all the same, and its controls are forgotten (p. 33).
#[test]
fn a_refused_note_off_waits_and_a_reset_ends_the_notes_of_its_group() {
    let mut sender = Sender::new(4);
    sent(&mut sender, note_on(0, 60));
    assert_eq!(sender.send(note_off(0, 60), |_| false), Ok(()));
    assert_eq!(
        (sender.pending(), sender.counts().late_note_offs),
        (1, Losses::late(1))
    );
    // It goes before the next note of the key.
    assert_eq!(
        sent(&mut sender, note_on(0, 60)),
        [0x2080_3C40, 0x2090_3C64]
    );
    assert_eq!(sender.pending(), 0);
    sent(&mut sender, control_change(0, 64, 127));
    assert_eq!(
        sent(&mut sender, system(RealTime::Reset)),
        [0x10FF_0000, 0x2080_3C40]
    );
    let mut left = 0;
    sender.for_each_release(|_| {
        left += 1;
        true
    });
    assert_eq!(left, 0);
}

/// The room is fixed: a Note On past it is refused and not sent, and what `release` can give is
/// bounded by it and by the controls of every channel.
#[test]
fn a_full_sender_refuses_a_note_and_bounds_its_releases() {
    let mut sender = Sender::new(2);
    sent(&mut sender, note_on(0, 60));
    sent(&mut sender, note_on(0, 61));
    assert_eq!(
        words(&mut sender, note_on(0, 62)),
        (Err(SendError::Full), vec![])
    );
    for channel in 0..16 {
        for number in [1, 33, 11, 43, 64, 65, 66, 67, 69] {
            sent(&mut sender, control_change(channel, number, 100));
        }
        sent(
            &mut sender,
            voice(
                channel,
                channel_voice::Message::PitchBend(tutti_midi1::U14::MIN),
            ),
        );
        sent(
            &mut sender,
            voice(channel, channel_voice::Message::ChannelPressure(U7::MAX)),
        );
    }
    let mut count = 0;
    sender.for_each_release(|_| {
        count += 1;
        true
    });
    assert_eq!(count, 2 + 16 * 11);
    assert!(count <= sender.max_releases());
}

/// Remapped notes keep one Note Off each, and what ends a note on the input's channel ends it
/// on the output's.
///
/// Spec: m1/tx/redundant-note-off, m1/tx/note-offs-before-all-notes-off
#[test]
fn a_moved_note_is_ended_where_it_went() {
    struct MoveTo(u8, i8);
    impl NoteMap for MoveTo {
        fn address(&self, _: Address) -> Option<Address> {
            Some(address(self.0))
        }
        fn note(&self, _: Address, kept: NoteNumber) -> Option<NoteNumber> {
            NoteNumber::new(kept.get().checked_add_signed(self.1)?)
        }
    }
    let mut sender = Sender::new(4);
    let mut wire = Vec::new();
    let mut push = |ump: Ump| {
        wire.push(ump.words()[0]);
        true
    };
    // Two keys onto one output note.
    sender
        .send_mapped(note_on(0, 60), &MoveTo(2, 2), &mut push)
        .unwrap();
    sender
        .send_mapped(note_on(1, 61), &MoveTo(2, 1), &mut push)
        .unwrap();
    assert_eq!(sender.counts().collisions, 1);
    // Per-note pressure follows the note, not the new map.
    let pressure = voice(
        0,
        channel_voice::Message::PolyphonicKeyPressure {
            note: note(60),
            pressure: U7::new(5).unwrap(),
        },
    );
    sender
        .send_mapped(pressure, &MoveTo(5, 0), &mut push)
        .unwrap();
    // An All Notes Off on the input channel ends that channel's note alone: the output note
    // still sounds for the other, so its Off waits.
    sender
        .send_mapped(control_change(0, 123, 0), &MoveTo(2, 0), &mut push)
        .unwrap();
    sender
        .send_mapped(note_off(1, 61), &MoveTo(0, 0), &mut push)
        .unwrap();
    assert_eq!(
        wire,
        [
            0x2092_3E64,
            0x2092_3E64,
            0x20A2_3E05,
            0x20B2_7B00,
            0x2082_3E40,
            0x2082_3E40,
        ]
    );
}

/// What another path sends ends this sender's notes and is not sent again.
///
/// Spec: m1/tx/note-offs-before-all-notes-off
#[test]
fn ending_for_a_message_sends_no_copy_of_it() {
    let mut sender = Sender::new(4);
    sent(&mut sender, note_on(0, 60));
    sent(&mut sender, control_change(0, 64, 127));
    let mut wire = Vec::new();
    sender.end_notes_for(control_change(0, 123, 0), |ump| {
        wire.push(ump.words()[0]);
        true
    });
    assert_eq!(wire, [0x2080_3C40]);
    wire.clear();
    sender.end_notes_for(system(RealTime::Stop), |ump| {
        wire.push(ump.words()[0]);
        true
    });
    assert_eq!(wire, [0x20B0_4000]);
}

#[test]
fn a_midi2_note_is_released_in_midi2() {
    let mut sender = Sender::new(1);
    sent(
        &mut sender,
        Message::midi2(
            MidiChannel::MIN,
            ChannelVoice::note_on(note(60), Velocity::MAX),
        )
        .into(),
    );
    let mut wire = Vec::new();
    sender.release(|ump| {
        wire.push(ump.words().to_vec());
        true
    });
    assert_eq!(wire, [vec![0x4080_3C00, 0x8000_0000]]);
}

/// CA-019: the value of CC 84 is the note a glide starts from, so it follows that note to
/// where it was sent.
#[test]
fn a_glide_source_follows_the_note_it_names() {
    struct Transpose(u8);
    impl NoteMap for Transpose {
        fn note(&self, _: Address, kept: NoteNumber) -> Option<NoteNumber> {
            NoteNumber::new(kept.get() + self.0)
        }
    }
    let mut sender = Sender::new(4);
    let mut wire = Vec::new();
    let mut push = |ump: Ump| {
        wire.push(ump.words()[0]);
        true
    };
    sender
        .send_mapped(note_on(0, 60), &Transpose(2), &mut push)
        .unwrap();
    sender
        .send_mapped(control_change(0, 84, 60), &Transpose(7), &mut push)
        .unwrap();
    assert_eq!(wire, [0x2090_3E64, 0x20B0_543E]);
}

/// A relay passes on what its source sends and adds only what its own notes need.
///
/// Spec: m1/tx/redundant-note-off
#[test]
fn a_relay_leaves_stop_and_the_controls_to_the_source() {
    let mut relay = Relay::new(4);
    for packet in [
        control_change(0, 64, 127),
        control_change(0, 1, 100),
        note_on(0, 60),
    ] {
        sent(&mut relay, packet);
    }
    assert_eq!(sent(&mut relay, system(RealTime::Stop)), [0x10FC_0000]);
    assert_eq!(sent(&mut relay, control_change(0, 121, 0)), [0x20B0_7900]);
    // Passed on first, then what it ends.
    assert_eq!(
        sent(&mut relay, control_change(0, 123, 0)),
        [0x20B0_7B00, 0x2080_3C40]
    );
    let mut wire = Vec::new();
    for packet in [
        control_change(1, 64, 64),
        control_change(1, 66, 63),
        control_change(1, 67, 127),
        control_change(1, 69, 127),
    ] {
        sent(&mut relay, packet);
    }
    relay.release(|ump| {
        wire.push(ump.words()[0]);
        true
    });
    // The pedals that keep a note sounding, not the soft pedal or one below the middle.
    assert_eq!(wire, [0x20B1_4000, 0x20B1_4500]);
}

#[test]
fn what_is_not_sent_is_counted_by_kind() {
    struct DropsEveryNote;
    impl NoteMap for DropsEveryNote {
        fn note(&self, _: Address, _: NoteNumber) -> Option<NoteNumber> {
            None
        }
    }
    let mut sender = Sender::new(1);
    let _ = sender.send_mapped(note_on(0, 60), &DropsEveryNote, |_| true);
    let _ = sender.send(note_on(0, 61), |_| true);
    let _ = sender.send(note_off(0, 62), |_| true);
    let _ = sender.send(control_change(0, 7, 1), |_| false);
    let counts = sender.counts();
    assert_eq!(
        (
            counts.dropped_notes,
            counts.refused_notes,
            counts.unmatched_note_offs,
            counts.refused_messages,
        ),
        (1, Losses::refused(1), 1, Losses::refused(1))
    );
}

/// What the sender owes is offered again by `flush` and by the next `send`, the Note Offs
/// before the controls, and `pending` counts both.
#[test]
fn what_an_output_refuses_waits_notes_first() {
    for stop in [system(RealTime::Stop), system(RealTime::Reset)] {
        let mut sender = Sender::new(4);
        sent(&mut sender, note_on(0, 60));
        sent(&mut sender, control_change(0, 64, 127));
        let _ = sender.send(stop, |_| false);
        assert_eq!(sender.pending(), 2);
        let mut wire = Vec::new();
        sender.flush(|ump| {
            wire.push(ump.words()[0]);
            true
        });
        assert_eq!(wire, [0x2080_3C40, 0x20B0_4000]);
        assert_eq!(sender.pending(), 0);
    }
    let mut sender = Sender::new(4);
    sent(&mut sender, control_change(0, 64, 127));
    sender.release(|_| false);
    assert_eq!(
        sent(&mut sender, note_on(0, 60)),
        [0x20B0_4000, 0x2090_3C64],
        "the next send offers it first"
    );
}

/// MIDI 1.0 p. 25: a Reset All Controllers that goes out resets the pedal by itself, and leaves
/// Hold 2, which RP-015 does not name, for the sender to put back.
#[test]
fn a_reset_all_controllers_that_goes_out_leaves_only_what_it_does_not_reset() {
    let mut sender = Sender::new(4);
    sent(&mut sender, control_change(0, 64, 127));
    sent(&mut sender, control_change(0, 69, 127));
    let reset = control_change(0, 121, 0);
    sender.send(reset, |ump| ump == reset).unwrap();
    assert_eq!(sender.pending(), 1);
}

/// A System Reset that goes out puts the controls of its Group at rest by itself.
#[test]
fn a_reset_that_goes_out_ends_the_wait_of_its_group() {
    let mut sender = Sender::new(4);
    sent(&mut sender, control_change(0, 64, 127));
    let _ = sender.send(system(RealTime::Stop), |_| false);
    let reset = system(RealTime::Reset);
    sender.send(reset, |ump| ump == reset).unwrap();
    assert_eq!(sender.pending(), 0);
    sender.flush(|_| unreachable!("nothing waits"));
}

/// A control the source moves again, or that a packet sent around the sender moves, waits no
/// longer: putting it back would undo the source.
#[test]
fn a_control_moved_again_waits_no_longer() {
    let around: [fn(&mut Sender, Ump); 2] = [
        |sender, packet| {
            sender.send(packet, |ump| ump == packet).unwrap();
        },
        Sender::track,
    ];
    for moved in around {
        let mut sender = Sender::new(4);
        sent(&mut sender, control_change(0, 64, 127));
        let _ = sender.send(system(RealTime::Stop), |_| false);
        assert_eq!(sender.pending(), 1);
        moved(&mut sender, control_change(0, 64, 100));
        assert_eq!(sender.pending(), 0);
        sender.flush(|_| unreachable!("nothing waits"));
        let mut lifts = 0;
        sender.for_each_release(|_| {
            lifts += 1;
            true
        });
        assert_eq!(lifts, 1, "the pedal is down again");
    }
}

/// What a receiver of MIDI 1.0 packets has sounding and away from rest. The rest values are
/// MIDI 1.0's and RP-015's.
#[derive(Default)]
struct Receiver {
    /// Note Ons without their Note Off, by Group, channel and key.
    notes: BTreeMap<(usize, usize, u8), u32>,
    /// Controls away from rest, by Group, channel and number; 128 is the wheel, 129 pressure.
    away: BTreeSet<(usize, usize, u8)>,
}

impl Receiver {
    fn take(&mut self, packet: Ump) {
        match packet.decode().expect("a message") {
            Message::Midi1ChannelVoice(to, voice) => {
                let (group, channel) = (to.group.index(), to.channel.index());
                let mut set = |number: u8, away: bool| {
                    if away {
                        self.away.insert((group, channel, number));
                    } else {
                        self.away.remove(&(group, channel, number));
                    }
                };
                match voice {
                    channel_voice::Message::NoteOn { note, .. } => {
                        *self.notes.entry((group, channel, note.get())).or_default() += 1;
                    }
                    channel_voice::Message::NoteOff { note, .. } => {
                        let key = (group, channel, note.get());
                        if let Some(on) = self.notes.get_mut(&key) {
                            *on -= 1;
                            if *on == 0 {
                                self.notes.remove(&key);
                            }
                        }
                    }
                    channel_voice::Message::ControlChange { controller, value } => {
                        match controller.get() {
                            121 => {
                                for number in [1, 11, 64, 66, 128, 129] {
                                    set(number, false);
                                }
                            }
                            number @ (64..=69) => set(number, value.get() >= 64),
                            11 => set(11, value.get() != 127),
                            number @ 1 => set(number, value.get() != 0),
                            _ => {}
                        }
                    }
                    channel_voice::Message::PitchBend(bend) => set(128, bend.get() != 0x2000),
                    channel_voice::Message::ChannelPressure(value) => set(129, value.get() != 0),
                    _ => {}
                }
            }
            Message::System(group, system::Message::RealTime(RealTime::Reset)) => {
                self.notes.retain(|key, _| key.0 != group.index());
                self.away.retain(|key| key.0 != group.index());
            }
            _ => {}
        }
    }
}

/// xorshift64.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: u8) -> u8 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % u64::from(bound)) as u8
    }

    fn packet(&mut self) -> Ump {
        let group = Group::new(self.below(2)).unwrap();
        let to = Address {
            group,
            channel: MidiChannel::new(self.below(2)).unwrap(),
        };
        let key = note(60 + self.below(3));
        let value = U7::new([0, 40, 127][usize::from(self.below(3))]).unwrap();
        let change = |number| {
            channel_voice::Message::control_change(ControllerNumber::new(number).unwrap(), value)
        };
        let voice = match self.below(14) {
            0..=3 => channel_voice::Message::note_on(key, U7::MAX),
            4..=5 => channel_voice::Message::note_off(key, U7::MIN),
            6..=8 => change([1, 11, 64, 66, 69][usize::from(self.below(5))]),
            9 => channel_voice::Message::PitchBend(tutti_midi1::U14::MAX),
            10 => channel_voice::Message::ChannelPressure(value),
            11 => change([121, 123][usize::from(self.below(2))]),
            12 => return Message::System(group, system_message(RealTime::Stop)).into(),
            _ => return Message::System(group, system_message(RealTime::Reset)).into(),
        };
        Message::midi1(to, voice).into()
    }
}

fn system_message(message: RealTime) -> system::Message {
    system::Message::RealTime(message)
}

/// An output that refuses the offers numbered `from..to`.
struct Queue {
    offered: usize,
    from: usize,
    to: usize,
    receiver: Receiver,
}

impl Queue {
    fn offer(&mut self, packet: Ump) -> bool {
        let taken = !(self.from..self.to).contains(&self.offered);
        self.offered += 1;
        if taken {
            self.receiver.take(packet);
        }
        taken
    }
}

/// Whatever an output refuses, once it takes everything again no note sounds and no control is
/// away from rest. Each script ends with a Stop, a System Reset or `release`, and the output
/// refuses at each place in turn: once, three times, or for the rest of the script.
#[test]
fn an_output_that_refuses_anywhere_is_left_at_rest_by_a_flush() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    for _ in 0..40 {
        let script: Vec<Ump> = (0..30).map(|_| random.packet()).collect();
        for ending in [Some(RealTime::Stop), Some(RealTime::Reset), None] {
            let run = |from: usize, window: usize| {
                let mut sender = Sender::new(64);
                let mut queue = Queue {
                    offered: 0,
                    from,
                    to: from.saturating_add(window),
                    receiver: Receiver::default(),
                };
                for &packet in &script {
                    let _ = sender.send(packet, |ump| queue.offer(ump));
                }
                match ending {
                    Some(message) => {
                        for group in 0..2 {
                            let group = Group::new(group).unwrap();
                            let end = Message::System(group, system_message(message));
                            let _ = sender.send(end.into(), |ump| queue.offer(ump));
                        }
                    }
                    None => sender.release(|ump| queue.offer(ump)),
                }
                let offered = queue.offered;
                queue.to = queue.from;
                sender.flush(|ump| queue.offer(ump));
                assert_eq!(sender.pending(), 0);
                assert!(
                    queue.receiver.notes.is_empty() && queue.receiver.away.is_empty(),
                    "{ending:?} from {from} for {window}: {:?} {:?}",
                    queue.receiver.notes,
                    queue.receiver.away
                );
                offered
            };
            let offers = run(usize::MAX, 0);
            for from in 0..offers {
                for window in [1, 3, usize::MAX] {
                    run(from, window);
                }
            }
        }
    }
}

/// What a record releases it forgets, and only that: a Note Off the output refused and a damper
/// left down (CC 64) are given again, and counted until they go out.
#[test]
fn a_record_keeps_what_a_release_could_not_send() {
    let mut record = Record::new(4);
    for packet in [note_on(0, 60), note_on(0, 62), control_change(0, 64, 127)] {
        assert!(record.send(packet, |_| true));
    }
    assert_eq!(record.release_count(), 3);

    // The output takes one message: the first Note Off.
    let mut room = 1;
    record.release(|_| {
        let taken = room > 0;
        room -= usize::from(taken);
        taken
    });
    assert_eq!(record.release_count(), 2);
    let mut rest = Vec::new();
    record.release(|packet| {
        rest.push(packet.words()[0]);
        true
    });
    assert_eq!(rest, [0x2080_3E40, 0x20B0_4000]);
    assert_eq!(record.release_count(), 0);
    record.for_each_release(|packet| unreachable!("{packet:?} is over"));
}

/// What an output refuses of a message that would have ended a note or lifted a pedal is
/// pending, and nothing else is: not a Note On, a pedal press, a clock, a Note Off of no kept
/// note or a lift of a pedal that is up.
#[test]
fn a_record_counts_what_a_refused_message_would_have_ended() {
    let system = |message| Ump::from(Message::System(Group::MIN, message));
    let clock = system(system::Message::RealTime(RealTime::TimingClock));
    let reset = system(system::Message::RealTime(RealTime::Reset));
    let down = || {
        let mut record = Record::new(4);
        for packet in [note_on(0, 60), note_on(0, 62), note_on(1, 64)] {
            assert!(record.send(packet, |_| true));
        }
        assert!(record.send(control_change(0, 64, 127), |_| true));
        record
    };
    for (refused, pending) in [
        (note_on(0, 65), 0),
        (control_change(1, 64, 127), 0),
        (control_change(0, 7, 0), 0),
        (clock, 0),
        (note_off(0, 61), 0),
        (control_change(1, 64, 0), 0),
        (note_off(0, 60), 1),
        (control_change(0, 64, 0), 1),
        (control_change(0, 121, 0), 1),
        (control_change(0, 123, 0), 2),
        (control_change(1, 120, 0), 1),
        (reset, 4),
    ] {
        let mut record = down();
        assert!(!record.send(refused, |_| false));
        assert_eq!(record.pending(), pending, "{refused:?}");
        record.release(|_| true);
        assert_eq!(record.pending(), 0, "{refused:?}");
    }
}

/// A message that goes out afterwards takes back what a refused one left pending, a release the
/// output refuses leaves all it offered pending, and an All Notes Off does not stand in for a
/// refused Note Off.
#[test]
fn a_record_stops_counting_what_goes_out_later() {
    let mut record = Record::new(4);
    assert!(record.send(note_on(0, 60), |_| true));
    assert!(record.send(control_change(0, 64, 127), |_| true));

    assert!(!record.send(control_change(0, 123, 0), |_| false));
    assert!(record.send(control_change(0, 123, 0), |_| true));
    assert_eq!(record.pending(), 0);
    // The note that All Notes Off ended is not ended twice.
    assert!(!record.send(control_change(0, 123, 0), |_| false));
    assert_eq!(record.pending(), 0);

    assert!(!record.send(control_change(0, 64, 0), |_| false));
    assert!(record.send(control_change(0, 64, 0), |_| true));
    assert_eq!(record.pending(), 0);

    assert!(!record.send(note_off(0, 60), |_| false));
    assert!(record.send(control_change(0, 123, 0), |_| true));
    assert_eq!(record.pending(), 1);
    assert!(record.send(note_off(0, 60), |_| true));
    assert_eq!(record.pending(), 0);

    assert!(record.send(note_on(0, 62), |_| true));
    assert!(record.send(control_change(0, 66, 127), |_| true));
    assert_eq!(record.pending(), 0);
    record.release(|_| false);
    assert_eq!(record.pending(), 2);
}
