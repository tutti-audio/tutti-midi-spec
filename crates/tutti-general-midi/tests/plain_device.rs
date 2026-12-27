//! A device with a plain mode of its own that was told no GM System On is a universal receiver.

use core::num::NonZeroUsize;
use core::ops::ControlFlow;

use tutti_general_midi::receiver::{ChaseCursor, Checkpoint, Config, GeneralMidi};
use tutti_general_midi::receiver::{InitializedMode, Modes, Receiver};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice::{Message as Midi1, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::receiver::PedalsAndModes;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::midi2::{Bank, BendValue, ChannelVoice, ControlValue, PerNoteManagement, Velocity};
use tutti_ump::reserved::MaybeReserved;
use tutti_ump::stream::Protocol;
use tutti_ump::{Group, Ump};
use tutti_units::Semitones;
use tutti_universal_sysex::controller_destination_setting as setting;
use tutti_universal_sysex::key_based_instrument_control as key_based;
use tutti_universal_sysex::receiver as universal_receiver;
use tutti_universal_sysex::tuning::{
    Capacity, FrequencyData, KeyChange, KeyChanges, NonRealTime, Offsets, ScaleOctave,
    SingleNoteTuningChangeBank,
};
use tutti_universal_sysex::{Addressed, Recipient, Universal, device_control, dls, gm, universal};

fn config(modes: Modes) -> Config {
    Config::new(
        NonZeroUsize::new(48).unwrap(),
        Semitones::new(48.0),
        Capacity::DEFAULT,
    )
    .with_modes(modes)
}

enum Step {
    Voice(MidiChannel, ChannelVoice),
    Midi1(MidiChannel, Midi1),
    Universal(Box<Addressed>),
}

/// A linear congruential generator.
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

    fn u7(&mut self) -> U7 {
        U7::new(self.below(128) as u8).unwrap()
    }

    fn word(&mut self) -> ControlValue {
        ControlValue::new(self.below(1 << 32) as u32)
    }

    /// One of the Channels that are Rhythm and switchable in General MIDI, and two others.
    fn channel(&mut self) -> MidiChannel {
        MidiChannel::new(self.pick(&[0, 1, 9, 10])).unwrap()
    }

    fn key(&mut self) -> NoteNumber {
        NoteNumber::new(36 + self.below(8) as u8).unwrap()
    }

    fn step(&mut self) -> Step {
        let on = self.channel();
        let key = self.key();
        let number = self.pick(&[
            0, 1, 5, 6, 7, 10, 11, 32, 33, 38, 64, 65, 66, 67, 68, 69, 71, 74, 84, 91, 98, 99, 100,
            101, 120, 121, 123, 124, 125, 126, 127,
        ]);
        let controller = ControllerNumber::new(number).unwrap();
        let value = match number {
            0 => ControlValue::new(u32::from(self.pick(&[0x78_u8, 0x79, 0])) << 25),
            100 | 101 => ControlValue::new(u32::from(self.pick(&[0_u8, 1, 2, 127])) << 25),
            126 => ControlValue::new(u32::from(self.pick(&[0_u8, 1])) << 25),
            _ => self.word(),
        };
        let voice = match self.below(20) {
            0..=3 => ChannelVoice::note_on(key, Velocity::CENTER),
            4 | 5 => ChannelVoice::note_off(key, Velocity::CENTER),
            6 => ChannelVoice::ProgramChange {
                program: U7::new(self.pick(&[0_u8, 8, 48, 56])).unwrap(),
                bank: self
                    .pick(&[None, Some(0x78), Some(0x79), Some(0)])
                    .map(|msb| Bank {
                        msb: U7::new(msb).unwrap(),
                        lsb: U7::MIN,
                    }),
            },
            7..=10 => ChannelVoice::control_change(controller, value),
            11 => ChannelVoice::ChannelPressure(self.word()),
            12 => ChannelVoice::PitchBend(BendValue::new(self.word().get())),
            13 => ChannelVoice::PolyPressure {
                note: key,
                value: self.word(),
            },
            14 => ChannelVoice::PerNoteManagement {
                note: key,
                management: self.pick(&[PerNoteManagement::Detach, PerNoteManagement::Reset]),
            },
            15 => ChannelVoice::RegisteredController {
                controller: self.pick(&[
                    Rpn::PITCH_BEND_SENSITIVITY,
                    Rpn::CHANNEL_COARSE_TUNING,
                    Rpn::TUNING_PROGRAM_SELECT,
                    Rpn::MODULATION_DEPTH_RANGE,
                ]),
                value: ControlValue::new(u32::from(self.pick(&[0_u8, 1, 2, 64])) << 25),
            },
            16 => {
                let value = value.to_u7();
                return Step::Midi1(on, Midi1::ControlChange { controller, value });
            }
            _ => return Step::Universal(Box::new(self.universal())),
        };
        Step::Voice(on, voice)
    }

    fn system(&mut self) -> Addressed {
        let mode = self.pick(&[
            gm::Mode::SystemOn,
            gm::Mode::Level2SystemOn,
            gm::Mode::SystemOff,
        ]);
        let message = universal::NonRealTime::GeneralMidi(mode);
        Addressed {
            device_id: Recipient::AllCall,
            message: Universal::NonRealTime(message),
        }
    }

    fn universal(&mut self) -> Addressed {
        let on = self.channel();
        let real = |message| Universal::RealTime(message);
        let message = match self.below(8) {
            0 => real(universal::RealTime::DeviceControl(
                device_control::Message::MasterVolume(U14::new(self.below(16_384) as u16).unwrap()),
            )),
            1 => {
                let tuning = U7::new(62 + self.below(5) as u8).unwrap();
                real(universal::RealTime::DeviceControl(
                    device_control::Message::MasterCoarseTuning(tuning),
                ))
            }
            2 => {
                let source = match self.below(3) {
                    0 => setting::ControlSource::ChannelPressure,
                    1 => setting::ControlSource::PolyKeyPressure,
                    _ => setting::ControlSource::ControlChange(
                        setting::ControllerNumber::new(self.pick(&[1, 7, 11, 64])).unwrap(),
                    ),
                };
                let message = setting::Message::new(source, on)
                    .with_destination(setting::Destination {
                        parameter: MaybeReserved::Value(setting::ControlledParameter::Pitch),
                        range: U7::new(0x40 + self.below(12) as u8).unwrap(),
                    })
                    .unwrap();
                real(universal::RealTime::ControllerDestinationSetting(message))
            }
            3 => {
                let number = self.pick(&[7, 10, 91]);
                let control = key_based::Control {
                    controller: key_based::ControllerNumber::new(number).unwrap(),
                    value: self.u7(),
                };
                let message = key_based::Message::new(on, self.key());
                let message = message.with_control(control).unwrap();
                real(universal::RealTime::KeyBasedInstrumentControl(message))
            }
            4 => {
                let channels = core::iter::once(on).collect();
                let mut offsets = Offsets::<U7>::ZERO;
                offsets.0[0] = self.u7();
                let tuning = NonRealTime::ScaleOctaveTuning1Byte(ScaleOctave { channels, offsets });
                Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(tuning))
            }
            5 => {
                let mut changes = KeyChanges::new();
                let change = KeyChange {
                    key: self.key(),
                    frequency: FrequencyData::nearest(Semitones::new(
                        40.0 + self.below(20) as f64 / 4.0,
                    )),
                };
                changes.push_within_capacity(change).unwrap();
                let change = SingleNoteTuningChangeBank {
                    bank: U7::MIN,
                    program: U7::new(self.below(3) as u8).unwrap(),
                    changes,
                };
                let change = NonRealTime::SingleNoteTuningChangeWithBank(change);
                Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(change))
            }
            _ => {
                let message = self.pick(&[dls::Message::On, dls::Message::Off]);
                Universal::NonRealTime(universal::NonRealTime::Dls(message))
            }
        };
        Addressed {
            device_id: Recipient::AllCall,
            message,
        }
    }
}

