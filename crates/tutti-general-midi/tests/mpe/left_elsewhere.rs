//! A chase to an instrument another song left: it ends up where playing the song on it would.

use tutti_general_midi::mpe::{ChaseCursor, Checkpoint, Receiver};
use tutti_general_midi::receiver::Config;
use tutti_general_midi::slot_path;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{Nrpn, Rpn};
use tutti_midi1::{U7, U14};
use tutti_midi1::{channel_voice, system};
use tutti_mpe::Zones;
use tutti_mpe::zone::{Configuration, Kind as ZoneKind, MemberCount};
use tutti_ump::midi2::{
    Bank, ChannelVoice, ControlValue, PerNoteManagement, RegisteredPerNoteController,
};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;
use tutti_ump::{Group, Message, Ump, sysex7};
use tutti_universal_sysex::controller_destination_setting::{self as setting, ControlSource};
use tutti_universal_sysex::device_control::global_parameter_control::{
    self, Parameter, ParameterIdWidth, SlotPath, ValueWidth,
};
use tutti_universal_sysex::key_based_instrument_control as key_based;
use tutti_universal_sysex::scalable_polyphony::{ChannelMip, MipTable, MipValue};
use tutti_universal_sysex::tuning::{
    FrequencyData, KeyChange, KeyChanges, NonRealTime, Offsets, ScaleOctave,
    SingleNoteTuningChangeBank,
};
use tutti_universal_sysex::universal::Reader;
use tutti_universal_sysex::{
    Addressed, DeviceId, Recipient, Universal, device_control, dls, gm, universal,
};

use crate::support::*;

pub(crate) struct Random(pub(crate) u64);

impl Random {
    pub(crate) fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }
}

/// The packets of one thing a song does, which a later song does not split.
pub(crate) type Step = Vec<Ump>;

pub(crate) fn midi1(on: u8, message: channel_voice::Message) -> Ump {
    Message::midi1(channel(on), message).into()
}

fn midi2(on: u8, message: ChannelVoice) -> Ump {
    let address = tutti_ump::Address {
        group: Group::MIN,
        channel: channel(on),
    };
    Message::Midi2ChannelVoice(address, message).into()
}

pub(crate) fn cc(on: u8, controller: u8, value: u8) -> Ump {
    midi1(on, control_change(controller, value))
}

pub(crate) fn sysex(message: Universal) -> Step {
    let addressed = Addressed {
        device_id: Recipient::AllCall,
        message,
    };
    let payload = addressed.payload();
    let payload = sysex7::Payload::from(payload.as_slice());
    sysex7::Packets::from_payload(Group::MIN, payload).collect()
}

fn real_time(message: universal::RealTime) -> Step {
    sysex(Universal::RealTime(message))
}

pub(crate) fn non_real_time(message: universal::NonRealTime) -> Step {
    sysex(Universal::NonRealTime(message))
}

fn parameters(slot: SlotPath, id: u8, value: u8) -> Step {
    let width = ParameterIdWidth::new(1).unwrap();
    let message = global_parameter_control::Message::new(slot, width, ValueWidth::new(1).unwrap())
        .with_parameter(Parameter {
            id: tutti_midi1::data_types::U28::new(id.into()).unwrap(),
            value: tutti_midi1::data_types::U28::new(value.into()).unwrap(),
        })
        .unwrap();
    real_time(universal::RealTime::DeviceControl(
        device_control::Message::GlobalParameterControl(message),
    ))
}

