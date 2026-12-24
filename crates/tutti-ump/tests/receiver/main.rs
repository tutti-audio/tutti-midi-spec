//! The receiver of the channel notes, through its public API. Note ids count up from 1 in the
//! order the notes are struck, and channels and keys are given as their numbers.
//!
//! Inert outside `assert_no_alloc`, so every test but the allocation one runs as usual.

mod channel;
mod chase;
mod checkpoint;
mod master_tuning;
mod no_alloc;
mod notes;
mod per_note;
mod soundfont;
mod translate;

use core::num::NonZeroUsize;

use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::receiver as midi1;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::Group;
use tutti_ump::controller_state::InitialValues;
use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Velocity};
use tutti_ump::per_note::{NoteControl, NoteEvent};
use tutti_ump::receiver::{Config, Event, NoteData, Receiver};
use tutti_units::{Cents, Semitones};

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

/// The velocity of every Note On and Note Off the rig sends.
const DATA: NoteData = NoteData {
    velocity: Velocity::CENTER,
    attribute: Attribute::NoAttributeData,
};

const INITIAL: InitialValues = InitialValues {
    volume: U7::new(100).unwrap(),
    pan: U7::new(64).unwrap(),
    expression: U7::MAX,
    reverb_send: U7::MIN,
    chorus_send: U7::MIN,
    bend_range: Semitones::new(2.0),
    modulation_range: Cents::new(50.0),
};

/// Room for 16 notes, every Channel polyphonic, a per-note bend of 48 semitones.
const POLY: Config = Config::new(
    midi1::Config::new(NonZeroUsize::new(16).unwrap()),
    INITIAL,
    Semitones::new(48.0),
);

fn channel(number: u8) -> MidiChannel {
    MidiChannel::new(number).unwrap()
}

fn key(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

fn note_on(number: u8) -> ChannelVoice {
    ChannelVoice::note_on(key(number), DATA.velocity)
}

fn note_off(number: u8) -> ChannelVoice {
    ChannelVoice::note_off(key(number), DATA.velocity)
}

fn control_change(controller: u8, value: u8) -> ChannelVoice {
    ChannelVoice::control_change(
        ControllerNumber::new(controller).unwrap(),
        ControlValue::new(u32::from(value) << 25),
    )
}

fn bend(word: u32) -> ChannelVoice {
    ChannelVoice::PitchBend(BendValue::new(word))
}

fn registered(index: u8, value: u32) -> ChannelVoice {
    ChannelVoice::RegisteredController {
        controller: Rpn::new(U7::MIN, U7::new(index).unwrap()),
        value: ControlValue::new(value),
    }
}

fn relative(index: u8, delta: i32) -> ChannelVoice {
    ChannelVoice::RelativeRegisteredController {
        controller: Rpn::new(U7::MIN, U7::new(index).unwrap()),
        data: delta,
    }
}

/// The start of note `id` on `on`.
fn start(id: u32, on: u8, number: u8) -> Event<u32> {
    Event::Note(midi1::Event::Start(midi1::Note {
        id,
        channel: channel(on),
        key: key(number),
        velocity: DATA,
        glide_from: None,
    }))
}

/// The release of note `id` by its Note Off.
fn release(id: u32) -> Event<u32> {
    Event::Note(midi1::Event::Release {
        id,
        velocity: Some(DATA),
    })
}

/// The release of note `id`, which had no Note Off.
fn release_without_note_off(id: u32) -> Event<u32> {
    Event::Note(midi1::Event::Release { id, velocity: None })
}

/// The notes a per-note value reached.
fn controlled(events: &[Event<u32>]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::PerNote(NoteEvent::Control { id, .. }) => Some(*id),
            _ => None,
        })
        .collect()
}

/// The pitches the notes were told, as note numbers.
fn note_pitches(events: &[Event<u32>]) -> Vec<(u32, f64)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::PerNote(NoteEvent::Control {
                id,
                control: NoteControl::Pitch(pitch),
                ..
            }) => Some((*id, pitch.to_semitones().get())),
            _ => None,
        })
        .collect()
}

/// The channel pitches that moved, as channel numbers and semitones.
fn channel_pitches(events: &[Event<u32>]) -> Vec<(u8, f64)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::ChannelPitch { channel, pitch } => Some((channel.get(), pitch.get())),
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

    /// Reads `message` on channel `on`. A Note On takes the next id, and the last-struck key
    /// returns to a Mono channel.
    fn send(&mut self, on: u8, message: ChannelVoice) -> Vec<Event<u32>> {
        let id = self.next;
        if matches!(message, ChannelVoice::NoteOn { .. }) {
            self.next += 1;
        }
        self.receiver
            .receive(channel(on), message, id, |mut keys| {
                keys.next_back().map(|key| key.id)
            })
            .events
            .to_vec()
    }

    /// The pitch of the sounding note `id`.
    fn pitch(&self, id: u32) -> Option<f64> {
        self.receiver.pitch(id).map(Semitones::get)
    }

    fn channel_pitch(&self, on: u8) -> f64 {
        self.receiver.channel_pitch(channel(on)).get()
    }
}