fn reads(receiver: &universal_receiver::Receiver<u32>, ids: u32) -> String {
    let voice = receiver.channel_voice_receiver();
    let mut all = format!(
        "{:?} {:?} {:?} {:?} {:?}",
        receiver.master(),
        receiver.equal_tempered(),
        receiver.tuned_channels(),
        receiver.routed_channels(),
        receiver.keyed_channels(),
    );
    for on in MidiChannel::all() {
        let notes = voice.channel_notes();
        all += &format!(
            "\n{:?} {:?} {:?} {:?} {:?} {:?}",
            voice.items(on),
            receiver.controller_destinations(on),
            (
                notes.mode(on),
                notes.is_damper_down(on),
                notes.is_sostenuto_down(on)
            ),
            voice.channel_pitch(on),
            (36..44)
                .flat_map(|key| receiver.key_values(on, NoteNumber::new(key).unwrap()))
                .collect::<Vec<_>>(),
            receiver.selected_registered(on),
        );
    }
    let pitches: Vec<_> = (0..ids).map(|id| voice.pitch(id)).collect();
    all + &format!("\n{pitches:?}")
}

fn midi1_chase<R>(mut chase: impl FnMut(&mut dyn FnMut(Ump) -> ControlFlow<()>) -> R) -> Vec<Ump> {
    let mut packets = Vec::new();
    chase(&mut |ump| {
        packets.push(ump);
        ControlFlow::Continue(())
    });
    packets
}

