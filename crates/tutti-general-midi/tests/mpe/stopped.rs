//! A paced chase that stops midway: after every packet of every drawn song it is stopped, in the
//! ways an app can, and the target ends where a walk that was never stopped leaves it.

use core::ops::ControlFlow;

use tutti_general_midi::mpe::Receiver;
use tutti_general_midi::mpe::{ChaseCursor, Checkpoint};
use tutti_general_midi::receiver::{self as general_midi_receiver, Config};
use tutti_midi1::channel_voice;
use tutti_ump::stream::Protocol;
use tutti_ump::{Group, Message, Ump};
use tutti_universal_sysex::universal::{Reader, Received};
use tutti_universal_sysex::{DeviceId, gm, universal};

use crate::left_elsewhere::*;
use crate::support::*;

/// What an app does once the walk has stopped.
#[derive(Clone, Copy, Debug)]
enum Way<'a> {
    /// Goes on with the same cursor.
    SameCursor,
    /// Finishes the message and takes a new cursor.
    NewCursor,
    /// Finishes the message, passes on a message as it comes, and goes on with the same cursor
    /// or a new one.
    Live(&'a [Ump], bool),
}

/// The walk that is stopped: the MPE receiver's, or General MIDI 2's under it, which returns a
/// target and sends a System message by stages of its own.
trait Walk {
    type Record: Clone;
    type Cursor;
    fn record(config: Config) -> Self::Record;
    fn cursor(protocol: Protocol) -> Self::Cursor;
    fn chase(
        source: &Receiver<u32>,
        record: &mut Self::Record,
        cursor: &mut Self::Cursor,
        emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> ControlFlow<()>;
    fn finish(
        source: &Receiver<u32>,
        record: &mut Self::Record,
        cursor: &mut Self::Cursor,
        emit: impl FnMut(Ump) -> ControlFlow<()>,
    );
    fn record_sent(record: &mut Self::Record, reader: &mut Reader, packet: Ump);
}

struct Mpe;

impl Walk for Mpe {
    type Record = Checkpoint;
    type Cursor = ChaseCursor;

    fn record(config: Config) -> Checkpoint {
        Checkpoint::for_unknown_instrument(config)
    }

    fn cursor(protocol: Protocol) -> ChaseCursor {
        ChaseCursor::new(protocol)
    }

    fn chase(
        source: &Receiver<u32>,
        record: &mut Checkpoint,
        cursor: &mut ChaseCursor,
        emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> ControlFlow<()> {
        source.chase_paced(record, cursor, emit).unwrap()
    }

    fn finish(
        source: &Receiver<u32>,
        record: &mut Checkpoint,
        cursor: &mut ChaseCursor,
        emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) {
        let _ = source.finish_message(record, cursor, emit).unwrap();
    }

    fn record_sent(record: &mut Checkpoint, reader: &mut Reader, packet: Ump) {
        record.record_sent_ump(reader, packet);
    }
}

/// For songs without zones.
struct GeneralMidi2;

impl Walk for GeneralMidi2 {
    type Record = general_midi_receiver::Checkpoint;
    type Cursor = general_midi_receiver::ChaseCursor;

    fn record(config: Config) -> Self::Record {
        Self::Record::for_unknown_instrument(config)
    }

    fn cursor(protocol: Protocol) -> Self::Cursor {
        Self::Cursor::new(protocol)
    }

    fn chase(
        source: &Receiver<u32>,
        record: &mut Self::Record,
        cursor: &mut Self::Cursor,
        emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) -> ControlFlow<()> {
        let source = source.general_midi();
        source.chase_paced(record, cursor, emit).unwrap()
    }

    fn finish(
        source: &Receiver<u32>,
        record: &mut Self::Record,
        cursor: &mut Self::Cursor,
        emit: impl FnMut(Ump) -> ControlFlow<()>,
    ) {
        let source = source.general_midi();
        let _ = source.finish_message(record, cursor, emit).unwrap();
    }

