//! The messages that bring another receiver to where this one is.
//!
//! Each tuning is written with the message of fewest SysEx7 packets that a receiver takes it
//! from. The Non-Real Time tuning messages are used, which move no sounding note (CA-020,
//! CA-021).

use tutti_midi_set::Set;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::midi2::ChannelVoice;
use tutti_ump::{Address, Message, Ump, sysex7};
use tutti_units::{Cents, Semitones};

use super::{Dls, Receiver};
use crate::controller_destination_setting::{self as setting, ControlSource, Ranges};
use crate::device_control::master::MasterSettings;
use crate::key_based_instrument_control as key_based;
use crate::tuning::{
    KeyChange, KeyChanges, KeyTable, Name, NonRealTime, Offsets, ScaleOctave,
    SingleNoteTuningChangeBank,
};
use crate::{Addressed, Recipient, Universal, dls, universal};

/// The SysEx7 packets of a Key-Based Tuning Dump (`08 04`): 407 bytes.
pub const TUNING_DUMP_PACKETS: usize = 68;
/// The most SysEx7 packets of a Scale/Octave Tuning message: the two byte form's 31 bytes.
pub const SCALE_OCTAVE_PACKETS: usize = 6;
/// The most keys a Single Note Tuning Change names in fewer packets than a dump takes: its 7
/// bytes and 4 a key.
const MOST_CHANGES: usize = 99;

