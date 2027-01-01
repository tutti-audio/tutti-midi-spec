//! A paced chase that stops midway: after every packet of every drawn song it is stopped, in the
//! ways an app can, and the target ends where a walk that was never stopped leaves it.

use core::cell::{Cell, RefCell};
use core::ops::ControlFlow;
use std::collections::BTreeSet;

use tutti_general_midi::mpe::Receiver;
use tutti_general_midi::mpe::{ChaseCursor, Checkpoint};
use tutti_general_midi::receiver::{self as general_midi_receiver, Config, InitializedMode, Modes};
use tutti_midi_receiver::{ChannelSettings, Program};
use tutti_midi1::U7;
use tutti_midi1::channel_voice;
use tutti_midi1::receiver::PedalsAndModes;
use tutti_mpe::Zones;
use tutti_mpe::zone::{Configuration, Kind as ZoneKind, MemberCount};
use tutti_ump::midi2::{Bank, ChannelVoice};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;
use tutti_ump::{Group, Message, Ump};
use tutti_universal_sysex::controller_destination_setting::{self as setting, ControlSource};
use tutti_universal_sysex::key_based_instrument_control as key_based;
use tutti_universal_sysex::tuning::{
    FrequencyData, KeyChange, KeyChanges, NonRealTime, SingleNoteTuningChangeBank,
};
use tutti_universal_sysex::universal::{Reader, Received};
use tutti_universal_sysex::{DeviceId, Universal, gm, universal};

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
    type Cursor: core::fmt::Debug;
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
    /// The source of this walk, where its stages are declared.
    const SOURCE: &str;
    /// The stages that hold no message to stop after.
    const SILENT: [&str; 2];
    fn preset(_record: &mut Self::Record, _layout: Option<Zones>) {}
}