fn step(random: &mut Random) -> Step {
    let on = random.pick(&[0, 1, 2, 9, 15]);
    let value = random.pick(&[0, 1, 0x40, 0x7F, 5, 100]);
    let note = key(random.pick(&[60, 61]));
    let word = ControlValue::new(random.pick(&[0, 0x8000_0000, u32::MAX, 0x1234_5678]));
    match random.below(34) {
        0 => vec![cc(
            on,
            random.pick(&[1, 2, 4, 5, 7, 10, 11, 70, 71, 74, 84, 91, 93]),
            value,
        )],
        1 => vec![cc(on, random.pick(&[64, 65, 66, 67, 68, 69]), value)],
        2 => vec![
            cc(on, 0, random.pick(&[0, 5, 0x78, 0x79])),
            cc(on, 32, random.pick(&[0, 1])),
        ],
        3 => vec![midi1(on, channel_voice::Message::ProgramChange(u7(value)))],
        4 => vec![midi1(on, bend(random.pick(&[0, 0x2000, 0x3FFF])))],
        5 => vec![midi1(on, pressure(value))],
        6 => {
            let rpn = random.pick(&[0, 1, 2, 3, 4, 5]);
            vec![
                cc(on, 101, 0),
                cc(on, 100, rpn),
                cc(on, 6, value),
                cc(on, 38, random.pick(&[0, 0x7F])),
            ]
        }
        7 => {
            let manager = random.pick(&[0, 15]);
            let members = random.pick(&[0, 0, 3, 15]);
            vec![
                cc(manager, 101, 0),
                cc(manager, 100, 6),
                cc(manager, 6, members),
            ]
        }
        8 => vec![cc(on, 101, 127), cc(on, 100, 127)],
        9 => vec![cc(on, 121, 0)],
        10 => vec![cc(
            on,
            random.pick(&[122, 124, 125, 126, 127]),
            random.pick(&[0, 1]),
        )],
        11 => vec![midi1(
            on,
            channel_voice::Message::PolyphonicKeyPressure {
                note,
                pressure: u7(value),
            },
        )],
        12 => vec![midi2(
            on,
            ChannelVoice::RegisteredPerNoteController {
                note,
                controller: MaybeReserved::Value(random.pick(&[
                    RegisteredPerNoteController::Volume,
                    RegisteredPerNoteController::Pan,
                    RegisteredPerNoteController::Pitch7_25,
                ])),
                value: word,
            },
        )],
        13 => vec![midi2(
            on,
            ChannelVoice::PerNotePitchBend {
                note,
                value: tutti_ump::midi2::BendValue::new(word.get()),
            },
        )],
        14 => vec![midi2(
            on,
            random
                .pick(&[PerNoteManagement::Reset, PerNoteManagement::DetachAndReset])
                .voice(note),
        )],
        15 => vec![midi2(
            on,
            ChannelVoice::RegisteredController {
                controller: random.pick(&[
                    Rpn::PITCH_BEND_SENSITIVITY,
                    Rpn::CHANNEL_FINE_TUNING,
                    Rpn::MODULATION_DEPTH_RANGE,
                    Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
                ]),
                value: word,
            },
        )],
        16 => vec![midi2(
            on,
            ChannelVoice::AssignableController {
                controller: Nrpn::new(u7(1), u7(random.pick(&[2, 3]))),
                value: word,
            },
        )],
        17 => vec![midi2(
            on,
            ChannelVoice::ProgramChange {
                program: u7(value),
                bank: random.pick(&[
                    None,
                    Some(Bank {
                        msb: u7(0x79),
                        lsb: u7(1),
                    }),
                ]),
            },
        )],
        18 => non_real_time(universal::NonRealTime::GeneralMidi(random.pick(&[
            gm::Mode::SystemOn,
            gm::Mode::Level2SystemOn,
            gm::Mode::SystemOff,
        ]))),
        19 => vec![
            Message::System(
                Group::MIN,
                system::Message::RealTime(system::RealTime::Reset),
            )
            .into(),
        ],
        20 => real_time(universal::RealTime::DeviceControl(random.pick(&[
            device_control::Message::MasterVolume(U14::MAX),
            device_control::Message::MasterVolume(U14::MIN),
            device_control::Message::MasterBalance(U14::CENTER),
            device_control::Message::MasterBalance(U14::MIN),
            device_control::Message::MasterFineTuning(U14::CENTER),
            device_control::Message::MasterFineTuning(U14::MAX),
            device_control::Message::MasterCoarseTuning(u7(0x40)),
            device_control::Message::MasterCoarseTuning(u7(0x42)),
        ]))),
        21 => non_real_time(universal::NonRealTime::Dls(random.pick(&[
            dls::Message::On,
            dls::Message::Off,
            dls::Message::VoiceAllocationOn,
            dls::Message::VoiceAllocationOff,
        ]))),
        22 => parameters(slot_path::reverb(), 0, random.pick(&[4, 2, 8])),
        23 => parameters(slot_path::reverb(), 1, random.pick(&[64, 10])),
        24 => parameters(
            slot_path::chorus(),
            random.pick(&[0, 1, 2, 3, 4]),
            random.pick(&[2, 3, 0, 19]),
        ),
        25 => {
            let mut offsets = Offsets::<U7>::ZERO;
            offsets.0 = [u7(0x40); 12];
            offsets.0[0] = u7(random.pick(&[0x40, 0x60]));
            non_real_time(universal::NonRealTime::MidiTuningStandard(
                NonRealTime::ScaleOctaveTuning1Byte(ScaleOctave {
                    channels: core::iter::once(channel(on)).collect(),
                    offsets,
                }),
            ))
        }
        26 => {
            let mut changes = KeyChanges::new();
            let to = key(random.pick(&[64, 67]));
            let change = KeyChange {
                key: key(64),
                frequency: FrequencyData::equal_tempered(to),
            };
            changes.push_within_capacity(change).unwrap();
            non_real_time(universal::NonRealTime::MidiTuningStandard(
                NonRealTime::SingleNoteTuningChangeWithBank(SingleNoteTuningChangeBank {
                    bank: U7::MIN,
                    program: u7(random.pick(&[0, 1])),
                    changes,
                }),
            ))
        }
        27 => vec![
            cc(on, 101, 0),
            cc(on, 100, random.pick(&[3, 4])),
            cc(on, 6, random.pick(&[0, 1])),
        ],
        28 => {
            let source = random.pick(&[
                ControlSource::ChannelPressure,
                ControlSource::PolyKeyPressure,
                ControlSource::ControlChange(setting::ControllerNumber::new(16).unwrap()),
            ]);
            let message = setting::Message::new(source, channel(on));
            let message = if random.below(2) == 0 {
                message
            } else {
                message
                    .with_destination(setting::Destination {
                        parameter: MaybeReserved::Value(setting::ControlledParameter::Pitch),
                        range: u7(random.pick(&[0x40, 0x46])),
                    })
                    .unwrap()
            };
            real_time(universal::RealTime::ControllerDestinationSetting(message))
        }
        29 => vec![cc(on, 16, value)],
        30 => {
            let control = key_based::Control {
                controller: key_based::ControllerNumber::new(random.pick(&[7, 10])).unwrap(),
                value: u7(value),
            };
            let message = key_based::Message::new(channel(on), note)
                .with_control(control)
                .unwrap();
            real_time(universal::RealTime::KeyBasedInstrumentControl(message))
        }
        31 => {
            let pair = ChannelMip {
                channel: channel(on),
                polyphony: MipValue::new(random.pick(&[1, 4])).unwrap(),
            };
            real_time(universal::RealTime::ScalablePolyphony(
                MipTable::new().with_pair(pair).unwrap(),
            ))
        }
        32 => vec![
            cc(on, 99, 1),
            cc(on, 98, random.pick(&[2, 3])),
            cc(on, 6, value),
            cc(on, 38, 0),
        ],
        _ => vec![midi2(
            on,
            ChannelVoice::control_change(
                ControllerNumber::new(random.pick(&[1, 7, 11, 64, 74])).unwrap(),
                word,
            ),
        )],
    }
}

pub(crate) fn song(random: &mut Random, longest: u64) -> Vec<Step> {
    (0..random.below(longest)).map(|_| step(random)).collect()
}

/// What a step is, as far as the comparison cares.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Midi1,
    Midi2,
    /// A General MIDI System On or Off, or a System Reset.
    Device,
    Dls,
    Zone,
    Bank,
    Other,
}

fn kind(step: &Step) -> Kind {
    let first = step[0].decode();
    let mode = |packet: &Ump| {
        let text = format!("{:?}", packet.decode());
        text.contains("bytes: [U7(126), U7(127), U7(9),")
    };
    let dls = |packet: &Ump| {
        let text = format!("{:?}", packet.decode());
        text.contains("bytes: [U7(126), U7(127), U7(10),")
    };
    match first {
        Ok(Message::Midi1ChannelVoice(_, message)) => match message {
            channel_voice::Message::ControlChange { controller, .. } if controller.get() == 0 => {
                Kind::Bank
            }
            _ if step.len() == 3
                && format!("{:?}", step[1].decode()).contains("(100), value: U7(6)") =>
            {
                Kind::Zone
            }
            _ => Kind::Midi1,
        },
        Ok(Message::Midi2ChannelVoice(..)) => Kind::Midi2,
        Ok(Message::System(..)) => Kind::Device,
        _ if mode(&step[0]) => Kind::Device,
        _ if dls(&step[0]) => Kind::Dls,
        _ => Kind::Other,
    }
}

/// Leaves out what the two instruments would differ by whatever a chase sent: what the song
/// never said but reads by (a mode, a zone, DLS), what the protocol cannot carry, and what the
/// device has no message for.
pub(crate) fn make_answerable(
    random: &mut Random,
    round: usize,
    protocol: Protocol,
    lists: &mut [Vec<Step>; 3],
) {
    let [before, song, after] = lists;
    match protocol {
        Protocol::Midi1 => {
            song.retain(|step| kind(step) != Kind::Midi2);
            after.retain(|step| kind(step) != Kind::Midi2);
        }
        _ => {
            song.retain(|step| kind(step) != Kind::Bank);
            after.retain(|step| !matches!(kind(step), Kind::Midi1 | Kind::Bank | Kind::Zone));
        }
    }
    let system_reset = |step: &Step| matches!(step[0].decode(), Ok(Message::System(..)));
    let system_off = |step: &Step| {
        format!("{:?}", step[0].decode()).contains("bytes: [U7(126), U7(127), U7(9), U7(2)")
    };
    match round % 3 {
        // A device without General MIDI has no message that does what a System Reset does.
        1 => song.retain(|step| !system_reset(step)),
        // An exclusively General MIDI device ignores a System Off.
        2 => song.retain(|step| !system_off(step)),
        _ => {}
    }
    if !song.iter().any(|step| kind(step) == Kind::Device) {
        before.retain(|step| kind(step) != Kind::Device);
    }
    if !song.iter().any(dls_mode) {
        before.retain(|step| kind(step) != Kind::Dls);
    }
    // A channel's role that only the other song chose.
    before.retain(|step| {
        let text = format!("{:?}", step[0].decode());
        !(text.contains("MidiChannel(9)")
            && (kind(step) == Kind::Bank || text.contains("bank: Some")))
    });
    if protocol != Protocol::Midi1 {
        // A bank that waits is MIDI 1.0's.
        before.retain(|step| kind(step) != Kind::Bank);
    }
    if before.iter().any(|step| kind(step) == Kind::Zone) {
        if random.below(2) == 0 {
            before.retain(|step| kind(step) != Kind::Zone);
        } else {
            for (at, off) in no_zones().into_iter().enumerate() {
                song.insert(at, off);
            }
        }
    }
}

