//! The channel note receiver, through its public API. Note ids count up from 1 in the order
//! the notes are struck, and every Note On and Note Off carries velocity 64.
//!
//! Inert outside `assert_no_alloc`, so every test but the allocation one runs as usual.

mod capacity;
mod checkpoint;
mod mono;
mod no_alloc;
mod omni;
mod pedals;
mod portamento;

use core::num::NonZeroUsize;

use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::receiver::{BasicChannels, Config, Event, KeysDown, Note, Overlap, Receiver};
use tutti_midi1::{MidiChannel, U7};

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

/// The velocity of every Note On and Note Off the rig sends.
const VELOCITY: U7 = U7::new(64).unwrap();

/// Room for 16 notes, every Channel polyphonic.
const POLY: Config = Config::new(NonZeroUsize::new(16).unwrap());

/// Every Channel in Mono, legato on overlap.
const LEGATO: Config = POLY.with_basic_channels(BasicChannels::Each { mono: true });

/// Every Channel in Mono, a new attack on overlap.
const MONO: Config = LEGATO.with_mono_overlap(Overlap::Retrigger);

fn channel(number: u8) -> MidiChannel {
    MidiChannel::new(number).unwrap()
}

fn key(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

/// The last-note choice of a key to return to.
fn last(mut keys: KeysDown<'_, u32, U7>) -> Option<u32> {
    keys.next_back().map(|key| key.id)
}

/// The note `id` as it is given a sound.
fn note(id: u32, on: u8, number: u8, glide_from: Option<u8>) -> Note<u32> {
    Note {
        id,
        channel: channel(on),
        key: key(number),
        velocity: VELOCITY,
        glide_from: glide_from.map(key),
    }
}

/// The start of note `id`, with no glide.
fn start(id: u32, on: u8, number: u8) -> Event<u32> {
    Event::Start(note(id, on, number, None))
}

/// The release of note `id` by its Note Off.
fn release(id: u32) -> Event<u32> {
    Event::Release {
        id,
        velocity: Some(VELOCITY),
    }
}

/// The release of note `id`, which had no Note Off.
fn release_without_note_off(id: u32) -> Event<u32> {
    Event::Release { id, velocity: None }
}

/// A receiver and the id its next note takes.
struct Rig {
    receiver: Receiver<u32>,
    next: u32,
}

impl Rig {
    fn new(config: Config) -> Self {
        Self {
            receiver: Receiver::new(config),
            next: 1,
        }
    }

    fn note_on(&mut self, on: u8, number: u8) -> Vec<Event<u32>> {
        let id = self.next;
        self.next += 1;
        self.receiver
            .note_on(channel(on), key(number), VELOCITY, id)
            .events
            .to_vec()
    }

    fn note_off(&mut self, on: u8, number: u8) -> Vec<Event<u32>> {
        self.receiver
            .note_off(channel(on), key(number), VELOCITY, last)
            .events
            .to_vec()
    }

    fn control_change(&mut self, on: u8, controller: u8, value: u8) -> Vec<Event<u32>> {
        self.receiver
            .control_change(
                channel(on),
                ControllerNumber::new(controller).unwrap(),
                U7::new(value).unwrap(),
            )
            .to_vec()
    }

    /// How many notes sound, releasing ones too.
    fn sounding(&self) -> usize {
        self.receiver.sounding_notes().count()
    }
}
