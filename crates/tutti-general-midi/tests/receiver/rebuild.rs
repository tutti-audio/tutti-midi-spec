//! A device rebuilt part way through a stream, from the chase of the one that read it and its
//! [parser state](Receiver::parser_state), reads the rest of the stream as that one does.
//!
//! The rebuilt device is one that has read something else, then [`Receiver::reset`] and
//! [`Receiver::clear_tunings`].

use tutti_general_midi::slot_path;
use tutti_midi_receiver::Generator;
use tutti_midi_testing::assert_only_controllers_added;
use tutti_midi1::channel_voice::Message as Midi1;
use tutti_midi1::parameter_number::Nrpn;
use tutti_midi1::receiver::PedalsAndModes;
use tutti_ump::soundfont_nrpn;
use tutti_ump::stream::Protocol;
use tutti_universal_sysex::controller_destination_setting::ControlSource;
use tutti_universal_sysex::scalable_polyphony::{ChannelMip, MipTable, MipValue};

use super::checkpoint::{Step, apply, end_notes};
use super::destinations::{routed, setting};
use super::effects::global_parameters;
use super::keys::key_message;
use super::protocol::{chase, dump, feed, small};
use super::returns::{acting, paced, told_midi1};
use super::*;

/// Streams of each family and configuration.
const STREAMS: u64 = 30;

/// Linear congruential, so that a seed is a stream.
struct Random(u64);

impl Random {
    fn below(&mut self, below: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % below
    }

    fn pick<T: Copy>(&mut self, values: &[T]) -> T {
        values[self.below(values.len() as u64) as usize]
    }

    fn seven(&mut self) -> u8 {
        self.below(128) as u8
    }
}

/// A Melody Channel and the two switchable ones.
fn some_channel(random: &mut Random) -> u8 {
    random.pick(&[0, 9, 10])
}

fn drum_key(random: &mut Random) -> u8 {
    36 + random.below(4) as u8
}

fn universal_step(message: Universal) -> Step {
    Step::Universal(Box::new(message))
}

fn midi1_control(on: u8, controller: u8, value: u8) -> Step {
    let controller = ControllerNumber::new(controller).unwrap();
    let value = u7(value);
    Step::Midi1(on, Midi1::ControlChange { controller, value })
}

/// What a MIDI 1.0 stream leaves waiting, which no chase writes: the Bank Select of the next
/// Program Change, the parameter Data Entry, Data Increment and Data Decrement go to, the
/// first byte of a Data Entry, and the High Resolution Velocity Prefix.
fn waiting(random: &mut Random) -> Step {
    let on = some_channel(random);
    let value = random.seven();
    match random.below(8) {
        0 => {
            let bank = random.pick(&[PERCUSSION_BANK, SOUND_SET_BANK]);
            midi1_control(on, 0, bank.get())
        }
        1 => midi1_control(on, 32, random.below(3) as u8),
        2 => Step::Midi1(on, Midi1::ProgramChange(u7(random.below(3) as u8 * 8))),
        3 => midi1_control(on, 101, random.pick(&[0, 127])),
        4 => midi1_control(on, 100, random.pick(&[0, 1, 2, 5, 127])),
        5 => midi1_control(on, random.pick(&[6, 38]), value),
        6 => midi1_control(on, random.pick(&[96, 97]), value),
        _ => midi1_control(on, 88, value),
    }
}

/// Tuning programs, which a reset keeps, and the selections that play them.
fn tuning(random: &mut Random) -> Step {
    let on = some_channel(random);
    let bank = random.below(2) as u8;
    let program = random.below(3) as u8;
    match random.below(3) {
        0 => {
            let message = dump(u7(bank), u7(program), random.seven(), random.below(2) == 0);
            universal_step(message)
        }
        1 => Step::Voice(
            on,
            registered(Rpn::TUNING_PROGRAM_SELECT, u32::from(program) << 25),
        ),
        _ => Step::Voice(
            on,
            registered(Rpn::TUNING_BANK_SELECT, u32::from(bank) << 25),
        ),
    }
}

fn roles_and_programs(random: &mut Random) -> Step {
    let on = some_channel(random);
    match random.below(8) {
        0..=2 => {
            let bank = random.pick(&[Some(PERCUSSION_BANK), Some(SOUND_SET_BANK), None]);
            let program = random.pick(&[0, 8, 40, 56]);
            Step::Voice(on, program_change(program, bank))
        }
        3 => Step::Voice(on, control_change(126, random.below(2) as u8)),
        4 => Step::Voice(on, control_change(127, 0)),
        5 => Step::Voice(on, note_off(drum_key(random))),
        _ => Step::Voice(on, note_on(drum_key(random))),
    }
}