/// Voice Allocation says nothing to a device that is not in DLS mode, so only DLS On and Off
/// count as said.
fn dls_mode(step: &Step) -> bool {
    let text = format!("{:?}", step[0].decode());
    text.contains("bytes: [U7(126), U7(127), U7(10), U7(1),")
        || text.contains("bytes: [U7(126), U7(127), U7(10), U7(2),")
}

/// Both zones turned off.
fn no_zones() -> [Step; 2] {
    [0, 15].map(|manager| vec![cc(manager, 101, 0), cc(manager, 100, 6), cc(manager, 6, 0)])
}

/// Whether the song still says all that the other song chose and the chase could not undo, as
/// [`make_answerable`] left it.
fn answerable(lists: &[Vec<Step>; 3]) -> bool {
    let [before, song, _] = lists;
    let has = |list: &[Step], of| list.iter().any(|step| kind(step) == of);
    (!has(before, Kind::Device) || has(song, Kind::Device))
        && (!has(before, Kind::Dls) || song.iter().any(dls_mode))
        && (!has(before, Kind::Zone) || song.starts_with(&no_zones()))
}

#[derive(Clone)]
pub(crate) struct Instrument {
    pub(crate) receiver: Receiver<u32>,
    reader: Reader,
}

impl Instrument {
    pub(crate) fn new(config: Config) -> Self {
        Self {
            receiver: Receiver::new(Group::MIN, config),
            reader: Reader::new(Group::MIN, DeviceId::DEFAULT),
        }
    }

    pub(crate) fn play<'a>(&mut self, packets: impl IntoIterator<Item = &'a Ump>) {
        for &packet in packets {
            let _ = self
                .receiver
                .receive_ump(&mut self.reader, packet, 1, |_| None);
        }
    }

    /// What the instrument is set to, one line a value.
    pub(crate) fn state(&self, protocol: Protocol) -> Vec<String> {
        let mut state = Vec::new();
        let general_midi = self.receiver.general_midi();
        let universal = general_midi.universal_receiver();
        let voice = universal.channel_voice_receiver();
        let store = universal.tuning();
        let mut say = |what: String| state.push(what);
        say(format!("status {:?}", general_midi.status()));
        say(format!("reverb {:?}", general_midi.reverb()));
        say(format!("chorus {:?}", general_midi.chorus()));
        say(format!("zones {:?}", self.receiver.layout()));
        say(format!("master {:?}", universal.master()));
        say(format!("dls {:?}", universal.dls()));
        for program in 0..2 {
            let table = store.table(U7::MIN, u7(program));
            say(format!(
                "tuning {program} {:?}",
                table.map(|table| table.get(key(64)))
            ));
        }
        for number in 0..16 {
            let on = channel(number);
            let settings = voice.channel(on);
            for controller in 0..120 {
                let controller = ControllerNumber::new(controller).unwrap();
                let value = settings.controller(controller).get();
                say(format!("{number} cc {} {value}", controller.get()));
            }
            say(format!("{number} muted {}", universal.is_muted(on)));
            say(format!(
                "{number} mode {:?}",
                voice.channel_notes().mode_settings(on)
            ));
            say(format!("{number} bend {:?}", settings.pitch_bend_value()));
            say(format!("{number} pressure {:?}", settings.pressure_value()));
            let program = settings.program();
            say(format!(
                "{number} program {:?}",
                program.map(|p| (p.number, p.bank))
            ));
            say(format!("{number} role {:?}", general_midi.role(on)));
            say(format!(
                "{number} range {:?}",
                settings.pitch_bend_sensitivity()
            ));
            say(format!(
                "{number} note range {:?}",
                settings.per_note_pitch_bend_sensitivity()
            ));
            say(format!("{number} tuning {:?}", settings.channel_tuning()));
            say(format!(
                "{number} depth {:?}",
                settings.modulation_depth_range()
            ));
            say(format!(
                "{number} selects {} {}",
                settings.tuning_bank().get(),
                settings.tuning_program().get()
            ));
            say(format!("{number} local {}", settings.local_control()));
            // A MIDI 2.0 target is sent numbers and selects nothing.
            if protocol == Protocol::Midi1 {
                say(format!(
                    "{number} selected {:?}",
                    voice.selected_registered(on)
                ));
            }
            for nrpn in [2, 3] {
                let nrpn = Nrpn::new(u7(1), u7(nrpn));
                say(format!("{number} nrpn {:?}", settings.assignable(nrpn)));
            }
            say(format!(
                "{number} octave {:?}",
                store.scale_octave_offset(on, key(60))
            ));
            say(format!(
                "{number} equal {}",
                universal.equal_tempered().contains(on)
            ));
            say(format!(
                "{number} sounds {:?}",
                universal.key_tuning(on, key(64))
            ));
            say(format!(
                "{number} routes {:?}",
                universal.controller_destinations(on)
            ));
            for note in [60, 61] {
                let values: Vec<_> = voice.per_note_values(on, key(note)).collect();
                say(format!("{number} note {note} {values:?}"));
                let controls: Vec<_> = universal.key_values(on, key(note)).collect();
                say(format!("{number} key {note} {controls:?}"));
            }
        }
        state
    }
}

/// The song, the one before it and what comes after the jump where the two differ.
fn disagreement(
    config: Config,
    protocol: Protocol,
    before: &[Step],
    song: &[Step],
    after: &[Step],
) -> Option<String> {
    let mut source = Instrument::new(config);
    source.play(song.iter().flatten());
    let mut jumped = Instrument::new(config);
    jumped.play(before.iter().flatten());
    let mut record = <Checkpoint>::for_unknown_instrument(config);
    let mut chase = Vec::new();
    let mut cursor = ChaseCursor::new(protocol);
    let _ = source
        .receiver
        .chase_paced(&mut record, &mut cursor, |packet| {
            chase.push(packet);
            core::ops::ControlFlow::Continue(())
        })
        .unwrap();
    jumped.play(&chase);
    let mut played = Instrument::new(config);
    played.play(before.iter().flatten());
    played.play(song.iter().flatten());
    let apart = Apart::new(song);
    let differ = |jumped: &Instrument, played: &Instrument, when: &str| {
        apart.differ(protocol, jumped, played, when)
    };
    if let Some(found) = differ(&jumped, &played, "after the jump") {
        return Some(found);
    }
    let probes = (0..16).map(|on| match protocol {
        Protocol::Midi1 => vec![midi1(on, channel_voice::Message::ProgramChange(u7(9)))],
        _ => vec![midi2(
            on,
            ChannelVoice::ProgramChange {
                program: u7(9),
                bank: None,
            },
        )],
    });
    for (at, step) in after.iter().cloned().chain(probes).enumerate() {
        jumped.play(&step);
        played.play(&step);
        if let Some(found) = differ(&jumped, &played, &format!("after next message {at}")) {
            return Some(found);
        }
    }
    None
}