thread_local! {
    /// The stages a walk of this test was stopped in.
    static STOPPED_IN: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
    /// Whether the songs under way are past the committed ones, where [`excused`] holds.
    static EXCUSING: Cell<bool> = const { Cell::new(false) };
    /// How many stops were excused as harmless, and as made good by a new record.
    static EXCUSED: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

/// The drawn songs that every run stops, none of which is excused anything.
const ROUNDS: usize = 36;

/// Returns the stages that hold a message and that no walk of this test was stopped in. A
/// cursor names its own stage first, and the variants are read from the source, so that a stage
/// added there has to be stopped in here.
fn stages_not_stopped_in<W: Walk>() -> Vec<String> {
    let body = W::SOURCE.split_once("\nenum Stage {\n").unwrap().1;
    let body = body.split_once("\n}\n").unwrap().0;
    let declared = body
        .lines()
        .filter_map(|line| line.trim().strip_suffix(','))
        .filter(|name| !name.starts_with("//") && !W::SILENT.contains(name));
    let stopped = STOPPED_IN.take();
    declared
        .filter(|&name| !stopped.contains(name))
        .map(str::to_owned)
        .collect()
}

struct Mpe;

impl Walk for Mpe {
    type Record = Checkpoint;
    type Cursor = ChaseCursor;
    const SOURCE: &str = include_str!("../../src/mpe/chase.rs");
    const SILENT: [&str; 2] = ["Return", "End"];

    fn preset(record: &mut Checkpoint, layout: Option<Zones>) {
        *record = record.clone().with_initialized_layout(layout);
    }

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
    const SOURCE: &str = include_str!("../../src/receiver/chase.rs");
    // The System message is sent once its stage is left.
    const SILENT: [&str; 2] = ["System", "End"];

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
    config: Config,
    source: Instrument,
    target: Instrument,
    record: W::Record,
    reader: Reader,
    protocol: Protocol,
}

impl<W: Walk> Clone for Player<W> {
    fn clone(&self) -> Self {
        Self {
            config: self.config,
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
            config,
            source,
            target,
            record: W::record(config),
            reader: Reader::new(Group::MIN, DeviceId::DEFAULT),
            protocol,
        }
    }

    /// Gives both instruments and the record the zones of `layout` to start with.
    fn preset(&mut self, config: Config, layout: Option<Zones>) {
        self.target.receiver = Receiver::new(Group::MIN, config).with_initialized_layout(layout);
        W::preset(&mut self.record, layout);
    }

    /// Has the source read `song` from its start instead, as a player does that jumps.
    fn jump(&mut self, config: Config, layout: Option<Zones>, song: &[Step]) {
        self.source = Instrument::new(config);
        self.source.receiver = Receiver::new(Group::MIN, config).with_initialized_layout(layout);
        self.source.play(song.iter().flatten());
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
        if flow.is_break() {
            let debug = format!("{cursor:?}");
            let stage = debug.split_once("stage: ").unwrap().1;
            let stage = stage.split([',', ' ']).next().unwrap().to_owned();
            STOPPED_IN.with_borrow_mut(|stages| stages.insert(stage));
        }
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

    /// Takes a new record of an instrument that may stand anywhere, and chases.
    fn begin_anew(&mut self) {
        self.record = W::record(self.config);
        self.reader = Reader::new(Group::MIN, DeviceId::DEFAULT);
        self.chase();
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

/// Returns whether the instrument is set as `wanted` says, but for what no one hears: a
/// parameter left selected on a channel that `song` selects none on, and bank 0 named or not on
/// a channel that starts on it.
fn sounds_as<W: Walk>(player: &Player<W>, wanted: &[String], song: &[Step]) -> bool {
    let selects_on = Apart::new(song).selects_on;
    let state = player.target.state(player.protocol);
    state.iter().zip(wanted).all(|(has, wants)| {
        let (on, what) = wants.split_once(' ').unwrap_or_default();
        let on = on.parse::<u8>().ok();
        let unnamed = |line: &str| line.replace("Some(Bank { msb: U7(0), lsb: U7(0) })", "None");
        has == wants
            || wants.contains(" equal ")
            || on.is_some_and(|on| {
                what.starts_with("selected ") && !selects_on[usize::from(on)]
                    || what.starts_with("program ")
                        && unnamed(has) == unnamed(wants)
                        && starts_on_bank_0(&player.source, on)
            })
    })
}

/// Returns whether a stop that passed `message` on leaves nothing to fail a long run for: what
/// is apart is not heard, or a zone message reached the instrument during the walk and a new
/// record makes it good, as the docs of `for_unknown_instrument` say.
fn excused<W: Walk>(
    player: &Player<W>,
    passed: &Player<W>,
    message: &[Ump],
    song: &[Step],
) -> bool {
    if !sets_a_zone_up(message) {
        return false;
    }
    let (harmless, made_good) = EXCUSED.get();
    if sounds_as(player, &passed.target.state(passed.protocol), song) {
        EXCUSED.set((harmless + 1, made_good));
        return true;
    }
    let (mut player, mut passed) = (player.clone(), passed.clone());
    player.begin_anew();
    passed.begin_anew();
    // Where the two differ, the stopped one is right if it is set as the source is.
    let source = player.source.state(player.protocol);
    let wanted = passed.target.state(passed.protocol);
    let has = player.target.state(player.protocol);
    let wanted: Vec<String> = (has.iter().zip(wanted).zip(source))
        .map(|((has, wants), source)| if *has == source { source } else { wants })
        .collect();
    let mends = sounds_as(&player, &wanted, song);
    EXCUSED.set((harmless, made_good + usize::from(mends)));
    mends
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
    stop_each(&start, [before, song], live, ways, found);
}

/// Stops the walk of `start` after each of its packets, in `ways`. The two lists are what led
/// there, to be shown.
fn stop_each<W: Walk>(
    start: &Player<W>,
    [before, song]: [&[Step]; 2],
    live: &[Vec<Ump>],
    ways: &[(Way<'_>, Option<usize>)],
    found: &mut std::collections::BTreeMap<String, (usize, String)>,
) {
    let protocol = start.protocol;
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
            (player.target.state(protocol), again, after, player)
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
            let mut apart = state
                .iter()
                .zip(wanted)
                .find(|(has, wants)| has != wants && !wants.contains(" equal "));
            if apart.is_some()
                && EXCUSING.get()
                && let (Way::Live(message, _), Some(index)) = (way, index)
                && excused(&player, &passed_on[index].3, message, song)
            {
                apart = None;
            }
            // Stopped after its last packet, a walk had passed every place: going on with the
            // same cursor, it and the chase after it send what the chase after an unstopped one
            // does.
            let owed = match (way, index, after) {
                (Way::Live(message, true), Some(index), Some(after)) if at == packets => {
                    // A zone's first Configuration Message makes a record that did not know
                    // the zones forget what it sent, so the walk that goes on may write some
                    // of it over again.
                    let wants = passed_on[index].2;
                    let has = resumed + after;
                    let repeats = sets_a_zone_up(message) && has > wants;
                    (has != wants && !repeats).then_some((has, wants))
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

/// Stops the walks of the drawn songs, and passes messages on while they are stopped.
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
    // `STOP_ROUNDS=6000` draws more songs than a test run has time for. Past the committed ones,
    // two kinds of difference are known, and `excused` lets them by.
    let rounds = std::env::var("STOP_ROUNDS").ok();
    let rounds = rounds.and_then(|rounds| rounds.parse().ok());
    for round in 0..rounds.unwrap_or(ROUNDS) {
        EXCUSING.set(round >= ROUNDS);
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
        differs::<W>(config, protocol, before, song, &live, &passing, &mut found);
    }
    EXCUSING.set(false);
    let (harmless, made_good) = EXCUSED.get();
    if harmless + made_good > 0 {
        println!("excused: {harmless} not heard, {made_good} made good by a new record");
    }
    // Songs for the stages that the drawn ones seldom have a message in: each is chased to in
    // full, and then another is, as after a jump. A preset zone is what a walk back to the start
    // has Sensitivities and Modes to write for.
    let songs = songs_for_each_stage(zones);
    let count = MemberCount::new(5).unwrap();
    let preset = Some(Zones::from_zone(
        Configuration::new(ZoneKind::Lower, count).into(),
    ));
    let jumps = if zones {
        vec![
            (7, 8, routing_config(), None),
            (8, 7, config(), None),
            (2, 4, config(), preset),
            (0, 3, general_midi(), preset),
        ]
    } else {
        vec![(3, 1, general_midi(), None), (6, 5, routing_config(), None)]
    };
    for (first, then, config, layout) in jumps {
        let (first, then) = (&songs[first], &songs[then]);
        for protocol in PROTOCOLS {
            let mut start = Player::<W>::new(config, protocol, &[], &[]);
            start.preset(config, layout);
            start.jump(config, layout, first);
            start.chase();
            start.jump(config, layout, then);
            let lists = [first.as_slice(), then.as_slice()];
            stop_each(&start, lists, &live, &plain, &mut found);
            stop_each(&start, lists, &live, &passing, &mut found);
        }
    }
    let report: Vec<String> = found
        .iter()
        .map(|(way, (count, detail))| format!("{way}: {count} walks, such as {detail}"))
        .collect();
    assert!(report.is_empty(), "{}", report.join("\n\n"));
    assert_eq!(stages_not_stopped_in::<W>(), [""; 0]);
}

/// Songs that set up what the drawn ones seldom leave on at their end: zones, members that
/// differ, bend sensitivities, routings, Mono Mode, pedals, drums, effects and tunings.
fn songs_for_each_stage(zones: bool) -> Vec<Vec<Step>> {
    let control = |on, controller, value| vec![cc(on, controller, value)];
    let program = |on, value| {
        let message = channel_voice::Message::ProgramChange(u7(value));
        vec![midi1(on, message)]
    };
    let parameter = |on, number, value| vec![cc(on, 101, 0), cc(on, 100, number), cc(on, 6, value)];
    let routing = |on| {
        let destination = setting::Destination {
            parameter: MaybeReserved::Value(setting::ControlledParameter::Pitch),
            range: u7(0x46),
        };
        let message = setting::Message::new(ControlSource::ChannelPressure, channel(on))
            .with_destination(destination)
            .unwrap();
        sysex(Universal::RealTime(
            universal::RealTime::ControllerDestinationSetting(message),
        ))
    };
    let key_volume = |on| {
        let control = key_based::Control {
            controller: key_based::ControllerNumber::new(7).unwrap(),
            value: u7(30),
        };
        let message = key_based::Message::new(channel(on), key(60))
            .with_control(control)
            .unwrap();
        sysex(Universal::RealTime(
            universal::RealTime::KeyBasedInstrumentControl(message),
        ))
    };
    let stored_tuning = |program| {
        let mut changes = KeyChanges::new();
        let change = KeyChange {
            key: key(64),
            frequency: FrequencyData::equal_tempered(key(67)),
        };
        changes.push_within_capacity(change).unwrap();
        non_real_time(universal::NonRealTime::MidiTuningStandard(
            NonRealTime::SingleNoteTuningChangeWithBank(SingleNoteTuningChangeBank {
                bank: U7::MIN,
                program: u7(program),
                changes,
            }),
        ))
    };
    let system_on = |mode| non_real_time(universal::NonRealTime::GeneralMidi(mode));
    let level_2 = system_on(gm::Mode::Level2SystemOn);
    let melody = vec![
        level_2.clone(),
        control(9, 0, 0x78),
        program(9, 8),
        key_volume(10),
        routing(0),
        routing(5),
        control(0, 64, 127),
        control(0, 7, 90),
        parameter(0, 0, 12),
        program(2, 7),
    ];
    // Channel 11 is told what a drum channel drops, and then made one.
    let drums = vec![
        level_2.clone(),
        control(10, 0, 0x79),
        program(10, 3),
        parameter(10, 2, 0x42),
        control(10, 5, 64),
        control(10, 0, 0x78),
        program(10, 16),
        key_volume(10),
    ];
    let tuned = vec![
        level_2.clone(),
        stored_tuning(1),
        parameter(0, 3, 1),
        parameter(1, 3, 1),
    ];
    // With no System message: a target that was told one is returned to the start first.
    let own = vec![control(0, 7, 4), parameter(1, 0, 24), program(2, 9)];
    // A stored program 0 ends the equal temperament that a System message leaves. A target
    // that has the program and was left in equal temperament is told to select it.
    let program_0 = vec![stored_tuning(0)];
    let left_equal = vec![stored_tuning(0), level_2.clone()];
    let bare = vec![level_2.clone()];
    let mut songs = vec![melody, drums, tuned, own, bare, program_0, left_equal];
    if zones {
        songs.extend([
            vec![
                level_2.clone(),
                zone(0, 3),
                zone(15, 3),
                parameter(1, 0, 24),
                control(0, 64, 127),
                control(1, 74, 9),
                control(15, 7, 70),
                routing(0),
            ],
            // Members that differ, in a Mono Mode zone.
            vec![
                zone(0, 3),
                program(1, 30),
                program(2, 31),
                control(1, 126, 1),
            ],
        ]);
    }
    songs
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

/// The walk a new cursor took left the sensitivity it wrote for a zone's member selected, on a
/// target that had no parameter selected.
#[test]
fn a_sensitivity_that_is_written_is_let_go() {
    let count = MemberCount::new(5).unwrap();
    let preset = Some(Zones::from_zone(
        Configuration::new(ZoneKind::Lower, count).into(),
    ));
    let volume = vec![cc(0, 7, 4)];
    let level_2 = non_real_time(universal::NonRealTime::GeneralMidi(
        gm::Mode::Level2SystemOn,
    ));
    let system_off = non_real_time(universal::NonRealTime::GeneralMidi(gm::Mode::SystemOff));
    let ways = [(Way::Live(&system_off, false), Some(0))];
    let mut found = std::collections::BTreeMap::new();
    let sensitivity = vec![cc(1, 101, 0), cc(1, 100, 0), cc(1, 6, 24)];
    let (first, then) = ([volume, sensitivity], [level_2]);
    let mut start = Player::<Mpe>::new(general_midi(), Protocol::Midi1, &[], &[]);
    start.preset(general_midi(), preset);
    start.jump(general_midi(), preset, &first);
    start.chase();
    start.jump(general_midi(), preset, &then);
    let live = core::slice::from_ref(&system_off);
    stop_each(&start, [&first, &then], live, &ways, &mut found);
    assert!(found.is_empty(), "{found:?}");
}

/// The line of channel 6's volume in what the target holds.
fn volume_of_channel_6(player: &Player<Mpe>, protocol: Protocol) -> Vec<String> {
    let state = player.target.state(protocol);
    let is_it = |line: &&String| line.starts_with("5 cc 7 ");
    state.iter().filter(is_it).cloned().collect()
}

/// A fader that a person moves while a chase is still being sent, before the chase has set up
/// the zones of an instrument whose zones it does not know.
#[test]
fn a_fader_moved_while_a_chase_is_being_sent_is_sent_again() {
    let volume = vec![cc(0, 7, 33)];
    let ways = [(Way::Live(&volume, true), Some(0))];
    let song = [zone(0, 0), zone(15, 0)];
    stop_one(
        &[zone(15, 15)],
        &song,
        &ways,
        core::slice::from_ref(&volume),
    );
}

/// A zone turned off after a chase puts its channels back on an instrument that was left in it.
#[test]
fn a_zone_turned_off_after_a_chase_keeps_the_volume() {
    for protocol in PROTOCOLS {
        let song = [vec![cc(5, 7, 33)]];
        let mut player = Player::<Mpe>::new(general_midi(), protocol, &[zone(0, 15)], &song);
        player.chase();
        let wanted = volume_of_channel_6(&player, protocol);
        player.pass_on(&zone(0, 0));
        assert_ne!(volume_of_channel_6(&player, protocol), wanted);
        player.chase();
        assert_eq!(
            volume_of_channel_6(&player, protocol),
            wanted,
            "{protocol:?}"
        );
    }
}

/// A walk back to the start that is stopped in a sensitivity and then dropped, its message
/// finished, leaves no parameter selected.
#[test]
fn a_finished_sensitivity_is_let_go() {
    let count = MemberCount::new(5).unwrap();
    let preset = Some(Zones::from_zone(
        Configuration::new(ZoneKind::Lower, count).into(),
    ));
    let song = [vec![
        cc(1, 101, 0),
        cc(1, 100, 0),
        cc(1, 6, 24),
        cc(1, 101, 127),
        cc(1, 100, 127),
    ]];
    let mut start = Player::<Mpe>::new(general_midi(), Protocol::Midi1, &[], &[]);
    start.preset(general_midi(), preset);
    start.jump(general_midi(), preset, &song);
    start.chase();
    let mut stopped_in_it = 0;
    for at in 1.. {
        let mut player = start.clone();
        let mut cursor = Mpe::cursor(Protocol::Midi1);
        let mut sent = Vec::new();
        let source = &player.source.receiver;
        let flow = source
            .chase_to_start_paced(&mut player.record, &mut cursor, |packet| {
                sent.push(packet);
                if sent.len() < at {
                    ControlFlow::Continue(())
                } else {
                    ControlFlow::Break(())
                }
            })
            .unwrap();
        if flow.is_continue() {
            break;
        }
        player.target.play(&sent);
        if !format!("{cursor:?}").contains("stage: Sensitivities") {
            continue;
        }
        stopped_in_it += 1;
        player.finish_message(&mut cursor);
        let general_midi = player.target.receiver.general_midi();
        let voice = general_midi.universal_receiver().channel_voice_receiver();
        for channel in tutti_midi1::MidiChannel::all() {
            assert_eq!(voice.selected_registered(channel), None, "after {at}");
        }
    }
    assert_ne!(stopped_in_it, 0);
}

/// A zone passed on while the walk is among its own leaves the record wrong, and a new record
/// makes it good.
#[test]
fn a_zone_passed_on_during_a_chase_is_made_good_by_a_new_record() {
    for protocol in PROTOCOLS {
        let before = [vec![cc(5, 7, 33)]];
        let song = [zone(15, 15)];
        let start = Player::<Mpe>::new(general_midi(), protocol, &before, &song);
        let mut whole = start.clone();
        whole.chase();
        whole.pass_on(&zone(15, 3));
        whole.chase();
        let wanted = volume_of_channel_6(&whole, protocol);

        let mut player = start;
        let mut cursor = Mpe::cursor(protocol);
        player.walk(&mut cursor, 1);
        player.finish_message(&mut cursor);
        player.pass_on(&zone(15, 3));
        player.walk(&mut cursor, usize::MAX);
        assert_eq!(player.chase(), 0);
        assert_ne!(volume_of_channel_6(&player, protocol), wanted);
        player.record = Mpe::record(general_midi());
        player.chase();
        assert_eq!(
            volume_of_channel_6(&player, protocol),
            wanted,
            "{protocol:?}"
        );
    }
}

/// A record that knew everything carries out what a zone passed on does to its channels.
#[test]
fn a_record_that_knew_everything_carries_out_a_zone_passed_on() {
    for protocol in PROTOCOLS {
        let song = [vec![cc(5, 7, 33)]];
        let mut player = Player::<Mpe>::new(general_midi(), protocol, &[], &song);
        player.record = player.target.receiver.checkpoint();
        player.chase();
        let wanted = volume_of_channel_6(&player, protocol);
        // The instrument is sent the zone; the song does not have it.
        for packet in zone(0, 15) {
            player.target.play([&packet]);
            Mpe::record_sent(&mut player.record, &mut player.reader, packet);
        }
        assert_ne!(volume_of_channel_6(&player, protocol), wanted);
        player.chase();
        assert_eq!(
            volume_of_channel_6(&player, protocol),
            wanted,
            "{protocol:?}"
        );
    }
}

/// A Reset All Controllers on channel 1 goes to the members of a zone that an instrument may
/// have been left in.
#[test]
fn a_reset_on_a_manager_channel_is_made_good_on_its_zone() {
    let count = MemberCount::new(5).unwrap();
    let preset = Some(Zones::from_zone(
        Configuration::new(ZoneKind::Lower, count).into(),
    ));
    for protocol in PROTOCOLS {
        let song = [vec![cc(5, 11, 10)]];
        let mut player = Player::<Mpe>::new(general_midi(), protocol, &[], &song);
        player.target.receiver =
            Receiver::new(Group::MIN, general_midi()).with_initialized_layout(preset);
        let expression = |player: &Player<Mpe>| {
            let state = player.target.state(protocol);
            let is_it = |line: &&String| line.starts_with("5 cc 11 ");
            state.iter().filter(is_it).cloned().collect::<Vec<_>>()
        };
        player.chase();
        let wanted = expression(&player);
        player.pass_on(&[cc(0, 121, 0)]);
        assert_ne!(expression(&player), wanted);
        player.chase();
        assert_eq!(expression(&player), wanted, "{protocol:?}");
    }
}

/// Returns the banks `chase` names for `channel`, each as (MSB, LSB).
fn banks_named(chase: &[Ump], channel: u8) -> Vec<(u8, u8)> {
    let mut banks = Vec::new();
    let mut msb = 0;
    for packet in chase {
        match packet.decode() {
            Ok(Message::Midi1ChannelVoice(
                address,
                channel_voice::Message::ControlChange { controller, value },
            )) if address.channel.index() == usize::from(channel) => match controller.get() {
                0 => msb = value.get(),
                32 => banks.push((msb, value.get())),
                _ => {}
            },
            Ok(Message::Midi2ChannelVoice(
                address,
                ChannelVoice::ProgramChange {
                    bank: Some(bank), ..
                },
            )) if address.channel.index() == usize::from(channel) => {
                banks.push((bank.msb.get(), bank.lsb.get()));
            }
            _ => {}
        }
    }
    banks
}

/// A program sent again after a forgetting names the bank its channel starts on, whatever that
/// is, where the song named none: a drum channel is not sent a melody's.
#[test]
fn a_program_sent_again_names_the_bank_its_channel_starts_on() {
    let own = general_midi().with_modes(Modes::Own(
        InitializedMode {
            initial_values: ChannelSettings::DEFAULT.with_program(Program {
                bank: Some(Bank {
                    msb: u7(5),
                    lsb: u7(3),
                }),
                number: u7(0),
            }),
            ..InitializedMode::PLAIN
        },
        PedalsAndModes::Apply,
    ));
    let level = |mode| Some(non_real_time(universal::NonRealTime::GeneralMidi(mode)));
    let cases = [
        (config(), None, [(0, 0), (0, 0)]),
        (own, None, [(5, 3), (5, 3)]),
        (
            general_midi(),
            level(gm::Mode::SystemOn),
            [(0x79, 0), (0x78, 0)],
        ),
        (
            general_midi(),
            level(gm::Mode::Level2SystemOn),
            [(0x79, 0), (0x78, 0)],
        ),
    ];
    for (config, mode, banks) in cases {
        for protocol in PROTOCOLS {
            let program = |on| vec![midi1(on, channel_voice::Message::ProgramChange(u7(7)))];
            // A Bank Select that waits after the program, so that the program's own bank has
            // to be said before it can be sent again.
            let waits = |on| vec![cc(on, 0, 1), cc(on, 32, 2)];
            let mut song: Vec<Step> = mode.clone().into_iter().collect();
            song.extend([program(0), program(9), waits(0), waits(9)]);
            let mut player = Player::<Mpe>::new(config, protocol, &[], &song);
            player.chase();
            for channel in tutti_midi1::MidiChannel::all() {
                player.record.forget_channel(channel);
            }
            let mut chase = Vec::new();
            let source = &player.source.receiver;
            let mut cursor = Mpe::cursor(protocol);
            let flow = source
                .chase_paced(&mut player.record, &mut cursor, |packet| {
                    chase.push(packet);
                    ControlFlow::Continue(())
                })
                .unwrap();
            assert!(flow.is_continue());
            for (channel, bank) in [0, 9].into_iter().zip(banks) {
                let named = banks_named(&chase, channel);
                assert!(
                    named.iter().all(|&named| named == bank || named == (1, 2))
                        // MIDI 2.0 has no Bank Select to wait, and may leave the bank unnamed.
                        && (protocol == Protocol::Midi2 || named.contains(&bank)),
                    "{protocol:?} {mode:?}: channel {channel} starts on {bank:?}, sent {named:?}"
                );
            }
        }
    }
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
