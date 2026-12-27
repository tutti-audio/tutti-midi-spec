//! The channel note receiver, through its public API. Note ids count up from 1 in the order
//! the notes are struck, and every Note On and Note Off carries velocity 64.
//!
//! Inert outside `assert_no_alloc`, so every test but the allocation one runs as usual.

mod capacity;
mod checkpoint;
mod device;
mod mode4;
mod mono;
mod no_alloc;
mod omni;
mod pedals;
mod portamento;

use core::num::NonZeroUsize;

use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::receiver::{
    BasicChannels, Config, Event, KeysDown, Note, Overlap, PedalsAndModes, Receiver,
};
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
        data: VELOCITY,
        glide_from: glide_from.map(key),
        portamento_source: None,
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
        data: Some(VELOCITY),
    }
}

/// The release of note `id`, which had no Note Off.
fn release_without_note_off(id: u32) -> Event<u32> {
    Event::Release { id, data: None }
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

/// A copy gives the other channel every pedal, the mode and the glide source, and releases what a
/// raised pedal kept there.
#[test]
fn a_channel_copy_carries_pedals_mode_and_glide_source() {
    use ControllerNumber as Cc;

    let mut receiver = Receiver::<u32>::new(POLY);
    let (from, to) = (channel(0), channel(1));
    let pedals = [
        Cc::DAMPER_PEDAL,
        Cc::SOSTENUTO,
        Cc::SOFT_PEDAL,
        Cc::HOLD_2,
        Cc::PORTAMENTO_ON_OFF,
        Cc::LEGATO_FOOTSWITCH,
    ];
    for pedal in pedals {
        receiver.control_change(from, pedal, U7::MAX);
    }
    receiver.control_change(from, Cc::MONO_MODE_ON, U7::new(1).unwrap());
    receiver.control_change(from, Cc::PORTAMENTO_CONTROL, U7::new(48).unwrap());

    receiver.copy_channel(from, to);

    assert!(receiver.is_damper_down(to));
    assert!(receiver.is_sostenuto_down(to));
    assert!(receiver.is_soft_down(to));
    assert!(receiver.is_hold_2_down(to));
    assert!(receiver.is_portamento_on(to));
    assert!(receiver.is_legato_on(to));
    assert_eq!(
        receiver.mode(to),
        tutti_midi1::channel_mode::Mode::OmniOffMono
    );
    assert_eq!(receiver.portamento_source(to), Some(key(48)));

    let mut receiver = Receiver::<u32>::new(POLY);
    receiver.control_change(to, Cc::DAMPER_PEDAL, U7::MAX);
    receiver.note_on(to, key(60), VELOCITY, 7);
    receiver.note_off(to, key(60), VELOCITY, |_| Some(7));
    let events = receiver.copy_channel(from, to);
    assert_eq!(events, [release(7)]);
}

/// M2-101 9.4: a note is active while its key is down, also with no sound under a Mono note,
/// and while a pedal keeps it. A note in its release is not.
#[test]
fn a_note_is_active_until_it_releases() {
    let active =
        |rig: &Rig| -> Vec<u32> { rig.receiver.active_notes().map(|(_, key)| key.id).collect() };
    let mut rig = Rig::new(MONO);
    rig.note_on(0, 60);
    rig.note_on(0, 64);
    assert_eq!(active(&rig), [1, 2], "the key under the Mono one is down");

    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    rig.control_change(0, 64, 127);
    rig.note_on(0, 64);
    rig.note_off(0, 60);
    rig.note_off(0, 64);
    assert_eq!(active(&rig), [1, 2], "the pedal keeps both");
    rig.control_change(0, 64, 0);
    assert_eq!(active(&rig), [], "both release");
    assert_eq!(rig.sounding(), 2);
}
