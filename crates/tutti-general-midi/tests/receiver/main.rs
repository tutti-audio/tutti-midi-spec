//! The General MIDI 2 receiver, through its public API. Note ids count up from 1 in the order
//! the notes are struck, and channels and keys are given as their numbers, a channel's from 0:
//! channel 9 is MIDI's Channel 10.
//!
//! Inert outside `assert_no_alloc`, so every test but the allocation one runs as usual.

mod active_sensing;
mod chase;
mod checkpoint;
mod controllers;
mod destinations;
mod effects;
mod exclusive;
mod keys;
mod level;
mod modes;
mod no_alloc;
mod profile_3gpp;
mod programs;
mod protocol;
mod rebuild;
mod returns;
mod rhythm;
mod successor;
mod system;

use core::num::NonZeroUsize;

use tutti_general_midi::INITIAL_VALUES;
use tutti_general_midi::channel::{PERCUSSION_BANK, Role, SOUND_SET_BANK};
use tutti_general_midi::receiver::{Config, GeneralMidi, InitializedMode, Level2};
use tutti_general_midi::receiver::{Modes, Receiver};
use tutti_general_midi::system_message::Status;
use tutti_midi_receiver as channel_voice;
use tutti_midi_receiver::ChannelSettings;
use tutti_midi_set::Set;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::receiver::{self as midi1, Overlap};
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::Group;
use tutti_ump::midi2::{Bank, BendValue, ChannelVoice, ControlValue, Velocity};
use tutti_units::{Losses, Semitones};
use tutti_universal_sysex::device_control;
use tutti_universal_sysex::tuning::Capacity;
use tutti_universal_sysex::{Addressed, DeviceId, Recipient, Universal, gm, universal};

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const ALL: Recipient = Recipient::AllCall;
const OWN: Recipient = Recipient::Device(DeviceId::DEFAULT);

/// An exclusively General MIDI 2 device with room for 64 notes.
fn config() -> Config {
    Config::new(
        NonZeroUsize::new(64).unwrap(),
        Semitones::new(48.0),
        Capacity::DEFAULT,
    )
}

/// A device whose own mode has no Rhythm Channel, a 12 semitone bend, and Mono channels when
/// `mono`.
fn own_mode(mono: bool) -> Config {
    let mut mode = InitializedMode::general_midi_2();
    mode.initial_values = mode
        .initial_values
        .with_pitch_bend_sensitivity(Semitones::new(12.0));
    mode.mono = mono;
    mode.rhythm_channels = Set::EMPTY;
    config().with_modes(Modes::OwnAndGeneralMidi(mode, GeneralMidi::default()))
}

/// Channels 10 and 11 as Rhythm Channels from the start, in Mono when `mono`.
fn two_rhythm_channels(mono: bool) -> Config {
    let mut mode = InitializedMode::general_midi_2();
    mode.mono = mono;
    mode.rhythm_channels = [9, 10].into_iter().map(channel).collect();
    config().with_modes(Modes::OwnAndGeneralMidi(mode, GeneralMidi::default()))
}

/// A device with General MIDI's rules from power-up and settings of its own: a 12 semitone
/// bend, drums on Channel 10 and program 5, which its channels do not start with.
fn own_start() -> Config {
    let mut mode = InitializedMode::general_midi_2();
    mode.initial_values = mode
        .initial_values
        .with_pitch_bend_sensitivity(Semitones::new(12.0))
        .with_program(channel_voice::Program {
            bank: None,
            number: U7::new(5).unwrap(),
        });
    config().with_modes(Modes::GeneralMidiWithOwnStart(mode, GeneralMidi::default()))
}

fn channel(number: u8) -> MidiChannel {
    MidiChannel::new(number).unwrap()
}

fn key(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

fn u7(value: u8) -> U7 {
    U7::new(value).unwrap()
}

fn note_on(number: u8) -> ChannelVoice {
    ChannelVoice::note_on(key(number), Velocity::CENTER)
}

fn note_off(number: u8) -> ChannelVoice {
    ChannelVoice::note_off(key(number), Velocity::CENTER)
}

/// A Control Change at the 7-bit `value`.
fn control_change(controller: u8, value: u8) -> ChannelVoice {
    ChannelVoice::control_change(
        ControllerNumber::new(controller).unwrap(),
        ControlValue::new(u32::from(value) << 25),
    )
}

fn registered(rpn: Rpn, value: u32) -> ChannelVoice {
    ChannelVoice::RegisteredController {
        controller: rpn,
        value: ControlValue::new(value),
    }
}

fn bend(value: u32) -> ChannelVoice {
    ChannelVoice::PitchBend(BendValue::new(value))
}

fn program_change(program: u8, bank: Option<U7>) -> ChannelVoice {
    ChannelVoice::ProgramChange {
        program: u7(program),
        bank: bank.map(|msb| Bank { msb, lsb: U7::MIN }),
    }
}

fn device_message(message: device_control::Message) -> Universal {
    Universal::RealTime(universal::RealTime::DeviceControl(message))
}

fn coarse_tuning(msb: u8) -> Universal {
    device_message(device_control::Message::MasterCoarseTuning(u7(msb)))
}

fn volume(value: u16) -> Universal {
    device_message(device_control::Message::MasterVolume(
        U14::new(value).unwrap(),
    ))
}

fn general_midi(mode: gm::Mode) -> Universal {
    Universal::NonRealTime(universal::NonRealTime::GeneralMidi(mode))
}

/// What a call asked of the instrument.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    ChannelVoice(channel_voice::Event<u32>),
    Role { channel: MidiChannel, role: Role },
    Reset(Status),
}

