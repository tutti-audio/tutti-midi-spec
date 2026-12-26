//! A receiver fed as a wire would feed it.

use core::num::NonZeroUsize;

use tutti_general_midi::mpe::{Event, Receiver};
use tutti_general_midi::receiver::{Config, Event as Plain};
use tutti_midi_receiver as plain_channel_voice;
use tutti_midi_receiver::{Channel, ChannelSettings, ItemSet};
use tutti_midi_receiver::{NoteControl, NoteEvent};
use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::receiver as midi1;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::Group;
use tutti_units::Semitones;
use tutti_universal_sysex::tuning::Capacity;
use tutti_universal_sysex::{Addressed, DeviceId, Recipient, Universal, universal};

pub(crate) fn config() -> Config {
    Config::new(
        NonZeroUsize::new(64).unwrap(),
        Semitones::new(48.0),
        Capacity::DEFAULT,
    )
}

pub(crate) fn channel(number: u8) -> MidiChannel {
    MidiChannel::new(number).unwrap()
}

pub(crate) fn key(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

pub(crate) fn u7(value: u8) -> U7 {
    U7::new(value).unwrap()
}

pub(crate) fn note_on(number: u8) -> channel_voice::Message {
    channel_voice::Message::NoteOn {
        note: key(number),
        velocity: u7(100),
    }
}

pub(crate) fn note_off(number: u8) -> channel_voice::Message {
    channel_voice::Message::NoteOff {
        note: key(number),
        velocity: u7(64),
    }
}

pub(crate) fn control_change(controller: u8, value: u8) -> channel_voice::Message {
    channel_voice::Message::ControlChange {
        controller: ControllerNumber::new(controller).unwrap(),
        value: u7(value),
    }
}

/// A Pitch Bend: 0x0000 is all the way down, 0x2000 none and 0x3FFF all the way up.
pub(crate) fn bend(value: u16) -> channel_voice::Message {
    channel_voice::Message::PitchBend(U14::new(value).unwrap())
}

pub(crate) fn pressure(value: u8) -> channel_voice::Message {
    channel_voice::Message::ChannelPressure(u7(value))
}

pub(crate) fn universal(message: Universal) -> Addressed {
    Addressed {
        device_id: Recipient::Device(DeviceId::DEFAULT),
        message,
    }
}

pub(crate) fn real_time(message: tutti_universal_sysex::device_control::Message) -> Universal {
    Universal::RealTime(universal::RealTime::DeviceControl(message))
}

/// The note events among `events`.
pub(crate) fn note_events(
    events: &[Event<u32>],
) -> Vec<midi1::Event<u32, plain_channel_voice::NoteStart, plain_channel_voice::NoteData>> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::GeneralMidi(Plain::ChannelVoice(plain_channel_voice::Event::Note(note))) => {
                Some(*note)
            }
            _ => None,
        })
        .collect()
}

/// The ids released, in order.
pub(crate) fn released(events: &[Event<u32>]) -> Vec<u32> {
    note_events(events)
        .into_iter()
        .filter_map(|event| match event {
            midi1::Event::Release { id, .. } => Some(id),
            _ => None,
        })
        .collect()
}

/// The ids stopped, in order.
pub(crate) fn stopped(events: &[Event<u32>]) -> Vec<u32> {
    note_events(events)
        .into_iter()
        .filter_map(|event| match event {
            midi1::Event::Stop(id) => Some(id),
            _ => None,
        })
        .collect()
}

/// The pitches told of notes, `(id, note number)`, in order, without what tunes their
/// channels: what a start gives apart from the plain key, and each change after it.
pub(crate) fn pitches(events: &[Event<u32>]) -> Vec<(u32, f64)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Expression(NoteEvent::Control {
                id,
                control: NoteControl::Pitch { key, per_note_bend },
                ..
            }) => Some((*id, (*key + *per_note_bend).get())),
            Event::GeneralMidi(Plain::ChannelVoice(plain_channel_voice::Event::Note(
                midi1::Event::Start(note)
                | midi1::Event::Retarget { to: note, .. }
                | midi1::Event::Retrigger { to: note, .. },
            ))) => {
                let pitch = note.data.pitch;
                let plain = f64::from(note.key.get());
                let apart = pitch.key.get() != plain || pitch.per_note_bend.get() != 0.0;
                apart.then(|| (note.id, (pitch.key + pitch.per_note_bend).get()))
            }
            _ => None,
        })
        .collect()
}