    fn record_sent(record: &mut Self::Record, reader: &mut Reader, packet: Ump) {
        match packet.decode() {
            Ok(Message::Midi1ChannelVoice(address, message)) => {
                if let Some(voice) = record.translate(address.channel, message) {
                    record.record_sent(address.channel, voice);
                }
            }
            Ok(Message::Midi2ChannelVoice(address, voice)) => {
                record.record_sent(address.channel, voice);
            }
            _ => {
                if let Some(Received::Message(heard)) = reader.push(packet) {
                    record.record_sent_universal(&heard);
                }
            }
        }
    }
}

struct Player<W: Walk> {
    source: Instrument,
    target: Instrument,
    record: W::Record,
    reader: Reader,
    protocol: Protocol,
}

impl<W: Walk> Clone for Player<W> {
    fn clone(&self) -> Self {
        Self {
            source: self.source.clone(),
            target: self.target.clone(),
            record: self.record.clone(),
            reader: self.reader.clone(),
            protocol: self.protocol,
        }
    }
}

impl<W: Walk> Player<W> {
    fn new(config: Config, protocol: Protocol, before: &[Step], song: &[Step]) -> Self {
        let mut source = Instrument::new(config);
        source.play(song.iter().flatten());
        let mut target = Instrument::new(config);
        target.play(before.iter().flatten());
        Self {
            source,
            target,
            record: W::record(config),
            reader: Reader::new(Group::MIN, DeviceId::DEFAULT),
            protocol,
        }
    }