fn key_values(random: &mut Random) -> Step {
    let on = some_channel(random);
    match random.below(6) {
        0..=2 => {
            let control = random.pick(&[7, 10, 71, 74, 91, 93]);
            let pair = (control, random.seven());
            universal_step(key_message(on, drum_key(random), &[pair]))
        }
        3 => Step::Voice(
            on,
            program_change(random.pick(&[0, 8]), Some(PERCUSSION_BANK)),
        ),
        4 => Step::Voice(on, control_change(121, 0)),
        _ => Step::Voice(on, note_on(drum_key(random))),
    }
}

fn effects(random: &mut Random) -> Step {
    let on = some_channel(random);
    match random.below(5) {
        0 => universal_step(global_parameters(
            slot_path::reverb(),
            &[(random.below(2) as u8, random.pick(&[0, 1, 2, 3, 4, 8]))],
        )),
        1 => universal_step(global_parameters(
            slot_path::chorus(),
            &[(random.below(5) as u8, random.below(6) as u8)],
        )),
        2 => {
            let source = random.pick(&[
                ControlSource::ChannelPressure,
                routed(1),
                routed(7),
                routed(64),
                routed(71),
            ]);
            let pair = (random.below(6) as u8, 0x40 + random.below(8) as u8);
            universal_step(setting(source, on, &[pair]))
        }
        _ => {
            // 39 and 43 are the low parts of 7 and 11.
            let controller = random.pick(&[91, 93, 7, 11, 39, 43, 64, 66]);
            Step::Voice(on, control_change(controller, random.seven()))
        }
    }
}

fn system(random: &mut Random) -> Step {
    let on = some_channel(random);
    let value = random.seven();
    match random.below(8) {
        0 => {
            let mode = random.pick(&[
                gm::Mode::SystemOn,
                gm::Mode::Level2SystemOn,
                gm::Mode::SystemOff,
            ]);
            universal_step(general_midi(mode))
        }
        1 => universal_step(coarse_tuning(0x3C + random.below(8) as u8)),
        2 => universal_step(volume(u16::from(value) << 7)),
        3 => Step::Own(Box::new(volume(u16::from(value) << 7))),
        4 => Step::Voice(
            on,
            ChannelVoice::AssignableController {
                controller: Nrpn::new(soundfont_nrpn::BANK, u7(8 + random.below(3) as u8)),
                value: ControlValue::new(u32::from(value) << 25),
            },
        ),
        5 => Step::Voice(
            on,
            program_change(random.pick(&[0, 8]), Some(SOUND_SET_BANK)),
        ),
        _ => {
            let controller = random.pick(&[1, 7, 10, 11, 64, 74]);
            Step::Voice(on, control_change(controller, value))
        }
    }
}

fn mip(random: &mut Random) -> Step {
    let on = some_channel(random);
    match random.below(4) {
        0 => {
            let pair = |channel_number, notes: u8| ChannelMip {
                channel: channel(channel_number),
                polyphony: MipValue::new(notes).unwrap(),
            };
            let first = 1 + random.below(20) as u8;
            let table = MipTable::new().with_pair(pair(on, first)).unwrap();
            let second = first + random.below(8) as u8;
            let table = table.with_pair(pair((on + 1) % 16, second)).unwrap();
            universal_step(Universal::RealTime(universal::RealTime::ScalablePolyphony(
                table,
            )))
        }
        1 => universal_step(general_midi(
            random.pick(&[gm::Mode::Level2SystemOn, gm::Mode::SystemOff]),
        )),
        _ => Step::Voice(on, note_on(drum_key(random))),
    }
}

/// What a drum channel ignores (RP-024), on Channels that move between the roles.
fn ignored(random: &mut Random) -> Step {
    let on = some_channel(random);
    let value = random.seven();
    match random.below(8) {
        0 => {
            let bank = random.pick(&[PERCUSSION_BANK, SOUND_SET_BANK]);
            Step::Voice(on, program_change(0, Some(bank)))
        }
        1 => Step::Voice(
            on,
            ChannelVoice::ChannelPressure(ControlValue::from_u7(u7(value))),
        ),
        2 => Step::Voice(on, bend(u32::from(value) << 25)),
        3 => {
            let rpn = random.pick(&[
                Rpn::PITCH_BEND_SENSITIVITY,
                Rpn::CHANNEL_FINE_TUNING,
                Rpn::CHANNEL_COARSE_TUNING,
                Rpn::MODULATION_DEPTH_RANGE,
            ]);
            Step::Voice(on, registered(rpn, (random.below(8) as u32) << 25))
        }
        _ => {
            let controller = random.pick(&[1, 33, 64, 65, 66, 67, 71, 74, 78]);
            let value = random.pick(&[0, 127, value]);
            Step::Voice(on, control_change(controller, value))
        }
    }
}