/// The whole number of `0..=most` nearest `steps`, found by halving.
fn nearest(steps: f64, most: u16) -> u16 {
    let (mut low, mut high) = (0, most);
    while low < high {
        let middle = low + (high - low) / 2;
        if f64::from(middle) + 0.5 < steps {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

/// The one byte offsets that are `offsets`, if any are.
fn one_byte(offsets: [Semitones; 12]) -> Option<Offsets<U7>> {
    let mut steps = Offsets::<U7>::ZERO;
    for (step, offset) in steps.0.iter_mut().zip(offsets) {
        let near = nearest(offset.get() * 100.0 + 64.0, u16::from(U7::MAX.get()));
        *step = u8::try_from(near).ok().and_then(U7::new)?;
    }
    let exact =
        steps.0.iter().zip(offsets).all(|(step, offset)| {
            Cents::new(f64::from(step.get()) - 64.0).to_semitones() == offset
        });
    exact.then_some(steps)
}

/// The two byte offsets nearest `offsets`.
fn two_byte(offsets: [Semitones; 12]) -> Offsets<U14> {
    Offsets(offsets.map(|offset| {
        let steps = offset.get() * 100.0 * 16_384.0 / 200.0 + 8192.0;
        U14::new(nearest(steps, U14::MAX.get())).unwrap_or(U14::CENTER)
    }))
}

impl<Id: Copy + Eq> Receiver<Id> {
    /// Writes the messages that bring a fresh receiver of this configuration to where this one
    /// is: the DLS mode, the tuning programs, the Master settings, the Scale/Octave offsets,
    /// what the [channel voice receiver](Self::channel_voice_receiver) chases, the Controller
    /// Destination Settings with their controllers' positions, the Key-Based Instrument Control
    /// values and the last Scalable Polyphony table.
    ///
    /// No note is written. What a method of this receiver set, such as which channels are
    /// [tuned](Self::set_tuned_channels) or a [pitch](Self::set_pitch_control), is no message
    /// and is not written. It walks all of it in one call, so it is for the control side.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{U14, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// use tutti_ump::Message;
    /// use tutti_universal_sysex::device_control;
    /// use tutti_universal_sysex::universal::RealTime;
    /// use tutti_universal_sysex::{Addressed, Recipient, Universal};
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let mut receiver = Receiver::<u32>::new(Group::MIN, config);
    ///
    /// let volume = device_control::Message::MasterVolume(U14::CENTER);
    /// receiver.receive_universal(Addressed {
    ///     device_id: Recipient::AllCall,
    ///     message: Universal::RealTime(RealTime::DeviceControl(volume)),
    /// });
    /// let mut packets = 0;
    /// receiver.chase(|packet| {
    ///     assert!(matches!(packet.decode(), Ok(Message::SysEx7(..))));
    ///     packets += 1;
    /// });
    /// assert_eq!(packets, 1);
    /// ```
    pub fn chase(&self, mut emit: impl FnMut(Ump)) {
        // Before all else: DLS On returns the channels to their start.
        self.chase_dls(&mut emit);
        let capacity = self.store.capacity();
        for bank in (0..capacity.banks().get()).filter_map(U7::new) {
            for program in (0..capacity.programs().get()).filter_map(U7::new) {
                self.chase_tuning_program(bank, program, &mut emit);
            }
        }
        for message in self
            .master
            .messages(MasterSettings::changed(&self.master), self.config.device)
        {
            self.chase_addressed(message, &mut emit);
        }
        self.chase_scale_octaves(&mut emit);
        self.channel_voice.chase(&mut emit);
        for channel in MidiChannel::all() {
            self.chase_route(channel, &mut emit);
        }
        // After the Program Changes, which would return them.
        for channel in MidiChannel::all() {
            self.chase_keys(channel, &mut emit);
        }
        if let Some(table) = self.mip {
            let message = universal::RealTime::ScalablePolyphony(table);
            self.chase_universal(Universal::RealTime(message), &mut emit);
        }
    }

    /// Writes the message that gives a fresh receiver `program` of `bank` as it is here, if it
    /// does not have it so: at most [`TUNING_DUMP_PACKETS`] packets.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{U7, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let receiver = Receiver::<u32>::new(Group::MIN, config);
    ///
    /// // A program nothing was stored into is as a fresh receiver has it.
    /// receiver.chase_tuning_program(U7::MIN, U7::MIN, |_| panic!("a message"));
    /// ```
    pub fn chase_tuning_program(&self, bank: U7, program: U7, emit: impl FnMut(Ump)) {
        let store = &self.store;
        let (Some(table), Some(name)) = (store.table(bank, program), store.name(bank, program))
        else {
            return;
        };
        let mut changed = [false; 128];
        for (key, changed) in (0..).zip(&mut changed) {
            if let Some(key) = NoteNumber::new(key) {
                *changed = store.program_offset(bank, program, key) != Semitones::new(0.0);
            }
        }
        let name = (name != Name::BLANK).then_some(name);
        if name.is_none() && !changed.contains(&true) {
            return;
        }
        let keys =
            (0..).zip(&changed).filter_map(
                |(key, &changed)| {
                    if changed { NoteNumber::new(key) } else { None }
                },
            );
        self.chase_tuning_keys(bank, program, name, keys, table, emit);
    }

    /// Writes the words of `keys` of `table` into `program` of `bank`: as a dump with `name`, or
    /// when there is none as whichever of a Single Note Tuning Change and a dump with a blank
    /// name is shorter. A dump carries every key of `table`.
    ///
    /// # Examples
    ///
    /// Naming one key takes a short message:
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::{U7, receiver as midi1};
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let receiver = Receiver::<u32>::new(Group::MIN, config);
    /// use tutti_midi1::channel_voice::NoteNumber;
    /// use tutti_universal_sysex::tuning::KeyTable;
    ///
    /// let key = NoteNumber::new(60).unwrap();
    /// let table = KeyTable::equal_temperament();
    /// let mut packets = 0;
    /// receiver.chase_tuning_keys(U7::MIN, U7::MIN, None, [key].into_iter(), &table, |_| {
    ///     packets += 1;
    /// });
    /// assert_eq!(packets, 2);
    /// ```
    pub fn chase_tuning_keys(
        &self,
        bank: U7,
        program: U7,
        name: Option<Name>,
        keys: impl Iterator<Item = NoteNumber> + Clone,
        table: &KeyTable,
        mut emit: impl FnMut(Ump),
    ) {
        if name.is_none() && keys.clone().count() <= MOST_CHANGES {
            let mut changes = KeyChanges::new();
            for key in keys {
                let change = KeyChange {
                    key,
                    frequency: table.get(key),
                };
                // Under the list's 127.
                if changes.push_within_capacity(change).is_err() {
                    break;
                }
            }
            let change = SingleNoteTuningChangeBank {
                bank,
                program,
                changes,
            };
            let message = NonRealTime::SingleNoteTuningChangeWithBank(change);
            self.chase_tuning_message(message, &mut emit);
        } else {
            let message = NonRealTime::KeyBasedTuningDump {
                bank,
                program,
                name: name.unwrap_or(Name::BLANK),
                table: *table,
            };
            self.chase_tuning_message(message, &mut emit);
        }
    }

    /// Writes each Channel's Scale/Octave offsets that are not zero, one message for the
    /// Channels of one tuning: at most [`SCALE_OCTAVE_PACKETS`] packets each.
    ///
    /// # Examples
    ///
    /// ```
    /// # use core::num::NonZeroUsize;
    /// # use tutti_midi1::receiver as midi1;
    /// # use tutti_midi_receiver::ChannelSettings;
    /// # use tutti_midi_receiver as channel_voice;
    /// # use tutti_ump::Group;
    /// # use tutti_universal_sysex::receiver::{Config, Receiver};
    /// # use tutti_universal_sysex::tuning::Capacity;
    /// # let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap());
    /// # let channel_voice = channel_voice::Config::new(notes, ChannelSettings::DEFAULT);
    /// # let config = Config::new(channel_voice, Capacity::DEFAULT);
    /// # let receiver = Receiver::<u32>::new(Group::MIN, config);
    ///
    /// receiver.chase_scale_octaves(|_| panic!("a message"));
    /// ```
    pub fn chase_scale_octaves(&self, mut emit: impl FnMut(Ump)) {
        let offsets = |channel| {
            let mut offsets = [Semitones::new(0.0); 12];
            for (key, offset) in (0..).zip(&mut offsets) {
                if let Some(key) = NoteNumber::new(key) {
                    *offset = self.store.scale_octave_offset(channel, key);
                }
            }
            offsets
        };
        let mut written = Set::<MidiChannel>::EMPTY;
        for channel in MidiChannel::all() {
            let tuning = offsets(channel);
            if written.contains(channel) || tuning == [Semitones::new(0.0); 12] {
                continue;
            }
            let channels: Set<MidiChannel> = MidiChannel::all()
                .filter(|&other| offsets(other) == tuning)
                .collect();
            written = written.union(channels);
            let message = match one_byte(tuning) {
                Some(offsets) => {
                    NonRealTime::ScaleOctaveTuning1Byte(ScaleOctave { channels, offsets })
                }
                None => NonRealTime::ScaleOctaveTuning2Byte(ScaleOctave {
                    channels,
                    offsets: two_byte(tuning),
                }),
            };
            self.chase_tuning_message(message, &mut emit);
        }
    }

    fn chase_tuning_message(&self, message: NonRealTime, emit: &mut impl FnMut(Ump)) {
        let message = universal::NonRealTime::MidiTuningStandard(message);
        self.chase_universal(Universal::NonRealTime(message), emit);
    }

    fn chase_dls(&self, emit: &mut impl FnMut(Ump)) {
        let Dls::On { static_priority } = self.dls else {
            return;
        };
        let off = (!static_priority).then_some(dls::Message::VoiceAllocationOff);
        for message in [Some(dls::Message::On), off].into_iter().flatten() {
            let message = universal::NonRealTime::Dls(message);
            self.chase_universal(Universal::NonRealTime(message), emit);
        }
    }

    /// The Controller Destination Settings of `channel` that are not as they start, and where
    /// its routed controller is.
    fn chase_route(&self, channel: MidiChannel, emit: &mut impl FnMut(Ump)) {
        let routing = self.controller_destinations(channel);
        let mut destinations = |source, ranges: Ranges| {
            let empty = setting::Message::new(source, channel);
            // Six pairs fit any message.
            let message = ranges.destinations().fold(empty, |message, destination| {
                message.with_destination(destination).unwrap_or(message)
            });
            let message = universal::RealTime::ControllerDestinationSetting(message);
            self.chase_universal(Universal::RealTime(message), emit);
        };
        if routing.channel_pressure != Ranges::default() {
            destinations(ControlSource::ChannelPressure, routing.channel_pressure);
        }
        if routing.poly_pressure != Ranges::default() {
            destinations(ControlSource::PolyKeyPressure, routing.poly_pressure);
        }
        let Some(control) = routing.control_change else {
            return;
        };
        destinations(
            ControlSource::ControlChange(control.controller),
            control.ranges,
        );
        let Some(number) =
            tutti_midi1::control_change::ControllerNumber::new(control.controller.get())
        else {
            return;
        };
        // The route starts the position where the channel's chase left the controller.
        if control.position != self.channel_voice.channel(channel).controller(number) {
            let address = Address {
                group: self.channel_voice.group(),
                channel,
            };
            let message = ChannelVoice::control_change(number, control.position);
            emit(Message::Midi2ChannelVoice(address, message).into());
        }
    }

    /// A Key-Based Instrument Control for each key of `channel` with values.
    fn chase_keys(&self, channel: MidiChannel, emit: &mut impl FnMut(Ump)) {
        for key in (0..128).filter_map(NoteNumber::new) {
            let empty = key_based::Message::new(channel, key);
            let mut message = empty;
            let mut send = |message: key_based::Message| {
                let message = universal::RealTime::KeyBasedInstrumentControl(message);
                self.chase_universal(Universal::RealTime(message), emit);
            };
            for control in self.key_values(channel, key) {
                message = match message.with_control(control) {
                    Some(longer) => longer,
                    None => {
                        send(message);
                        empty.with_control(control).unwrap_or(empty)
                    }
                };
            }
            if !message.controls().is_empty() {
                send(message);
            }
        }
    }

    /// Writes `message` to all devices as its SysEx7 packets.
    fn chase_universal(&self, message: Universal, emit: &mut impl FnMut(Ump)) {
        let addressed = Addressed {
            device_id: Recipient::AllCall,
            message,
        };
        self.chase_addressed(addressed, emit);
    }

    fn chase_addressed(&self, addressed: Addressed, emit: &mut impl FnMut(Ump)) {
        let payload = addressed.payload();
        let payload = sysex7::Payload::from(payload.as_slice());
        sysex7::Packets::from_payload(self.channel_voice.group(), payload).for_each(emit);
    }
}