/// Whether channel `on` of `instrument` starts on bank 0/0.
pub(crate) fn starts_on_bank_0(instrument: &Instrument, on: u8) -> bool {
    let universal = instrument.receiver.general_midi().universal_receiver();
    let start = universal.channel_voice_receiver().start(channel(on));
    let bank = start.program().and_then(|program| program.bank);
    bank.is_none_or(|bank| bank.msb.get() == 0 && bank.lsb.get() == 0)
}

/// Where a target may stand apart from an instrument that played `song`.
pub(crate) struct Apart {
    /// Whether a System Reset, a tuning selected and an MPE Configuration Message that clears
    /// the selection are in the song.
    selection_cleared: bool,
    /// Whether a Program Change follows a Key-Based Instrument Control in the song.
    key_before_program: bool,
    /// The channels the song selects a parameter on.
    pub(crate) selects_on: [bool; 16],
}

impl Apart {
    pub(crate) fn new(song: &[Step]) -> Self {
        let reset = |step: &Step| format!("{:?}", step[0].decode()).contains("RealTime(Reset)");
        let was_reset = song.iter().any(reset);
        let any = |text: &str| {
            song.iter()
                .any(|step| step.iter().any(|packet| short(packet).contains(text)))
        };
        let selects =
            any("controller: (100), value: U7(3)") || any("controller: (100), value: U7(4)");
        let selection_cleared = was_reset && selects && any("controller: (100), value: U7(6)");
        let key_based = |step: &Step| short(&step[0]).contains("U7(127), U7(10), U7(1),");
        let first_key = song.iter().position(key_based).unwrap_or(song.len());
        let key_before_program = song[first_key..]
            .iter()
            .any(|step| short(&step[0]).contains("ProgramChange"));
        let selects_on = core::array::from_fn(|on| {
            song.iter().flatten().any(|packet| {
                let text = short(packet);
                let selector = [98, 99, 100, 101]
                    .iter()
                    .any(|number| text.contains(&format!("controller: ({number}),")));
                selector && text.contains(&format!("ch({on}) "))
            })
        });
        Self {
            selection_cleared,
            key_before_program,
            selects_on,
        }
    }

    // Five things stay apart, none made by the put-backs:
    // - Which channels are marked as in equal temperament, where no key sounds different for it
    //   (the `sounds` line).
    // - A System Reset, a tuning selected, and an MPE Configuration Message that clears the
    //   selection leave the channel playing program 0 of the other song's tunings in the song,
    //   and in equal temperament after the System On that stands for the System Reset.
    // - A key's controller given before a Program Change does not reach the target.
    // - A parameter another song left selected on a channel the song selects none on: a chase
    //   that writes a parameter there ends with none selected.
    // - A program played on the bank a channel starts on, written out: a chase that sends a
    //   program again names the bank.
    fn differ(
        &self,
        protocol: Protocol,
        jumped: &Instrument,
        played: &Instrument,
        when: &str,
    ) -> Option<String> {
        let stays_apart = |wants: &str, has: &str| {
            let let_go = |of: &str| {
                let number = of.split_once(" selected ")?.0.parse::<u8>().ok()?;
                has.ends_with(" selected None")
                    .then(|| !self.selects_on[usize::from(number)])
            };
            let_go(wants) == Some(true)
                // Only where 0/0 is the bank the channel starts on.
                || wants.split_once(" program ").is_some_and(|(number, _)| {
                    let number = number.parse::<u8>().ok();
                    number.is_some_and(|number| starts_on_bank_0(played, number))
                        && has.replace("Some(Bank { msb: U7(0), lsb: U7(0) })", "None") == wants
                })
                || wants.contains(" equal ")
                || self.selection_cleared && wants.contains(" sounds ")
                || self.key_before_program && wants.contains(" key ")
        };
        let (has, wants) = (jumped.state(protocol), played.state(protocol));
        let lines: Vec<_> = wants
            .iter()
            .zip(&has)
            .filter(|(wants, has)| wants != has && !stays_apart(wants, has))
            .map(|(wants, has)| format!("played: {wants}\n jumped: {has}"))
            .take(6)
            .collect();
        (!lines.is_empty()).then(|| format!("{when}\n {}", lines.join("\n ")))
    }
}

/// A player that keeps one record of its instrument and jumps about its song.
struct Player {
    source: Instrument,
    record: Checkpoint,
    reader: Reader,
    target: Instrument,
    protocol: Protocol,
}

impl Player {
    /// The instrument has played `before`, and the song has not begun.
    fn new(config: Config, protocol: Protocol, before: &[Step]) -> Self {
        let mut target = Instrument::new(config);
        target.play(before.iter().flatten());
        Self {
            source: Instrument::new(config),
            record: Checkpoint::for_unknown_instrument(config),
            reader: Reader::new(Group::MIN, DeviceId::DEFAULT),
            target,
            protocol,
        }
    }

    /// Reads `steps` of the song without sending them.
    fn read(&mut self, steps: &[Step]) {
        self.source.play(steps.iter().flatten());
    }

    /// Plays `steps` of the song: they are read and sent.
    fn play(&mut self, steps: &[Step]) {
        for &packet in steps.iter().flatten() {
            self.source.play([&packet]);
            self.target.play([&packet]);
            self.record.record_sent_ump(&mut self.reader, packet);
        }
    }

    /// Brings the instrument to where the song is, and returns what it sent.
    fn chase(&mut self) -> Vec<Ump> {
        let mut chase = Vec::new();
        let mut cursor = ChaseCursor::new(self.protocol);
        let _ = self
            .source
            .receiver
            .chase_paced(&mut self.record, &mut cursor, |packet| {
                chase.push(packet);
                core::ops::ControlFlow::Continue(())
            })
            .unwrap();
        self.target.play(&chase);
        chase
    }
}

pub(crate) fn short(packet: &Ump) -> String {
    format!("{:?}", packet.decode())
        .replace("Address { group: Group(0), channel: MidiChannel", "(ch")
        .replace("ControllerNumber", "")
        .replace("ControlValue", "")
        .replace("Midi1ChannelVoice", "m1")
        .replace("Midi2ChannelVoice", "m2")
}

/// Takes steps out of the three lists for as long as the two still differ.
fn shortest(config: Config, protocol: Protocol, lists: &mut [Vec<Step>; 3]) {
    loop {
        let mut shorter = false;
        for list in 0..3 {
            let mut at = 0;
            while at < lists[list].len() {
                let taken = lists[list].remove(at);
                if answerable(lists)
                    && disagreement(config, protocol, &lists[0], &lists[1], &lists[2]).is_some()
                {
                    shorter = true;
                } else {
                    lists[list].insert(at, taken);
                    at += 1;
                }
            }
        }
        if !shorter {
            break;
        }
    }
}