/// The messages `family` picks, with tunings and halves of MIDI 1.0 messages among them.
fn among(family: fn(&mut Random) -> Step, random: &mut Random) -> Step {
    match random.below(10) {
        0 => tuning(random),
        1 | 2 => waiting(random),
        _ => family(random),
    }
}

/// The rebuilt device: `used`, emptied, then told `source`'s chase and parser state.
fn rebuild(mut used: Receiver<u32>, source: &Receiver<u32>) -> Receiver<u32> {
    used.reset();
    used.clear_tunings();
    feed(&mut used, &chase(source), false);
    used.restore_parser_state(&source.parser_state());
    used
}

/// The same from a device with a history of its own: `used` keeps what it was told, and is
/// given the paced chase of `source` against that.
fn jump(mut used: Receiver<u32>, source: &Receiver<u32>, id: u32) -> Receiver<u32> {
    end_notes(&mut used, id);
    let mut told = used.checkpoint();
    let packets = paced(source, &mut told, Protocol::Midi2, false);
    feed(&mut used, &packets, false);
    used.restore_parser_state(&source.parser_state());
    used
}

/// Asserts that the two read alike: what acts of them, their status, what each drum channel
/// ignores, what a chase writes of each, and the notes struck next.
///
/// A rebuilt device has one difference: what a Reset All Controllers returned (`lifted`), the
/// chase wrote to it as messages, so after a change of role its record says more than the
/// history's and its chase writes controllers the history's leaves out. The values they end at
/// are equal.
fn assert_alike(
    history: &mut Receiver<u32>,
    rebuilt: &mut Receiver<u32>,
    lifted: bool,
    id: u32,
    what: &str,
) {
    assert_eq!(history.status(), rebuilt.status(), "{what}");
    // A device in a mode of its own keeps what its keys were given in that mode (CA-023).
    assert_eq!(acting(history, true), acting(rebuilt, true), "{what}");
    let probes = [control_change(1, 64), bend(0), control_change(7, 64)];
    for on in MidiChannel::all() {
        for probe in &probes {
            assert_eq!(
                history.ignores(on, probe),
                rebuilt.ignores(on, probe),
                "{what}: {on:?} {probe:?}"
            );
        }
    }
    let (a, b) = (chase(history), chase(rebuilt));
    if lifted && a != b {
        assert_only_controllers_added(&a, &b, what);
    } else {
        assert_eq!(a, b, "{what}");
    }
    end_notes(history, id);
    end_notes(rebuilt, id);
    let mut id = id;
    for on in [0, 9, 10] {
        for number in [30, 36, 45] {
            apply(history, &Step::Voice(on, note_on(number)), id);
            apply(rebuilt, &Step::Voice(on, note_on(number)), id);
            let read = |receiver: &Receiver<u32>| {
                let voice = receiver.universal_receiver().channel_voice_receiver();
                (
                    receiver.universal_receiver().note_tuning(id),
                    voice.pitch(id),
                )
            };
            assert_eq!(read(history), read(rebuilt), "{what}: {on} {number}");
            id += 1;
        }
    }
}

fn configs() -> [Config; 5] {
    [
        only(GeneralMidi::Level1),
        only(GeneralMidi::Lite),
        only(GeneralMidi::default()),
        own_mode(false),
        config().with_modes(Modes::Own(
            InitializedMode::general_midi_2(),
            PedalsAndModes::Apply,
        )),
    ]
    .map(small)
}

fn check(family: fn(&mut Random) -> Step, name: &str) {
    for config in configs() {
        for seed in 0..STREAMS {
            let mut random = Random(seed);
            let mut history = Receiver::new(Group::MIN, config);
            let mut used = Receiver::new(Group::MIN, config);
            let mut other = Receiver::new(Group::MIN, config);
            let mut id = 0;
            let mut play = |receiver: &mut Receiver<u32>, step: &Step| {
                id += 1;
                apply(receiver, step, id);
            };
            for _ in 0..40 {
                let step = among(family, &mut random);
                play(&mut used, &step);
                play(&mut other, &step);
            }
            let mut steps: Vec<Step> = (0..random.below(60))
                .map(|_| among(family, &mut random))
                .collect();
            for step in &steps {
                play(&mut history, step);
            }
            let mut rebuilt = rebuild(used, &history);
            let mut jumped = jump(other, &history, 1_000);
            // What a chase cannot take back stays, as `a_paced_chase_takes_a_receiver_back`
            // says of key values.
            assert_eq!(
                acting(&history, false),
                acting(&jumped, false),
                "{name} {seed}, {:?}, jumped",
                config.modes
            );
            for _ in 0..random.below(30) {
                let step = among(family, &mut random);
                play(&mut history, &step);
                play(&mut rebuilt, &step);
                play(&mut jumped, &step);
                steps.push(step);
            }
            assert_eq!(
                acting(&history, false),
                acting(&jumped, false),
                "{name} {seed}, {:?}, read on after a jump",
                config.modes
            );
            let what = format!("{name} {seed}, {:?}", config.modes);
            let lifted = steps.iter().any(resets_controllers);
            assert_alike(&mut history, &mut rebuilt, lifted, id + 1, &what);
        }
    }
}