    /// Walks from `cursor` until `most` packets are out or the walk is over, and returns how many
    /// were and whether it stopped.
    fn walk(&mut self, cursor: &mut W::Cursor, most: usize) -> (usize, bool) {
        let mut sent = Vec::new();
        let flow = W::chase(&self.source.receiver, &mut self.record, cursor, |packet| {
            sent.push(packet);
            if sent.len() < most {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        });
        self.target.play(&sent);
        (sent.len(), flow.is_break())
    }

    fn chase(&mut self) -> usize {
        self.walk(&mut W::cursor(self.protocol), usize::MAX).0
    }

    fn finish_message(&mut self, cursor: &mut W::Cursor) {
        let mut sent = Vec::new();
        W::finish(&self.source.receiver, &mut self.record, cursor, |packet| {
            sent.push(packet);
            ControlFlow::Continue(())
        });
        self.target.play(&sent);
    }

    /// Passes a message on as it comes: the source reads it and the target is sent it.
    fn pass_on(&mut self, message: &[Ump]) {
        for &packet in message {
            self.source.play([&packet]);
            self.target.play([&packet]);
            W::record_sent(&mut self.record, &mut self.reader, packet);
        }
    }

    /// Stops the walk after `at` packets and goes on as `way` says.
    fn stopped(&mut self, at: usize, way: Way<'_>) -> usize {
        let mut cursor = W::cursor(self.protocol);
        if !self.walk(&mut cursor, at).1 {
            return 0;
        }
        let same = match way {
            Way::SameCursor => true,
            Way::NewCursor => {
                self.finish_message(&mut cursor);
                false
            }
            Way::Live(message, same) => {
                self.finish_message(&mut cursor);
                self.pass_on(message);
                same
            }
        };
        if !same {
            cursor = W::cursor(self.protocol);
        }
        self.walk(&mut cursor, usize::MAX).0
    }
}

/// The messages passed on live: a System Off, two Configuration Messages, a note's end and a
/// controller.
fn live_messages() -> [Vec<Ump>; 5] {
    let mcm = |manager, members| {
        vec![
            cc(manager, 101, 0),
            cc(manager, 100, 6),
            cc(manager, 6, members),
        ]
    };
    let off = channel_voice::Message::NoteOff {
        note: key(60),
        velocity: u7(0),
    };
    [
        non_real_time(universal::NonRealTime::GeneralMidi(gm::Mode::SystemOff)),
        mcm(0, 0),
        mcm(15, 3),
        vec![midi1(0, off)],
        vec![cc(0, 7, 33)],
    ]
}

/// Returns where stopping the walk of this song leaves another target than not stopping it.
fn differs<W: Walk>(
    config: Config,
    protocol: Protocol,
    before: &[Step],
    song: &[Step],
    live: &[Vec<Ump>],
    ways: &[(Way<'_>, Option<usize>)],
    found: &mut std::collections::BTreeMap<String, (usize, String)>,
) {
    let start = Player::<W>::new(config, protocol, before, song);
    let mut whole = start.clone();
    let packets = whole.chase();
    // For each way, what an unstopped walk ends at, and what a chase after that sends.
    let mut plain = whole.clone();
    let plain_again = plain.chase();
    let plain_state = plain.target.state(protocol);
    let passed_on: Vec<_> = live
        .iter()
        .map(|message| {
            let mut player = whole.clone();
            player.pass_on(message);
            let after = player.chase();
            let again = player.chase();
            (player.target.state(protocol), again, after)
        })
        .collect();
    for at in 1..=packets {
        for &(way, index) in ways {
            let mut player = start.clone();
            let resumed = player.stopped(at, way);
            // After a message passed on, a walk that had passed its place may leave some of it
            // to the next chase.
            let after = index.map(|_| player.chase());
            let again = player.chase();
            let state = player.target.state(protocol);
            let (wanted, wanted_again) = match index {
                Some(index) => (&passed_on[index].0, passed_on[index].1),
                None => (&plain_state, plain_again),
            };
            let what = match way {
                Way::SameCursor => "same cursor".to_owned(),
                Way::NewCursor => "new cursor".to_owned(),
                Way::Live(_, same) => format!("live {} same {same}", index.unwrap()),
            };
            let apart = state
                .iter()
                .zip(wanted)
                .find(|(has, wants)| has != wants && !wants.contains(" equal "));
            // Stopped after its last packet, a walk had passed every place: going on with the
            // same cursor, it and the chase after it send what the chase after an unstopped one
            // does.
            let owed = match (way, index, after) {
                (Way::Live(_, true), Some(index), Some(after)) if at == packets => {
                    Some((resumed + after, passed_on[index].2)).filter(|(has, wants)| has != wants)
                }
                _ => None,
            };
            if apart.is_none() && owed.is_none() && again == wanted_again {
                continue;
            }
            let detail = format!(
                "{protocol:?}, stopped after {at} of {packets}, {what}: {apart:?}, {owed:?}, then \
                 {again} packets and not {wanted_again}\nbefore {:?}\nsong {:?}",
                shown(before),
                shown(song),
            );
            let entry = found.entry(what).or_insert_with(|| (0, detail.clone()));
            entry.0 += 1;
            if detail.len() < entry.1.len() {
                entry.1 = detail;
            }
        }
    }
}

fn shown(steps: &[Step]) -> Vec<Vec<String>> {
    let steps = steps.iter();
    steps.map(|step| step.iter().map(short).collect()).collect()
}

/// The two ways that pass nothing on start from an instrument that another song left. Those
/// that pass a message on start from a new one: what is passed on before the walk has sent all
/// its Configuration Messages can be undone by one of them, on an instrument that had those
/// channels in a zone the record does not know of.
///
/// `zones` says whether the songs set any up: General MIDI 2's walk is given those that do not.
fn stop_the_drawn_songs<W: Walk>(zones: bool) {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let live: Vec<_> = live_messages()
        .into_iter()
        .filter(|message| zones || !sets_a_zone_up(message))
        .collect();
    let plain = [(Way::SameCursor, None), (Way::NewCursor, None)];
    let passing: Vec<_> = live
        .iter()
        .enumerate()
        .flat_map(|(index, message)| {
            [true, false].map(|same| (Way::Live(message, same), Some(index)))
        })
        .collect();
    let mut found = std::collections::BTreeMap::new();
    for round in 0..60 {
        let config = [routing_config(), config(), general_midi()][round % 3];
        let protocol = PROTOCOLS[random.below(2) as usize];
        let mut lists = [
            song(&mut random, 40),
            song(&mut random, 12),
            song(&mut random, 6),
        ];
        make_answerable(&mut random, round, protocol, &mut lists);
        if !zones {
            for list in &mut lists {
                list.retain(|step| !sets_a_zone_up(step));
            }
        }
        let [before, song, _] = &lists;
        differs::<W>(config, protocol, before, song, &live, &plain, &mut found);
        differs::<W>(config, protocol, &[], song, &live, &passing, &mut found);
    }
    let report: Vec<String> = found
        .iter()
        .map(|(way, (count, detail))| format!("{way}: {count} walks, such as {detail}"))
        .collect();
    assert!(report.is_empty(), "{}", report.join("\n\n"));
}

/// Whether `packets` hold an MPE Configuration Message.
fn sets_a_zone_up(packets: &[Ump]) -> bool {
    packets.len() == 3 && short(&packets[1]).contains("(100), value: U7(6)")
}

#[test]
fn a_walk_stopped_after_any_packet_ends_as_one_never_stopped() {
    stop_the_drawn_songs::<Mpe>(true);
}

#[test]
fn general_midi_2s_walk_stopped_after_any_packet_ends_so_too() {
    stop_the_drawn_songs::<GeneralMidi2>(false);
}

// Three that stopping found, each in the smallest songs that show it.

/// Stops the walk from `before` to `song` after each of its packets, in `ways`.
fn stop_one(before: &[Step], song: &[Step], ways: &[(Way<'_>, Option<usize>)], live: &[Vec<Ump>]) {
    let mut found = std::collections::BTreeMap::new();
    for protocol in PROTOCOLS {
        differs::<Mpe>(
            general_midi(),
            protocol,
            before,
            song,
            live,
            ways,
            &mut found,
        );
    }
    assert!(found.is_empty(), "{found:?}");
}

fn zone(manager: u8, members: u8) -> Step {
    vec![
        cc(manager, 101, 0),
        cc(manager, 100, 6),
        cc(manager, 6, members),
    ]
}

/// The record took a zone's stage for done while the deactivations were still to be sent.
#[test]
fn a_walk_stopped_among_its_put_backs_sends_the_rest() {
    let ways = [(Way::SameCursor, None)];
    let song = [zone(0, 0), zone(15, 0)];
    stop_one(&[zone(15, 3)], &song, &ways, &[]);
    let system_on = non_real_time(universal::NonRealTime::GeneralMidi(gm::Mode::SystemOn));
    stop_one(&[zone(15, 3)], &[system_on, zone(15, 0)], &ways, &[]);
}

/// The record counted one Configuration Message twice, once for each of its Data Entry packets.
#[test]
fn a_new_cursor_sends_the_put_backs_that_are_left() {
    let pressure = channel_voice::Message::PolyphonicKeyPressure {
        note: key(61),
        pressure: u7(127),
    };
    let song = [zone(0, 3), zone(0, 0)];
    stop_one(
        &[vec![midi1(2, pressure)]],
        &song,
        &[(Way::NewCursor, None)],
        &[],
    );
}

/// The end of a walk forgot a System Off that the walk had not sent.
#[test]
fn a_system_off_passed_on_during_a_walk_is_remembered() {
    let system_on = non_real_time(universal::NonRealTime::GeneralMidi(gm::Mode::SystemOn));
    let system_off = non_real_time(universal::NonRealTime::GeneralMidi(gm::Mode::SystemOff));
    let ways = [(Way::Live(&system_off, true), Some(0))];
    stop_one(
        &[],
        &[system_on, vec![cc(0, 7, 5)]],
        &ways,
        core::slice::from_ref(&system_off),
    );
}
