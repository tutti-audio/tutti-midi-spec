//! The receiver of the channel notes, through its public API. Note ids count up from 1 in the
//! order the notes are struck, and channels and keys are given as their numbers.
//!
//! Inert outside `assert_no_alloc`, so every test but the allocation one runs as usual.

mod channel;
mod chase;
mod checkpoint;
mod coarse_tuning;
mod events;
mod items;
mod managed_random;
mod manager;
mod master_tuning;
mod no_alloc;
mod notes;
mod paced;
mod parameters;
mod pedals;
mod per_note;
mod record;
mod report;
mod soundfont;
mod start;
mod three_dimensional_sound;
mod translate;
mod wire;

use core::num::NonZeroUsize;

use tutti_midi_receiver::ChannelSettings;
use tutti_midi_receiver::{Config, Event, NoteData, Receiver};
use tutti_midi_receiver::{NoteControl, NoteEvent, NotePitch, NoteStart};
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Rpn;
use tutti_midi1::receiver as midi1;
use tutti_midi1::{MidiChannel, U7};
use tutti_ump::Group;
use tutti_ump::midi2::{Attribute, BendValue, ChannelVoice, ControlValue, Velocity};
use tutti_units::{Cents, Semitones};

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

/// The velocity of every Note On and Note Off the rig sends.
const DATA: NoteData = NoteData {
    velocity: Velocity::CENTER,
    attribute: Attribute::NoAttributeData,
};

const INITIAL: ChannelSettings = ChannelSettings::DEFAULT;

/// Room for 16 notes, every Channel polyphonic, a per-note bend of 48 semitones.
const POLY: Config = Config::new(midi1::Config::new(NonZeroUsize::new(16).unwrap()), INITIAL);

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
        data: NoteStart {
            velocity: DATA.velocity,
            attribute: DATA.attribute,
            pitch: NotePitch {
                key: Semitones::new(f64::from(number)),
                per_note_bend: Semitones::new(0.0),
                channel_tuning: Semitones::new(0.0),
                channel_bend: Semitones::new(0.0),
            },
            pressure: ControlValue::MIN,
        },
        glide_from: None,
        portamento_source: None,
    }))
}

/// The release of note `id` by its Note Off.
fn release(id: u32) -> Event<u32> {
    Event::Note(midi1::Event::Release {
        id,
        data: Some(DATA),
    })
}

/// The release of note `id`, which had no Note Off.
fn release_without_note_off(id: u32) -> Event<u32> {
    Event::Note(midi1::Event::Release { id, data: None })
}

/// The notes `events` tell a value of their own, in a start or after it.
fn controlled(events: &[Event<u32>]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::PerNote(NoteEvent::Control { id, .. }) => Some(*id),
            Event::Note(
                midi1::Event::Start(note)
                | midi1::Event::Retarget { to: note, .. }
                | midi1::Event::Retrigger { to: note, .. },
            ) => {
                let start = note.data;
                let plain = f64::from(note.key.get());
                let apart = start.pitch.key.get() != plain
                    || start.pitch.per_note_bend.get() != 0.0
                    || start.pressure != ControlValue::MIN;
                apart.then_some(note.id)
            }
            _ => None,
        })
        .collect()
}

/// The pitches the notes were told, as note numbers, without their channels': what a start
/// gives apart from the plain key, and each change after it.
fn note_pitches(events: &[Event<u32>]) -> Vec<(u32, f64)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::PerNote(NoteEvent::Control {
                id,
                control: NoteControl::Pitch { key, per_note_bend },
                ..
            }) => Some((*id, (*key + *per_note_bend).get())),
            Event::Note(
                midi1::Event::Start(note)
                | midi1::Event::Retarget { to: note, .. }
                | midi1::Event::Retrigger { to: note, .. },
            ) => {
                let pitch = note.data.pitch;
                let plain = f64::from(note.key.get());
                let apart = pitch.key.get() != plain || pitch.per_note_bend.get() != 0.0;
                apart.then(|| (note.id, (pitch.key + pitch.per_note_bend).get()))
            }
            _ => None,
        })
        .collect()
}

/// The channel pitches that moved, as channel numbers and semitones.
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

    /// Reads `message` on channel `on`. A Note On takes the next id, and the last-struck key
    /// returns to a Mono channel.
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

    /// The pitch of the sounding note `id`.
    fn pitch(&self, id: u32) -> Option<f64> {
        self.receiver.pitch(id).map(Semitones::get)
    }

    fn channel_pitch(&self, on: u8) -> f64 {
        self.receiver.channel_pitch(channel(on)).get()
    }
}

/// A seeded generator of the random streams.
struct SplitMix64(u64);

impl SplitMix64 {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut bits = self.0;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (bits ^ (bits >> 31)) % bound
    }
}
