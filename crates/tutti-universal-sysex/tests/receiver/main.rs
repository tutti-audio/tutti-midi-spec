//! The receiver that applies the MIDI Tuning Standard and the Master Tuning, through its
//! public API. Note ids count up from 1 in the order the notes are struck, and channels and
//! keys are given as their numbers. A key's tuning is its offset from equal temperament in
//! semitones.
//!
//! Inert outside `assert_no_alloc`, so every test but the allocation one runs as usual.

mod chase;
mod checkpoint;
mod device;
mod dump_request;
mod identity;
mod keys;
mod master_scalars;
mod master_tuning;
mod mono_return;
mod no_alloc;
mod paced;
mod pitch;
mod rebuild;
mod reset;
mod routes;
mod scalable;
mod tuning;

use core::num::NonZeroUsize;

use tutti_midi_receiver as channel_voice;
use tutti_midi_receiver::{ChannelSettings, Event};
use tutti_midi_set::Set;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::receiver as midi1;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::Group;
use tutti_ump::midi2::{ChannelVoice, ControlValue, Velocity};
use tutti_units::Semitones;
use tutti_universal_sysex::device_control;
use tutti_universal_sysex::receiver::{Config, Receiver};
use tutti_universal_sysex::tuning::{
    Capacity, Count, FrequencyData, KeyChange, KeyChanges, NonRealTime, Offsets, RealTime,
    ScaleOctave, SingleNoteTuningChangeBank,
};
use tutti_universal_sysex::{Addressed, Recipient, Universal, universal};

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const INITIAL: ChannelSettings = ChannelSettings::DEFAULT;

/// Room for `notes` notes, every Channel polyphonic.
fn poly(notes: usize) -> midi1::Config {
    midi1::Config::new(NonZeroUsize::new(notes).unwrap())
}

/// A receiver's configuration over the channel notes' `notes`, with room for one bank of
/// every program.
fn config(notes: midi1::Config) -> Config {
    Config::new(
        channel_voice::Config::new(notes, INITIAL),
        Capacity::DEFAULT,
    )
}

/// [`config`] with room for `banks` banks of `programs` programs.
fn with_room(banks: u8, programs: u8) -> Config {
    Config {
        tuning: Capacity::new(Count::new(banks).unwrap(), Count::new(programs).unwrap()),
        ..config(poly(16))
    }
}

fn u7(value: u8) -> U7 {
    U7::new(value).unwrap()
}

fn channel(number: u8) -> MidiChannel {
    MidiChannel::new(number).unwrap()
}

fn key(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

fn note_on(number: u8) -> ChannelVoice {
    ChannelVoice::note_on(key(number), Velocity::CENTER)
}

fn control_change(controller: ControllerNumber, value: u8) -> ChannelVoice {
    ChannelVoice::control_change(controller, ControlValue::new(u32::from(value) << 25))
}

fn registered(rpn: Rpn, value: u32) -> ChannelVoice {
    ChannelVoice::RegisteredController {
        controller: rpn,
        value: ControlValue::new(value),
    }
}

/// The events of the list a call started.
pub(crate) trait Events {
    fn events(&mut self) -> Vec<Event<u32>>;
    /// Takes them without keeping them, so without allocating.
    fn count_events(&mut self) -> usize;
}

impl Events for Receiver<u32> {
    fn events(&mut self) -> Vec<Event<u32>> {
        core::iter::from_fn(|| self.next_event()).collect()
    }

    fn count_events(&mut self) -> usize {
        core::iter::from_fn(|| self.next_event()).count()
    }
}

/// A receiver and the id its next note takes.
struct Rig {
    receiver: Receiver<u32>,
    next: u32,
}

impl Rig {
    fn new(config: Config) -> Self {
        Self {
            receiver: Receiver::new(Group::MIN, config),
            next: 1,
        }
    }

    /// Reads `message` on channel `on`. A Note On takes the next id.
    fn send(&mut self, on: u8, message: ChannelVoice) -> Vec<Event<u32>> {
        let id = self.next;
        if matches!(message, ChannelVoice::NoteOn { .. }) {
            self.next += 1;
        }
        {
            self.receiver.receive(channel(on), message, id, |mut keys| {
                keys.next_back().map(|key| key.id)
            });
            self.receiver.events()
        }
    }

    /// Strikes `number` on channel `on` and returns the note's id.
    fn strike(&mut self, on: u8, number: u8) -> u32 {
        let id = self.next;
        self.send(on, note_on(number));
        id
    }

    /// Strikes `number` on channel `on` and returns the key tuning it starts with.
    fn strike_tuning(&mut self, on: u8, number: u8) -> f64 {
        let id = self.strike(on, number);
        self.tuning_of(id).expect("a note with a sound")
    }

    /// Sends the value `number` to the Tuning Program or Bank Select `rpn` of channel `on`.
    fn select(&mut self, on: u8, rpn: Rpn, number: u8) -> Vec<Event<u32>> {
        self.send(on, registered(rpn, u32::from(number) << 25))
    }

    /// Reads a Universal message sent to all devices.
    fn universal(&mut self, message: Universal) -> Vec<Event<u32>> {
        {
            self.receiver.receive_universal(Addressed {
                device_id: Recipient::AllCall,
                message,
            });
            self.receiver.events()
        }
    }

    fn tuning_of(&self, id: u32) -> Option<f64> {
        self.receiver.note_tuning(id).map(Semitones::get)
    }

    fn channel_state(&self, on: u8) -> &ChannelSettings {
        self.receiver.channel_voice_receiver().channel(channel(on))
    }

    /// The channel's selected tuning program and bank.
    fn selection(&self, on: u8) -> (u8, u8) {
        let state = self.channel_state(on);
        (state.tuning_program().get(), state.tuning_bank().get())
    }

    fn pitch(&self, id: u32) -> Option<f64> {
        self.receiver
            .channel_voice_receiver()
            .pitch(id)
            .map(Semitones::get)
    }
}

/// The notes `events` retune, and where their keys are now.
fn retunes(events: &[Event<u32>]) -> Vec<(u32, f64)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Retune { id, key } => Some((*id, key.get())),
            _ => None,
        })
        .collect()
}