#[test]
fn a_chase_to_an_instrument_left_by_another_song_leaves_it_as_the_song_would() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut found = std::collections::BTreeMap::new();
    for round in 0..3_000 {
        let config = [routing_config(), config(), general_midi()][round % 3];
        let protocol = [Protocol::Midi1, Protocol::Midi2][random.below(2) as usize];
        let mut lists = [
            song(&mut random, 40),
            song(&mut random, 12),
            song(&mut random, 6),
        ];
        make_answerable(&mut random, round, protocol, &mut lists);
        if disagreement(config, protocol, &lists[0], &lists[1], &lists[2]).is_some() {
            shortest(config, protocol, &mut lists);
            let text = disagreement(config, protocol, &lists[0], &lists[1], &lists[2]).unwrap();
            let shown: Vec<Vec<String>> = lists[1..]
                .iter()
                .chain(&lists[..1])
                .map(|list| list.iter().map(|s| s.iter().map(short).collect()).collect())
                .collect();
            let key = format!(
                "config {} {protocol:?}: song/after/before {shown:#?}\n{text}",
                round % 3
            );
            let kind = lists[1].iter().flatten().map(short).collect::<String>();
            let _ = kind;
            let line = text.lines().nth(1).unwrap_or_default();
            let category: String = line
                .split_whitespace()
                .skip(1)
                .filter(|word| word.parse::<u32>().is_err())
                .take(1)
                .collect();
            found.entry(category).or_insert(key);
            if found.len() >= 60 {
                break;
            }
        }
    }
    assert!(
        found.is_empty(),
        "{}",
        found.values().cloned().collect::<Vec<_>>().join("\n\n")
    );
}

/// A new instrument's chase does not change with what an unknown one is sent: the digest is of
/// the packets these songs gave before a chase to an unknown instrument carried any message of
/// its own.
#[test]
fn a_chase_to_a_new_instrument_is_packet_for_packet_what_it_was() {
    let mut random = Random(0x2545_F491_4F6C_DD1D);
    let mut digest = 0xCBF2_9CE4_8422_2325_u64;
    let mut packets = 0_u64;
    for round in 0..3_000 {
        let config = [routing_config(), config(), general_midi()][round % 3];
        let protocol = [Protocol::Midi1, Protocol::Midi2][random.below(2) as usize];
        let mut source = Instrument::new(config);
        let steps = song(&mut random, 40);
        source.play(steps.iter().flatten());
        let mut record = <Checkpoint>::new(config);
        let mut cursor = ChaseCursor::new(protocol);
        let mut add = |packet: Ump| {
            packets += 1;

            for byte in format!("{packet:?}").bytes() {
                digest = (digest ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3);
            }
        };
        let _ = source
            .receiver
            .chase_paced(&mut record, &mut cursor, |packet| {
                add(packet);
                core::ops::ControlFlow::Continue(())
            })
            .unwrap();
        source.receiver.chase(&mut add);
    }
    assert_eq!((packets, digest), (72_913, 9_842_931_480_494_929_809));
}

/// Checks that a jump to `song` leaves an instrument `before` left as playing the song does, at
/// once and after the Program Changes that follow.
#[track_caller]
fn assert_the_jump_is_the_song(config: Config, protocol: Protocol, before: &[Step], song: &[Step]) {
    assert_eq!(disagreement(config, protocol, before, song, &[]), None);
}

pub(crate) const PROTOCOLS: [Protocol; 2] = [Protocol::Midi1, Protocol::Midi2];

pub(crate) fn general(mode: gm::Mode) -> Step {
    non_real_time(universal::NonRealTime::GeneralMidi(mode))
}

fn system_reset() -> Step {
    let reset = system::Message::RealTime(system::RealTime::Reset);
    vec![Message::System(Group::MIN, reset).into()]
}

fn general_midi_messages(packets: &[Ump]) -> usize {
    let is_one = |packet: &&Ump| short(packet).contains("bytes: [U7(126), U7(127), U7(9),");
    packets.iter().filter(is_one).count()
}

/// The record has what the song put back once it was sent it, so nothing is sent again.
#[test]
fn a_second_chase_to_the_same_place_sends_nothing() {
    let songs = [
        vec![system_reset()],
        vec![general(gm::Mode::SystemOn), general(gm::Mode::SystemOff)],
        vec![non_real_time(universal::NonRealTime::Dls(dls::Message::On))],
        vec![vec![cc(0, 121, 0)]],
    ];
    for song in &songs {
        for config in [routing_config(), config(), general_midi()] {
            for protocol in PROTOCOLS {
                let mut player = Player::new(config, protocol, &[]);
                player.read(song);
                let _ = player.chase();
                for _ in 0..2 {
                    assert_eq!(player.chase(), [], "{song:?} {protocol:?}");
                }
            }
        }
    }
}

/// A Reset All Controllers is read by the list of the mode it came in.
#[test]
fn what_put_values_back_is_sent_in_the_order_it_came() {
    let dls = non_real_time(universal::NonRealTime::Dls(dls::Message::On));
    let reset = vec![cc(0, 121, 0)];
    let songs = [[reset.clone(), dls.clone()], [dls, reset]];
    let other = [
        vec![cc(0, 68, 127)],
        vec![cc(0, 71, 10)],
        vec![cc(0, 5, 90)],
    ];
    for song in &songs {
        for config in [routing_config(), config(), general_midi()] {
            for protocol in PROTOCOLS {
                assert_the_jump_is_the_song(config, protocol, &other, song);
            }
        }
    }
}

/// A System Reset passed on as it comes is one the instrument has had.
#[test]
fn a_system_reset_played_live_is_not_sent_again() {
    for config in [routing_config(), config(), general_midi()] {
        for protocol in PROTOCOLS {
            let mut player = Player::new(config, protocol, &[]);
            player.read(&[vec![cc(0, 7, 20)]]);
            let _ = player.chase();
            player.play(&[system_reset()]);
            assert_eq!(general_midi_messages(&player.chase()), 0, "{protocol:?}");
        }
    }
}

#[test]
fn a_second_put_back_is_sent_too() {
    let mcm = |members| vec![cc(0, 101, 0), cc(0, 100, 6), cc(0, 6, members)];
    let on = general(gm::Mode::SystemOn);
    for protocol in PROTOCOLS {
        let mut player = Player::new(general_midi(), protocol, &[]);
        player.read(&[on.clone(), vec![cc(0, 7, 20)]]);
        assert_eq!(general_midi_messages(&player.chase()), 1);
        player.read(core::slice::from_ref(&on));
        assert_eq!(general_midi_messages(&player.chase()), 1, "{protocol:?}");

        let mut player = Player::new(config(), protocol, &[]);
        player.read(&[mcm(7), vec![cc(3, 7, 20)]]);
        let _ = player.chase();
        player.read(&[mcm(0), mcm(7)]);
        let _ = player.chase();
        assert_eq!(
            player.target.state(protocol),
            player.source.state(protocol),
            "{protocol:?}"
        );
    }
}