/// A receiver and the id its next note takes.
pub(crate) struct Rig {
    pub(crate) receiver: Receiver<u32>,
    next: u32,
}

impl Rig {
    /// In no zone.
    pub(crate) fn new(config: Config) -> Self {
        Self {
            receiver: Receiver::new(Group::MIN, config),
            next: 1,
        }
    }

    /// With the Lower Zone of Member Channels 1 to `members`, configured as a wire would.
    pub(crate) fn lower_zone(members: u8) -> Self {
        let mut rig = Self::new(config());
        rig.configure(0, members);
        rig
    }

    /// Reads `message` on channel `on`. A Note On takes the next id.
    pub(crate) fn send(&mut self, on: u8, message: channel_voice::Message) -> Vec<Event<u32>> {
        let Some(voice) = self.receiver.translate(channel(on), message) else {
            return Vec::new();
        };
        let id = self.next;
        if matches!(message, channel_voice::Message::NoteOn { .. }) {
            self.next += 1;
        }
        self.receiver
            .receive(channel(on), voice, id, |mut keys| {
                keys.next_back().map(|key| key.id)
            })
            .events
            .to_vec()
    }

    /// Sends the MPE Configuration Message on channel `manager`.
    pub(crate) fn configure(&mut self, manager: u8, members: u8) -> Vec<Event<u32>> {
        self.registered(manager, 6, members)
    }

    /// Sends RPN 0/`number` with the Data Entry MSB `value` on channel `on`.
    pub(crate) fn registered(&mut self, on: u8, number: u8, value: u8) -> Vec<Event<u32>> {
        let mut events = Vec::new();
        for message in [
            control_change(101, 0),
            control_change(100, number),
            control_change(6, value),
        ] {
            events.extend(self.send(on, message));
        }
        events
    }

    /// Strikes `number` on channel `on` and returns the note's id.
    pub(crate) fn strike(&mut self, on: u8, number: u8) -> u32 {
        let id = self.next;
        self.send(on, note_on(number));
        id
    }

    /// The ids a Note Off of `number` on channel `on` releases.
    pub(crate) fn lift(&mut self, on: u8, number: u8) -> Vec<u32> {
        released(&self.send(on, note_off(number)))
    }

    pub(crate) fn universal(&mut self, message: Universal) -> Vec<Event<u32>> {
        self.receiver
            .receive_universal(universal(message))
            .events
            .to_vec()
    }

    pub(crate) fn pitch(&self, id: u32) -> Option<f64> {
        self.receiver.pitch(id).map(Semitones::get)
    }

    /// The pressure and third dimension of note `id`, as 7-bit values.
    pub(crate) fn pressure_and_timbre(&self, id: u32) -> Option<(u8, u8)> {
        self.receiver
            .expression(id)
            .map(|values| (values.pressure.to_u7().get(), values.timbre.to_u7().get()))
    }

    /// The items of channel `on` of `self` that differ from `other`'s channel `from`. A
    /// successor is told settings, not the numbers only a controller read gives back.
    pub(crate) fn differs(&self, on: u8, other: &Self, from: u8) -> ItemSet {
        self.items(on).differences(&other.items(from))
    }

    fn items(&self, on: u8) -> Channel {
        self.receiver
            .general_midi()
            .universal_receiver()
            .channel_voice_receiver()
            .items(channel(on))
    }

    /// The controllers the General MIDI 2 receiver keeps of channel `on`.
    pub(crate) fn state(&self, on: u8) -> ChannelSettings {
        *self
            .receiver
            .general_midi()
            .universal_receiver()
            .channel_voice_receiver()
            .channel(channel(on))
    }

    pub(crate) fn channel_notes(&self) -> &midi1::Receiver<u32, plain_channel_voice::NoteData> {
        self.receiver
            .general_midi()
            .universal_receiver()
            .channel_voice_receiver()
            .channel_notes()
    }
}