/// The same stream to both: the same notes, events, changes, reads and chases, at every step.
/// A device without General MIDI reads GM System messages in the stream and takes no notice, and
/// is compared with a universal receiver that routes nothing; one that has General MIDI is told
/// none.
#[test]
fn a_plain_device_never_told_general_midi_on_is_a_universal_receiver() {
    let own = Modes::Own(InitializedMode::PLAIN, PedalsAndModes::Apply);
    let both = [
        GeneralMidi::default(),
        GeneralMidi::Level1,
        GeneralMidi::Lite,
    ]
    .map(|level| Modes::OwnAndGeneralMidi(InitializedMode::PLAIN, level));
    for (modes, seed) in core::iter::once(own)
        .chain(both)
        .flat_map(|modes| (0..8).map(move |seed| (modes, seed)))
    {
        let mut random = Random(seed);
        let mut general = Receiver::<u32>::new(Group::MIN, config(modes));
        let under = general.universal_receiver().config();
        let mut plain = universal_receiver::Receiver::<u32>::new(Group::MIN, under);
        // A device without General MIDI takes no Controller Destination Setting.
        if modes == own {
            plain.set_routed_channels(Set::from_iter([]));
        }
        assert_eq!(reads(general.universal_receiver(), 0), reads(&plain, 0));
        for id in 0..400_u32 {
            let step = match random.below(32) {
                0 if modes == own => Step::Universal(Box::new(random.system())),
                _ => random.step(),
            };
            let choose = |mut keys: tutti_midi1::receiver::KeysDown<'_, u32, _>| {
                keys.next_back().map(|key| key.id)
            };
            match step {
                Step::Voice(on, voice) => assert_eq!(
                    general.receive(on, voice, id, choose),
                    plain.receive(on, voice, id, choose),
                ),
                Step::Midi1(on, message) => {
                    let read = general.translate(on, message);
                    assert_eq!(
                        read,
                        plain.translate(on, message),
                        "{modes:?}, seed {seed}, step {id}"
                    );
                    if let Some(voice) = read {
                        assert_eq!(
                            general.receive(on, voice, id, choose),
                            plain.receive(on, voice, id, choose),
                        );
                    }
                }
                Step::Universal(message) => {
                    assert_eq!(
                        general.receive_universal(*message),
                        plain.receive_universal(*message),
                    );
                }
            }
            let events: Vec<_> = core::iter::from_fn(|| general.next_event()).collect();
            let expected: Vec<_> = core::iter::from_fn(|| plain.next_event()).collect();
            assert_eq!(events, expected, "{modes:?}, seed {seed}, step {id}");
            let changes = general.take_changes();
            assert_eq!(
                changes.universal,
                plain.take_changes(),
                "{modes:?}, seed {seed}, step {id}"
            );
            assert!(changes.roles.is_empty() && !changes.status && !changes.effects);
            if id % 41 != 40 {
                continue;
            }
            assert_eq!(
                reads(general.universal_receiver(), id + 1),
                reads(&plain, id + 1),
                "{modes:?}, seed {seed}, step {id}"
            );
            let mut chased = [Vec::new(), Vec::new()];
            general.chase(|ump| chased[0].push(ump));
            plain.chase(|ump| chased[1].push(ump));
            assert_eq!(chased[0], chased[1], "{modes:?}, seed {seed}, step {id}");
            let paced = midi1_chase(|emit| {
                let mut told = Checkpoint::new(config(modes));
                let mut cursor = ChaseCursor::new(Protocol::Midi1);
                general.chase_paced(&mut told, &mut cursor, emit)
            });
            let expected = midi1_chase(|emit| {
                let mut told = universal_receiver::Checkpoint::new(under);
                let mut cursor = universal_receiver::ChaseCursor::new(Protocol::Midi1);
                plain.chase_paced(&mut told, &mut cursor, emit)
            });
            assert_eq!(paced, expected, "{modes:?}, seed {seed}, step {id}");
            let mut back = [Vec::new(), Vec::new()];
            general.chase_to_start(|ump| back[0].push(ump));
            plain.chase_to_start(|ump| back[1].push(ump));
            assert_eq!(back[0], back[1], "{modes:?}, seed {seed}, step {id}");
        }
    }
}