/// A zone gives a Reset All Controllers on its Manager Channel to the members, so the members
/// are not sent one of their own, which a zone takes as something less.
#[test]
fn a_reset_of_a_zone_is_sent_on_its_manager_channel() {
    let selection = [vec![cc(0, 101, 0), cc(0, 100, 2)]];
    let zone = vec![cc(15, 101, 0), cc(15, 100, 6), cc(15, 6, 15)];
    let reset = vec![cc(15, 121, 0)];
    let mut player = Player::new(config(), Protocol::Midi1, &selection);
    let mut played = Instrument::new(config());
    played.play(selection.iter().flatten());
    for part in [zone, reset] {
        played.play(&part);
        player.read(core::slice::from_ref(&part));
        let _ = player.chase();
    }
    let protocol = Protocol::Midi1;
    assert_eq!(player.target.state(protocol), played.state(protocol));
}

/// A System On, a routing, and a System On again: back to the routing and then to the end, the
/// second System On takes it away.
#[test]
fn a_jump_past_a_put_back_sends_it_after_a_jump_back() {
    let on = general(gm::Mode::SystemOn);
    let message = setting::Message::new(ControlSource::ChannelPressure, channel(0))
        .with_destination(setting::Destination {
            parameter: MaybeReserved::Value(setting::ControlledParameter::Pitch),
            range: u7(0x46),
        })
        .unwrap();
    let route = real_time(universal::RealTime::ControllerDestinationSetting(message));
    for protocol in PROTOCOLS {
        let mut player = Player::new(general_midi(), protocol, &[]);
        player.read(&[on.clone(), route.clone()]);
        let middle = player.source.receiver.clone();
        player.read(core::slice::from_ref(&on));
        let end = player.source.receiver.clone();
        for place in [&end, &middle, &end] {
            player.source.receiver = place.clone();
            let _ = player.chase();
        }
        assert_eq!(
            player.target.state(protocol),
            player.source.state(protocol),
            "{protocol:?}"
        );
    }
}

/// A part of a song: whether it is played, or jumped over, and its steps.
type Part = (bool, Vec<Step>);

/// Where a player that keeps one record, playing some parts and jumping over others, ends up
/// apart from an instrument that played them all.
fn player_apart(
    config: Config,
    protocol: Protocol,
    before: &[Step],
    parts: &[Part],
) -> Option<String> {
    let mut player = Player::new(config, protocol, before);
    let mut played = Instrument::new(config);
    played.play(before.iter().flatten());
    let mut song = Vec::new();
    for (at, (live, part)) in parts.iter().enumerate() {
        played.play(part.iter().flatten());
        song.extend_from_slice(part);
        if *live {
            player.play(part);
        } else {
            player.read(part);
            let _ = player.chase();
        }
        let so_far = [before.to_vec(), song.clone(), Vec::new()];
        if answerable(&so_far) {
            let when = format!("after part {at}");
            let differs = Apart::new(&song).differ(protocol, &player.target, &played, &when);
            if differs.is_some() {
                return differs;
            }
        }
    }
    None
}

/// Takes steps out for as long as the player still ends up apart.
fn shortest_parts(config: Config, protocol: Protocol, before: &mut Vec<Step>, parts: &mut [Part]) {
    let mut shorter = true;
    while shorter {
        shorter = false;
        for list in 0..=parts.len() {
            let mut at = 0;
            loop {
                let steps = match list.checked_sub(1) {
                    Some(part) => &mut parts[part].1,
                    None => &mut *before,
                };
                if at >= steps.len() {
                    break;
                }
                let taken = steps.remove(at);
                if player_apart(config, protocol, before, parts).is_some() {
                    shorter = true;
                } else {
                    let steps = match list.checked_sub(1) {
                        Some(part) => &mut parts[part].1,
                        None => &mut *before,
                    };
                    steps.insert(at, taken);
                    at += 1;
                }
            }
        }
    }
}

/// [`a_chase_to_an_instrument_left_by_another_song_leaves_it_as_the_song_would`] for a player
/// that keeps its record: it chases several times, with parts of the song played between.
#[test]
fn a_record_chased_to_again_and_again_stays_with_the_song() {
    let mut random = Random(0x6A09_E667_F3BC_C909);
    for round in 0..3_000 {
        let config = [routing_config(), config(), general_midi()][round % 3];
        let protocol = PROTOCOLS[random.below(2) as usize];
        let mut lists = [
            song(&mut random, 40),
            song(&mut random, 30),
            song(&mut random, 1),
        ];
        make_answerable(&mut random, round, protocol, &mut lists);
        let [mut before, song, _] = lists;
        let mut parts = Vec::new();
        let (mut at, mut live) = (0, false);
        while at < song.len() {
            let end = (at + 1 + random.below(8) as usize).min(song.len());
            parts.push((live, song[at..end].to_vec()));
            (at, live) = (end, random.below(2) == 0);
        }
        if player_apart(config, protocol, &before, &parts).is_some() {
            shortest_parts(config, protocol, &mut before, &mut parts);
            let text = player_apart(config, protocol, &before, &parts).unwrap();
            let shown = |steps: &[Step]| {
                let steps = steps.iter();
                let steps: Vec<Vec<String>> =
                    steps.map(|s| s.iter().map(short).collect()).collect();
                steps
            };
            let parts: Vec<_> = parts.iter().map(|(live, p)| (*live, shown(p))).collect();
            panic!(
                "round {round}, config {}, {protocol:?}: before {:#?}\nparts {parts:#?}\n{text}",
                round % 3,
                shown(&before)
            );
        }
    }
}

#[test]
fn a_bank_that_waits_at_its_default_is_written() {
    let other = [vec![cc(0, 0, 5)]];
    let bank = [vec![cc(0, 0, 0), cc(0, 32, 0)]];
    let program = vec![midi1(0, channel_voice::Message::ProgramChange(u7(3)))];
    let after_a_program = [vec![cc(0, 0, 0), cc(0, 32, 0)], program, vec![cc(0, 0, 0)]];
    assert_the_jump_is_the_song(config(), Protocol::Midi1, &other, &bank);
    assert_the_jump_is_the_song(config(), Protocol::Midi1, &other, &after_a_program);
}

#[test]
fn a_zone_the_song_turned_off_is_turned_off() {
    let mcm = |members| [vec![cc(0, 101, 0), cc(0, 100, 6), cc(0, 6, members)]];
    for protocol in PROTOCOLS {
        assert_the_jump_is_the_song(config(), protocol, &mcm(15), &mcm(0));
    }
}

/// A narrower zone, or none, after a wide one: the channels the wide one had were put back.
#[test]
fn the_channels_of_a_wider_zone_before_are_put_back() {
    let mcm = |on, members| vec![cc(on, 101, 0), cc(on, 100, 6), cc(on, 6, members)];
    let other = [vec![cc(5, 7, 20), cc(12, 10, 0)]];
    let songs = [
        vec![mcm(0, 15), mcm(0, 3)],
        vec![mcm(0, 15), mcm(0, 0)],
        vec![mcm(15, 15), mcm(0, 3)],
        vec![mcm(0, 15), mcm(15, 7), mcm(0, 2)],
    ];
    for song in &songs {
        for protocol in PROTOCOLS {
            assert_the_jump_is_the_song(config(), protocol, &other, song);
        }
    }
}