fn resets_controllers(step: &Step) -> bool {
    matches!(step, Step::Voice(_, ChannelVoice::ControlChange { controller, .. })
        if *controller == ControllerNumber::RESET_ALL_CONTROLLERS)
}

/// The one difference a rebuilt device has.
#[test]
fn a_rebuilt_record_says_more_after_reset_all_controllers_and_a_new_role() {
    let config = small(only(GeneralMidi::default()));
    let mut history = Receiver::new(Group::MIN, config);
    apply(&mut history, &Step::Voice(10, control_change(121, 0)), 1);
    let mut rebuilt = rebuild(Receiver::new(Group::MIN, config), &history);
    let drums = Step::Voice(10, program_change(0, Some(PERCUSSION_BANK)));
    apply(&mut history, &drums, 2);
    apply(&mut rebuilt, &drums, 2);
    assert_ne!(
        chase(&history),
        chase(&rebuilt),
        "the difference is gone: take its allowance out"
    );
    assert_alike(&mut history, &mut rebuilt, true, 3, "pinned");
}

#[test]
fn a_rebuilt_device_reads_on_from_roles_and_programs() {
    check(roles_and_programs, "roles");
}

#[test]
fn a_rebuilt_device_reads_on_from_key_values() {
    check(key_values, "keys");
}

#[test]
fn a_rebuilt_device_reads_on_from_effects() {
    check(effects, "effects");
}

#[test]
fn a_rebuilt_device_reads_on_from_gm_system_messages() {
    check(system, "system");
}

#[test]
fn a_rebuilt_device_reads_on_from_mip() {
    check(mip, "mip");
}

#[test]
fn a_rebuilt_device_reads_on_from_what_a_drum_channel_ignores() {
    check(ignored, "ignored");
}

/// Selects a SoundFont generator by NRPN (SoundFont 2.04 section 9.6) and gives it `lsb`.
fn generator(lsb: u8) -> [(u8, u8); 4] {
    [
        (99, soundfont_nrpn::BANK.get()),
        (98, 8),
        (6, 64),
        (38, lsb),
    ]
}

/// A Data Entry MSB by itself takes the Data Entry LSB that was read last: a SoundFont
/// generator's (section 9.6.3), or one that came before any MSB of a parameter. So a device
/// brought by a MIDI 1.0 chase to where another is reads the next CC 6 as that one does, whatever
/// LSB it had read itself.
#[test]
fn a_midi1_chase_leaves_the_data_entry_lsb_the_next_msb_takes() {
    // A parameter with no value yet, whose LSB waits for its MSB.
    let early = [(99, 1), (98, 2), (38, 90)];
    let other = generator(99);
    let cases: [(&str, Vec<(u8, u8)>, &[(u8, u8)]); 4] = [
        ("a generator", generator(33).into(), &[]),
        (
            "a generator, the target another LSB",
            generator(33).into(),
            &other,
        ),
        (
            "a generator at 0, the target another LSB",
            generator(0).into(),
            &other,
        ),
        ("an early LSB", early.into(), &[]),
    ];
    let config = config().with_nrpn();
    let change = |controller, value| {
        let controller = ControllerNumber::new(controller).unwrap();
        let value = u7(value);
        Midi1::ControlChange { controller, value }
    };
    // What a Data Entry changes: a generator, and the parameters.
    let entered = |receiver: &Receiver<u32>| {
        let voice = receiver.universal_receiver().channel_voice_receiver();
        let settings = voice.channel(channel(0));
        let decay = Generator::new(8).unwrap();
        let parameters: Vec<_> = voice.parameters(channel(0)).collect();
        (settings.generator_offset(decay), parameters)
    };
    for (what, source_read, target_read) in cases {
        let mut source = Receiver::new(Group::MIN, config);
        for &(controller, value) in &source_read {
            told_midi1(&mut source, 0, change(controller, value));
        }
        let mut target = Receiver::new(Group::MIN, config);
        for &(controller, value) in target_read {
            told_midi1(&mut target, 0, change(controller, value));
        }
        let mut told = target.checkpoint();
        let packets = paced(&source, &mut told, Protocol::Midi1, false);
        feed(&mut target, &packets, true);
        assert_eq!(acting(&target, false), acting(&source, false), "{what}");
        for receiver in [&mut source, &mut target] {
            told_midi1(receiver, 0, change(6, 70));
        }
        assert_eq!(entered(&target), entered(&source), "{what}, then CC 6");
    }
}
