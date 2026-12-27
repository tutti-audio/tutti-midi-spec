//! A receiver fed as a wire would feed it.

use core::num::NonZeroUsize;

use tutti_general_midi::mpe::Receiver;
use tutti_general_midi::receiver::Config;
use tutti_general_midi::receiver::{GeneralMidi, InitializedMode, Modes};
use tutti_midi_receiver as plain_channel_voice;
use tutti_midi_receiver::{Channel, ChannelSettings, ItemSet};
use tutti_midi_receiver::{Event, NoteControl, NoteEvent};
use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::receiver as midi1;
use tutti_midi1::receiver::PedalsAndModes;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_mpe::{Layout, Zones};
use tutti_ump::Group;
use tutti_ump::Message;
use tutti_ump::midi2::{ChannelVoice, ControlValue, RegisteredPerNoteController};
use tutti_units::Semitones;
use tutti_universal_sysex::controller_destination_setting::ControlChange;
use tutti_universal_sysex::tuning::Capacity;
use tutti_universal_sysex::{Addressed, DeviceId, Recipient, Universal, universal};

/// An instrument that takes MPE and is not a General MIDI device.
pub(crate) fn config() -> Config {
    general_midi().with_modes(Modes::Own(InitializedMode::PLAIN, PedalsAndModes::Apply))
}

/// [`config`] for a device that routes: one with General MIDI that was told no GM System On.
pub(crate) fn routing_config() -> Config {
    general_midi().with_modes(Modes::OwnAndGeneralMidi(
        InitializedMode::PLAIN,
        GeneralMidi::default(),
    ))
}

/// A General MIDI 2 device that takes MPE.
pub(crate) fn general_midi() -> Config {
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

/// What a note of a zone has, as a voice would read it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Expression {
    pub(crate) pitch: Semitones,
    pub(crate) pressure: ControlValue,
    pub(crate) timbre: ControlValue,
}

/// What these tests read of a receiver, through its public API.
pub(crate) trait Reading {
    /// Every event of the last call.
    fn events(&mut self) -> Vec<Event<u32>>;

    /// Reads `voice` on `on` and returns what to do.
    fn read(&mut self, on: MidiChannel, voice: ChannelVoice, id: u32) -> Vec<Event<u32>>;

    fn notes(&self) -> &plain_channel_voice::Receiver<u32>;

    /// The channel of note `id`, where it is a zone's.
    fn zone_channel(&self, id: u32) -> Option<MidiChannel>;

    fn pitch(&self, id: u32) -> Option<Semitones> {
        self.notes().pitch(id)
    }

    fn expression(&self, id: u32) -> Option<Expression> {
        self.zone_channel(id)?;
        let knob = RegisteredPerNoteController::SoundController5;
        let timbre = self
            .notes()
            .note_values(id)
            .find_map(|control| match control {
                NoteControl::Registered(of, value) if of == knob => Some(value),
                _ => None,
            });
        Some(Expression {
            pitch: self.notes().pitch(id)?,
            pressure: self.notes().note_pressure(id)?,
            timbre: timbre?,
        })
    }

    /// The routed Control Change of the channel of note `id` of a zone, a routed CC 74 where the
    /// note's two channels put it.
    fn routed_control(&self, id: u32) -> Option<ControlChange>;
}

impl<L: Layout> Reading for Receiver<u32, L> {
    fn events(&mut self) -> Vec<Event<u32>> {
        core::iter::from_fn(|| self.next_event()).collect()
    }

    fn read(&mut self, on: MidiChannel, voice: ChannelVoice, id: u32) -> Vec<Event<u32>> {
        self.receive(on, voice, id, |mut keys| keys.next_back().map(|key| key.id));
        self.events()
    }

    fn notes(&self) -> &plain_channel_voice::Receiver<u32> {
        self.general_midi()
            .universal_receiver()
            .channel_voice_receiver()
    }

    fn zone_channel(&self, id: u32) -> Option<MidiChannel> {
        let mut sounding = Reading::notes(self).channel_notes().sounding_notes();
        let (_, on, _) = sounding.find(|note| note.0 == id)?;
        let zones: L = self.layout()?;
        zones.manager_of(on).map(|_| on)
    }

    fn routed_control(&self, id: u32) -> Option<ControlChange> {
        let channel = self.zone_channel(id)?;
        let mut routed = self
            .general_midi()
            .universal_receiver()
            .controller_destinations(channel)
            .control_change?;
        if routed.controller.get() == ControllerNumber::SOUND_CONTROLLER_5.get() {
            routed.position = Reading::notes(self).note_routed_timbre(id)?;
        }
        Some(routed)
    }
}

/// The note events among `events`.
pub(crate) fn note_events(
    events: &[Event<u32>],
) -> Vec<midi1::Event<u32, plain_channel_voice::NoteStart, plain_channel_voice::NoteData>> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Note(note) => Some(*note),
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

/// A receiver and the id its next note takes.
pub(crate) struct Rig<L = Zones> {
    pub(crate) receiver: Receiver<u32, L>,
    next: u32,
}

impl<L: Layout> Rig<L> {
    /// Built with `layout` for its initialized layout.
    pub(crate) fn initialized(config: Config, layout: Option<L>) -> Self {
        Self {
            receiver: Receiver::<u32, L>::new(Group::MIN, config).with_initialized_layout(layout),
            next: 1,
        }
    }

    /// Feeds `target` the chase of this receiver, as a target reads it.
    pub(crate) fn feed_chase(&self, target: &mut Rig<L>) {
        let mut reader = universal::Reader::new(tutti_ump::Group::MIN, DeviceId::DEFAULT);
        self.receiver.chase(|ump| {
            if let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() {
                target.receiver.receive(address.channel, voice, 0, |_| None);
            } else if let Some(universal::Received::Message(heard)) = reader.push(ump) {
                target.receiver.receive_universal(heard);
            }
        });
    }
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
        Self::zoned(config(), members)
    }

    /// [`lower_zone`](Self::lower_zone) of a device that routes.
    pub(crate) fn routing_zone(members: u8) -> Self {
        Self::zoned(routing_config(), members)
    }

    /// [`lower_zone`](Self::lower_zone) of a General MIDI 2 device.
    pub(crate) fn general_midi_zone(members: u8) -> Self {
        Self::zoned(general_midi(), members)
    }

    fn zoned(config: Config, members: u8) -> Self {
        let mut rig = Self::new(config);
        rig.configure(0, members);
        rig
    }

    /// A receiver built with `config`, fed the chase of this one.
    pub(crate) fn successor(&self, config: Config) -> Rig {
        let mut successor = Rig::new(config);
        self.feed_chase(&mut successor);
        successor
    }
}

impl<L: Layout> Rig<L> {
    /// Reads `message` on channel `on`. A Note On takes the next id.
    pub(crate) fn send(&mut self, on: u8, message: channel_voice::Message) -> Vec<Event<u32>> {
        let Some(voice) = self.receiver.translate(channel(on), message) else {
            return Vec::new();
        };
        let id = self.next;
        if matches!(message, channel_voice::Message::NoteOn { .. }) {
            self.next += 1;
        }
        self.receiver.read(channel(on), voice, id)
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
        self.receiver.receive_universal(universal(message));
        self.receiver.events()
    }

    pub(crate) fn pitch(&self, id: u32) -> Option<f64> {
        Reading::pitch(&self.receiver, id).map(Semitones::get)
    }

    /// Whether note `id` of a zone sounds.
    pub(crate) fn zone_note(&self, id: u32) -> bool {
        self.receiver.zone_channel(id).is_some()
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