/// A reset no message asked for says nothing, so a player that reads anew has nothing to send
/// of what it read before.
#[test]
fn a_receiver_that_was_reset_chases_as_a_new_one() {
    let lower = Configuration::new(ZoneKind::Lower, MemberCount::new(7).unwrap());
    for layout in [None, Some(Zones::from_zone(lower.into()))] {
        for config in [routing_config(), config(), general_midi()] {
            let new = || Receiver::<u32>::new(Group::MIN, config).with_initialized_layout(layout);
            let chase = |receiver: &Receiver<u32>| {
                let record = <Checkpoint>::for_unknown_instrument(config);
                let mut record = record.with_initialized_layout(layout);
                let mut packets = Vec::new();
                let _ = receiver
                    .chase_paced(&mut record, &mut ChaseCursor::default(), |packet| {
                        packets.push(packet);
                        core::ops::ControlFlow::Continue(())
                    })
                    .unwrap();
                packets
            };
            let mut used = new();
            used.system_reset();
            used.reset();
            assert_eq!(chase(&used), chase(&new()), "{layout:?}");
        }
    }
}

#[test]
fn a_system_message_that_put_the_song_back_is_stood_for() {
    let other = [vec![cc(0, 7, 20), cc(0, 10, 0), cc(1, 1, 90)]];
    let general = |mode| non_real_time(universal::NonRealTime::GeneralMidi(mode));
    let off = general(gm::Mode::SystemOff);
    let on = general(gm::Mode::SystemOn);
    let reset = system::Message::RealTime(system::RealTime::Reset);
    let reset = vec![Message::System(Group::MIN, reset).into()];
    let songs = [vec![off.clone()], vec![on, off], vec![reset]];
    for song in &songs {
        for protocol in PROTOCOLS {
            assert_the_jump_is_the_song(general_midi(), protocol, &other, song);
        }
    }
}

#[test]
fn a_reset_all_controllers_is_written() {
    let pressed = channel_voice::Message::PolyphonicKeyPressure {
        note: key(60),
        pressure: u7(100),
    };
    let other = [vec![midi1(0, pressed)]];
    for protocol in PROTOCOLS {
        assert_the_jump_is_the_song(config(), protocol, &other, &[vec![cc(0, 121, 0)]]);
    }
}

#[test]
fn a_per_note_management_reset_is_written() {
    let bend = ChannelVoice::PerNotePitchBend {
        note: key(60),
        value: tutti_ump::midi2::BendValue::new(u32::MAX),
    };
    let reset = PerNoteManagement::Reset.voice(key(60));
    let other = [vec![midi2(0, bend)]];
    let song = [vec![midi2(0, reset)]];
    assert_the_jump_is_the_song(config(), Protocol::Midi2, &other, &song);
}

/// A player that jumps about one song, rebuilding what it reads from the start each time, as a
/// file player does.
#[derive(Clone)]
struct Jumps {
    config: Config,
    protocol: Protocol,
    unknown: bool,
    preset: Option<u8>,
    before: Vec<Step>,
    song: Vec<Step>,
    /// Where the player goes next, and whether it plays there or jumps.
    places: Vec<(usize, bool)>,
}

impl Jumps {
    fn run(&self) -> Option<String> {
        let layout = self.preset.map(|members| {
            let count = MemberCount::new(members).unwrap();
            Zones::from_zone(Configuration::new(ZoneKind::Lower, count).into())
        });
        let new = || {
            let receiver = Receiver::new(Group::MIN, self.config).with_initialized_layout(layout);
            Instrument {
                receiver,
                reader: Reader::new(Group::MIN, DeviceId::DEFAULT),
            }
        };
        let record = if self.unknown {
            Checkpoint::for_unknown_instrument(self.config)
        } else {
            Checkpoint::new(self.config)
        };
        let mut player = Player {
            source: new(),
            record: record.with_initialized_layout(layout),
            reader: Reader::new(Group::MIN, DeviceId::DEFAULT),
            target: new(),
            protocol: self.protocol,
        };
        player.target.play(self.before.iter().flatten());
        let mut at = 0;
        for (place, &(to, live)) in self.places.iter().enumerate() {
            let to = to.min(self.song.len());
            if live && to >= at {
                player.play(&self.song[at..to]);
                at = to;
                continue;
            }
            at = to;
            let mut first = Vec::new();
            for time in 0..3 {
                // The second time the source is read on, and the third it is built again.
                if time != 1 {
                    player.source.receiver.reset();
                    player.source.reader = Reader::new(Group::MIN, DeviceId::DEFAULT);
                    player.read(&self.song[..to]);
                }
                let chase = player.chase();
                if time == 0 {
                    first = chase;
                } else if !chase.is_empty() {
                    let shown = |of: &[Ump]| of.iter().take(12).map(short).collect::<Vec<_>>();
                    return Some(format!(
                        "place {place}, time {time}: {} then {} packets\n{:?}\n{:?}",
                        first.len(),
                        chase.len(),
                        shown(&first),
                        shown(&chase)
                    ));
                }
            }
        }
        None
    }

    fn shorten(&mut self) {
        let mut shorter = true;
        while shorter {
            shorter = false;
            for list in 0..3 {
                let mut at = 0;
                loop {
                    let mut less = self.clone();
                    let len = match list {
                        0 => less.places.len(),
                        1 => less.song.len(),
                        _ => less.before.len(),
                    };
                    if at >= len {
                        break;
                    }
                    match list {
                        0 => drop(less.places.remove(at)),
                        1 => {
                            less.song.remove(at);
                            for place in &mut less.places {
                                place.0 -= usize::from(place.0 > at);
                            }
                        }
                        _ => drop(less.before.remove(at)),
                    }
                    if less.run().is_some() {
                        *self = less;
                        shorter = true;
                    } else {
                        at += 1;
                    }
                }
            }
        }
    }
}

/// Once a chase has finished, another to the same place sends nothing, whether the source was
/// read on or built again, over random songs, configurations and both kinds of record, with a
/// player that plays on and jumps back.
#[test]
fn a_finished_chase_leaves_nothing_to_send_however_the_player_jumps() {
    let mut random = Random(0xBB67_AE85_84CA_A73B);
    for round in 0..1_000 {
        let config = [routing_config(), config(), general_midi()][round % 3];
        let protocol = PROTOCOLS[random.below(2) as usize];
        let song = song(&mut random, 30);
        let places = (0..1 + random.below(6))
            .map(|_| {
                let to = random.below(song.len() as u64 + 1) as usize;
                (to, random.below(4) == 0)
            })
            .collect();
        let mut jumps = Jumps {
            config,
            protocol,
            unknown: random.below(2) == 0,
            preset: [None, None, Some(14), Some(5)][random.below(4) as usize],
            before: self::song(&mut random, 20),
            song,
            places,
        };
        if jumps.run().is_none() {
            continue;
        }
        jumps.shorten();
        let shown = |steps: &[Step]| {
            let steps = steps.iter();
            let steps: Vec<Vec<String>> = steps.map(|s| s.iter().map(short).collect()).collect();
            steps
        };
        panic!(
            "round {round} {protocol:?} unknown {} preset {:?} before {:?}\nsong {:?} places {:?}\n{}",
            jumps.unknown,
            jumps.preset,
            shown(&jumps.before),
            shown(&jumps.song),
            jumps.places,
            jumps.run().unwrap()
        );
    }
}