/// Takes what the last call asked: the roles it changed, its events, and a reset, which says the
/// roles it returned itself.
fn asked(receiver: &mut Receiver<u32>) -> Vec<Event> {
    let changes = receiver.take_changes();
    let mut asked: Vec<Event> = changes
        .roles
        .into_iter()
        .filter(|_| !changes.status)
        .map(|channel| Event::Role {
            channel,
            role: receiver.role(channel),
        })
        .collect();
    asked.extend(core::iter::from_fn(|| receiver.next_event()).map(Event::ChannelVoice));
    if changes.status {
        asked.push(Event::Reset(receiver.status()));
    }
    asked
}

/// The note events among `events`.
/// What a Channel of General MIDI that plays `role` starts with: the initial values, on program
/// 0 of the role's bank.
fn general_midi_start(role: Role) -> ChannelSettings {
    let msb = match role {
        Role::Melody => SOUND_SET_BANK,
        Role::Rhythm => PERCUSSION_BANK,
    };
    INITIAL_VALUES.with_program(channel_voice::Program {
        bank: Some(Bank { msb, lsb: U7::MIN }),
        number: U7::MIN,
    })
}

fn notes(
    events: &[Event],
) -> Vec<midi1::Event<u32, channel_voice::NoteStart, channel_voice::NoteData>> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::ChannelVoice(channel_voice::Event::Note(note)) => Some(*note),
            _ => None,
        })
        .collect()
}

/// The ids released, in order.
fn released(events: &[Event]) -> Vec<u32> {
    notes(events)
        .into_iter()
        .filter_map(|event| match event {
            midi1::Event::Release { id, .. } => Some(id),
            _ => None,
        })
        .collect()
}

/// The channel pitches told, in order.
fn pitches(events: &[Event]) -> Vec<(u8, f64)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::ChannelVoice(channel_voice::Event::ChannelPitch {
                channel,
                channel_tuning,
                channel_bend,
            }) => Some((channel.get(), (*channel_tuning + *channel_bend).get())),
            _ => None,
        })
        .collect()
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
    fn send(&mut self, on: u8, message: ChannelVoice) -> Vec<Event> {
        let id = self.next;
        if matches!(message, ChannelVoice::NoteOn { .. }) {
            self.next += 1;
        }
        self.receiver.receive(channel(on), message, id, |mut keys| {
            keys.next_back().map(|key| key.id)
        });
        asked(&mut self.receiver)
    }

    /// What a call made on the device asks of the instrument.
    fn call(&mut self, call: impl FnOnce(&mut Receiver<u32>)) -> Vec<Event> {
        call(&mut self.receiver);
        asked(&mut self.receiver)
    }

    /// Strikes `number` on channel `on` and returns the note's id.
    fn strike(&mut self, on: u8, number: u8) -> u32 {
        let id = self.next;
        self.send(on, note_on(number));
        id
    }

    /// The ids a Note Off of `number` on channel `on` releases.
    fn lift(&mut self, on: u8, number: u8) -> Vec<u32> {
        released(&self.send(on, note_off(number)))
    }

    /// Makes channel `on` a Rhythm Channel with the Drum Set `program`, or changes its set.
    fn drum_set(&mut self, on: u8, program: u8) -> Vec<Event> {
        self.send(on, program_change(program, Some(PERCUSSION_BANK)))
    }

    /// Reads a Universal message sent to `to`.
    fn universal(&mut self, to: Recipient, message: Universal) -> Vec<Event> {
        self.receiver.receive_universal(Addressed {
            device_id: to,
            message,
        });
        asked(&mut self.receiver)
    }

    fn state(&self, on: u8) -> tutti_midi_receiver::ChannelSettings {
        *self
            .receiver
            .universal_receiver()
            .channel_voice_receiver()
            .channel(channel(on))
    }

    fn items(&self, on: u8) -> tutti_midi_receiver::Channel {
        self.receiver
            .universal_receiver()
            .channel_voice_receiver()
            .items(channel(on))
    }

    fn channel_notes(&self) -> &midi1::Receiver<u32, channel_voice::NoteData> {
        self.receiver
            .universal_receiver()
            .channel_voice_receiver()
            .channel_notes()
    }

    /// The pitch of note `id` as a note number.
    fn pitch(&self, id: u32) -> Option<f64> {
        self.receiver
            .universal_receiver()
            .channel_voice_receiver()
            .pitch(id)
            .map(Semitones::get)
    }

    fn channel_pitch(&self, on: u8) -> f64 {
        self.receiver
            .universal_receiver()
            .channel_voice_receiver()
            .channel_pitch(channel(on))
            .get()
    }

    /// The Master volumes, `[all-call, own]`.
    fn volumes(&self) -> [u16; 2] {
        self.receiver
            .universal_receiver()
            .master()
            .volumes()
            .map(U14::get)
    }
}

/// An exclusively General MIDI device of `level`.
fn only(level: GeneralMidi) -> Config {
    config().with_modes(Modes::GeneralMidi(level))
}
