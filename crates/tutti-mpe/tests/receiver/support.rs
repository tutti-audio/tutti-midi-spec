//! A receiver fed as a wire would feed it, with channels and notes by number.

use core::num::NonZeroUsize;

use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_mpe::Zones;
use tutti_mpe::receiver::{Event, Receiver, Scope};
use tutti_ump::Group;
use tutti_ump::midi2::{Attribute, ChannelVoice};

pub(crate) type Mpe = Receiver<u32, Zones>;

/// The channel the specification numbers `number`, 1 to 16.
pub(crate) fn channel(number: u8) -> MidiChannel {
    MidiChannel::new(number - 1).unwrap()
}

pub(crate) fn key(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

pub(crate) fn u7(value: u8) -> U7 {
    U7::new(value).unwrap()
}

pub(crate) fn control_change(controller: u8, value: u8) -> channel_voice::Message {
    channel_voice::Message::ControlChange {
        controller: ControllerNumber::new(controller).unwrap(),
        value: u7(value),
    }
}

pub(crate) fn pitch_bend(value: u16) -> channel_voice::Message {
    channel_voice::Message::PitchBend(U14::new(value).unwrap())
}

pub(crate) fn pressure(value: u8) -> channel_voice::Message {
    channel_voice::Message::ChannelPressure(u7(value))
}

/// Feeds a MIDI 1.0 message of channel `on` through the receiver, and returns what it did.
pub(crate) fn feed(
    receiver: &mut Mpe,
    on: u8,
    message: channel_voice::Message,
) -> (Option<Scope>, Vec<Event<u32>>) {
    match receiver.translate(channel(on), message) {
        Some(voice) => feed_voice(receiver, on, voice),
        None => (None, Vec::new()),
    }
}

pub(crate) fn feed_voice(
    receiver: &mut Mpe,
    on: u8,
    voice: ChannelVoice,
) -> (Option<Scope>, Vec<Event<u32>>) {
    let received = receiver.receive(channel(on), voice);
    (received.scope, received.events.to_vec())
}

/// Sends the MPE Configuration Message: `[Bn 65 00] [Bn 64 06] [Bn 06 members]`.
pub(crate) fn configure(receiver: &mut Mpe, manager: u8, members: u8) -> Vec<Event<u32>> {
    let mut events = Vec::new();
    for message in [
        control_change(101, 0),
        control_change(100, 6),
        control_change(6, members),
    ] {
        events.extend(feed(receiver, manager, message).1);
    }
    events
}

/// Sends RPN 0 with `semitones` on channel `on`, with no LSB.
pub(crate) fn sensitivity(receiver: &mut Mpe, on: u8, semitones: u8) -> Vec<Event<u32>> {
    let mut events = Vec::new();
    for message in [
        control_change(101, 0),
        control_change(100, 0),
        control_change(6, semitones),
    ] {
        events.extend(feed(receiver, on, message).1);
    }
    events
}

/// A receiver whose Lower Zone has Member Channels 2 to `members + 1`.
pub(crate) fn lower_zone(members: u8) -> Mpe {
    let mut receiver = Receiver::new(Group::MIN, NonZeroUsize::new(32).unwrap());
    configure(&mut receiver, 1, members);
    receiver
}

/// Starts note `id` of `number` on channel `on`.
pub(crate) fn start(receiver: &mut Mpe, on: u8, number: u8, id: u32) -> Vec<Event<u32>> {
    receiver
        .start(channel(on), key(number), Attribute::NoAttributeData, id)
        .events
        .to_vec()
}

pub(crate) fn release(receiver: &mut Mpe, on: u8, number: u8) -> Option<u32> {
    receiver.note_off(channel(on), key(number))
}

/// The pitch of note `id`, in semitones above note 0.
pub(crate) fn pitch(receiver: &Mpe, id: u32) -> f64 {
    receiver.expression(id).unwrap().pitch.to_semitones().get()
}

pub(crate) fn pressure_of(receiver: &Mpe, id: u32) -> u8 {
    receiver.expression(id).unwrap().pressure.to_u7().get()
}

pub(crate) fn timbre_of(receiver: &Mpe, id: u32) -> u8 {
    receiver.expression(id).unwrap().timbre.to_u7().get()
}

/// The ids `events` stop.
pub(crate) fn stopped(events: &[Event<u32>]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Stop(id) => Some(*id),
            _ => None,
        })
        .collect()
}

/// The ids `events` release.
pub(crate) fn released(events: &[Event<u32>]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Release(id) => Some(*id),
            _ => None,
        })
        .collect()
}

/// The numbers of the channels `events` reset.
pub(crate) fn reset_channels(events: &[Event<u32>]) -> Vec<u8> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::ResetControls(channel) => Some(channel.get() + 1),
            _ => None,
        })
        .collect()
}