/// The channel pitches `events` move, as channel numbers and semitones.
fn channel_pitches(events: &[Event<u32>]) -> Vec<(u8, f64)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::ChannelPitch {
                channel,
                channel_tuning,
                channel_bend,
            } => Some((channel.get(), (*channel_tuning + *channel_bend).get())),
            _ => None,
        })
        .collect()
}

/// Whether a message is the form that moves sounding notes.
#[derive(Clone, Copy)]
enum Timing {
    RealTime,
    NonRealTime,
}

fn real_time(message: RealTime) -> Universal {
    Universal::RealTime(universal::RealTime::MidiTuningStandard(message))
}

fn non_real_time(message: NonRealTime) -> Universal {
    Universal::NonRealTime(universal::NonRealTime::MidiTuningStandard(message))
}

/// The frequency data word of a pitch in semitones and steps of 1/16384.
fn frequency_data(semitone: u8, steps: u16) -> FrequencyData {
    FrequencyData::from_parts(U7::new(semitone).unwrap(), U14::new(steps).unwrap())
}

fn key_change(number: u8, frequency: FrequencyData) -> KeyChange {
    KeyChange {
        key: key(number),
        frequency,
    }
}

/// A Single Note Tuning Change. Without a bank it is the real-time form that names none.
fn note_change(timing: Timing, bank: Option<u8>, program: u8, changes: &[KeyChange]) -> Universal {
    let mut all = KeyChanges::new();
    for &change in changes {
        all.push_within_capacity(change).expect("room");
    }
    let program = U7::new(program).unwrap();
    let with_bank = |bank| SingleNoteTuningChangeBank {
        bank: U7::new(bank).unwrap(),
        program,
        changes: all,
    };
    match (timing, bank) {
        (Timing::RealTime, None) => real_time(RealTime::NoteChange {
            program,
            changes: all,
        }),
        (Timing::RealTime, Some(bank)) => {
            real_time(RealTime::SingleNoteTuningChangeWithBank(with_bank(bank)))
        }
        (Timing::NonRealTime, bank) => non_real_time(NonRealTime::SingleNoteTuningChangeWithBank(
            with_bank(bank.expect("a Non-Real Time change names its bank")),
        )),
    }
}

/// The offsets of a Scale/Octave message, in either of its sizes.
#[derive(Clone, Copy)]
enum Octave {
    OneByte([U7; 12]),
    TwoByte([U14; 12]),
}

/// A Scale/Octave Tuning message for the channels whose bits `channels` has.
fn scale_octave(timing: Timing, channels: u16, offsets: Octave) -> Universal {
    let channels = Set::<MidiChannel>::masked(channels);
    match offsets {
        Octave::OneByte(bytes) => {
            let message = ScaleOctave {
                channels,
                offsets: Offsets(bytes),
            };
            match timing {
                Timing::RealTime => real_time(RealTime::ScaleOctaveTuning1Byte(message)),
                Timing::NonRealTime => non_real_time(NonRealTime::ScaleOctaveTuning1Byte(message)),
            }
        }
        Octave::TwoByte(words) => {
            let message = ScaleOctave {
                channels,
                offsets: Offsets(words),
            };
            match timing {
                Timing::RealTime => real_time(RealTime::ScaleOctaveTuning2Byte(message)),
                Timing::NonRealTime => non_real_time(NonRealTime::ScaleOctaveTuning2Byte(message)),
            }
        }
    }
}

/// 1-byte offsets of `offsets`' cents on their pitch classes (C is 0), `0x40` being none.
fn cents(offsets: &[(usize, i8)]) -> Octave {
    let mut bytes = [U7::new(0x40).unwrap(); 12];
    for &(class, cents) in offsets {
        bytes[class] = U7::new(0x40_u8.saturating_add_signed(cents)).unwrap();
    }
    Octave::OneByte(bytes)
}

fn device_control(message: device_control::Message) -> Universal {
    Universal::RealTime(universal::RealTime::DeviceControl(message))
}

fn fine_tuning(value: u16) -> Universal {
    device_control(device_control::Message::MasterFineTuning(
        U14::new(value).unwrap(),
    ))
}

fn coarse_tuning(msb: u8) -> Universal {
    device_control(device_control::Message::MasterCoarseTuning(
        U7::new(msb).unwrap(),
    ))
}