/// A tuning of one note and a System Reset after it: the GM System Off that the chase sends
/// asks no second return of the record.
#[test]
fn a_system_off_that_a_chase_sent_is_not_answered_at_the_next() {
    let bytes = [
        0x7E, 0x7F, 0x08, 0x07, 0x00, 0x00, 0x01, 0x40, 0x43, 0x00, 0x00,
    ];
    let bytes: Vec<U7> = bytes.iter().map(|&byte| u7(byte)).collect();
    let payload = sysex7::Payload::from(bytes.as_slice());
    let tune: Step = sysex7::Packets::from_payload(Group::MIN, payload).collect();
    for config in [config(), general_midi()] {
        for protocol in PROTOCOLS {
            for new in [false, true] {
                let mut player = Player::new(config, protocol, &[]);
                if new {
                    player.record = Checkpoint::new(config);
                }
                player.read(&[tune.clone(), system_reset()]);
                let _ = player.chase();
                for _ in 0..3 {
                    assert_eq!(player.chase(), [], "new {new} {protocol:?}");
                }
            }
        }
    }
}

/// A source that is reset and read again is a new song from its start: what it counted to put
/// values back goes to nothing, so no message that put them back is sent once more.
#[test]
fn a_source_built_again_sends_nothing_to_the_same_place() {
    let song = [
        general(gm::Mode::SystemOn),
        vec![cc(0, 7, 20)],
        vec![cc(0, 121, 0)],
    ];
    for config in [routing_config(), config(), general_midi()] {
        for protocol in PROTOCOLS {
            let mut player = Player::new(config, protocol, &[]);
            player.read(&song);
            let _ = player.chase();
            for _ in 0..2 {
                player.source.receiver.reset();
                player.source.reader = Reader::new(Group::MIN, DeviceId::DEFAULT);
                player.read(&song);
                assert_eq!(player.chase(), [], "{protocol:?}");
            }
        }
    }
}

/// A member of a preset zone is told program 0, which its record has as the start's: the
/// instrument another song left plays another, so it is sent.
#[test]
fn a_member_told_program_0_is_sent_it() {
    let lower = Configuration::new(ZoneKind::Lower, MemberCount::new(14).unwrap());
    let preset = Some(Zones::from_zone(lower.into()));
    let program = |number| vec![midi1(1, channel_voice::Message::ProgramChange(u7(number)))];
    let mono = vec![cc(1, 126, 1)];
    for config in [routing_config(), config(), general_midi()] {
        let new = || Instrument {
            receiver: Receiver::new(Group::MIN, config).with_initialized_layout(preset),
            reader: Reader::new(Group::MIN, DeviceId::DEFAULT),
        };
        let record = <Checkpoint>::for_unknown_instrument(config);
        let mut player = Player {
            source: new(),
            record: record.with_initialized_layout(preset),
            reader: Reader::new(Group::MIN, DeviceId::DEFAULT),
            target: new(),
            protocol: Protocol::Midi1,
        };
        player.target.play(mono.iter().chain(&program(40)));
        player.read(&[mono.clone(), program(0)]);
        let _ = player.chase();
        let voice = player.target.receiver.general_midi().universal_receiver();
        let has = voice.channel_voice_receiver().channel(channel(1)).program();
        assert_eq!(has.map(|program| program.number), Some(u7(0)));
        assert_eq!(player.chase(), []);
    }
}

/// A zone's channel ignores a Per-Note Management message, so none is sent to it to take away
/// a Poly Pressure the song no longer has, at every jump.
#[test]
fn a_zone_channel_is_sent_no_per_note_reset() {
    let pressed = channel_voice::Message::PolyphonicKeyPressure {
        note: key(60),
        pressure: u7(127),
    };
    let lower = Configuration::new(ZoneKind::Lower, MemberCount::new(5).unwrap());
    let preset = Some(Zones::from_zone(lower.into()));
    let new = || Instrument {
        receiver: Receiver::new(Group::MIN, routing_config()).with_initialized_layout(preset),
        reader: Reader::new(Group::MIN, DeviceId::DEFAULT),
    };
    let record = <Checkpoint>::for_unknown_instrument(routing_config());
    let mut player = Player {
        source: new(),
        record: record.with_initialized_layout(preset),
        reader: Reader::new(Group::MIN, DeviceId::DEFAULT),
        target: new(),
        protocol: Protocol::Midi2,
    };
    player.play(&[vec![midi1(0, pressed)]]);
    player.source.receiver.reset();
    let _ = player.chase();
    assert_eq!(player.chase(), []);
}

/// A Member Channel of a Mono Mode zone that was told a program and no bank is sent no bank.
#[test]
fn a_mono_member_told_no_bank_is_sent_none() {
    let zone = vec![cc(0, 101, 0), cc(0, 100, 6), cc(0, 6, 5)];
    let program = vec![midi1(1, channel_voice::Message::ProgramChange(u7(9)))];
    let song = [zone, vec![cc(1, 126, 1)], program];
    for config in [routing_config(), config()] {
        for protocol in PROTOCOLS {
            let mut played = Instrument::new(config);
            played.play(song.iter().flatten());
            let mut player = Player::new(config, protocol, &[]);
            player.read(&song);
            let _ = player.chase();
            assert_eq!(player.target.state(protocol), played.state(protocol));
            assert_eq!(player.chase(), []);
        }
    }
}

#[test]
fn a_record_that_forgot_the_instrument_is_sent_what_a_new_one_is() {
    let lower = Configuration::new(ZoneKind::Lower, MemberCount::new(7).unwrap());
    let mut random = Random(0x5851_F42D_4C95_7F2D);
    for round in 0..300 {
        let config = [routing_config(), config(), general_midi()][round % 3];
        let layout = [None, Some(Zones::from_zone(lower.into()))][round / 3 % 2];
        let before = song(&mut random, 40);
        let played = song(&mut random, 24);
        let mut source = Instrument::new(config);
        source.receiver = Receiver::new(Group::MIN, config).with_initialized_layout(layout);
        source.play(played.iter().flatten());
        let new = || {
            let record = <Checkpoint>::for_unknown_instrument(config);
            record.with_initialized_layout(layout)
        };
        let mut forgot = <Checkpoint>::new(config).with_initialized_layout(layout);
        let mut reader = Reader::new(Group::MIN, DeviceId::DEFAULT);
        for &packet in before.iter().flatten() {
            forgot.record_sent_ump(&mut reader, packet);
        }
        match round % 4 {
            0 => {
                let _ = source
                    .receiver
                    .chase_paced(&mut forgot, &mut ChaseCursor::default(), |_| {
                        core::ops::ControlFlow::Continue(())
                    })
                    .unwrap();
            }
            1 => forgot.reset(),
            _ => {}
        }
        assert_no_alloc::assert_no_alloc(|| forgot.forget_instrument());
        for protocol in PROTOCOLS {
            let chases = |mut record: Checkpoint| {
                [(), ()].map(|()| {
                    let mut packets = Vec::new();
                    let mut cursor = ChaseCursor::new(protocol);
                    let _ = source
                        .receiver
                        .chase_paced(&mut record, &mut cursor, |packet| {
                            packets.push(packet);
                            core::ops::ControlFlow::Continue(())
                        })
                        .unwrap();
                    packets
                })
            };
            assert_eq!(
                chases(forgot.clone()),
                chases(new()),
                "round {round} {protocol:?}"
            );
        }
    }
}
