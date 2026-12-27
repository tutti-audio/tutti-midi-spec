//! The MPE Profile's zones (M2-120) on the General MIDI 2 receiver with MPE zones
//! (`tutti_general_midi::mpe`), over MIDI 2.0: which messages of a Manager and of a Member
//! Channel reach the note gate is the Profile's Table 15, not M1-100's.

use core::num::NonZeroUsize;

use tutti_general_midi::mpe::Receiver;
use tutti_general_midi::receiver::Config;
use tutti_midi_ci_profiles::mpe::{ChannelResponse, Zone, ZoneSet};
use tutti_midi_receiver::{self as channel_voice, Event};
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::receiver as midi1;
use tutti_midi1::{MidiChannel, U7};
use tutti_mpe::profile;
use tutti_mpe::zone::MemberCount;
use tutti_ump::Group;
use tutti_ump::midi2::{ChannelVoice, Velocity};
use tutti_units::Semitones;
use tutti_universal_sysex::tuning::Capacity;

type Profiled = Receiver<u32, ZoneSet<Zone>>;

/// The channel the specification numbers `number`, 1 to 16.
fn channel(number: u8) -> MidiChannel {
    MidiChannel::new(number - 1).unwrap()
}

fn key(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

/// A receiver with the Profile enabled on channels 1 to 8, polyphonic.
fn enabled() -> Profiled {
    let config = Config::new(
        NonZeroUsize::new(64).unwrap(),
        Semitones::new(48.0),
        Capacity::DEFAULT,
    );
    let mut receiver = Receiver::new(Group::MIN, config);
    let span = profile::Zone::new(channel(1), MemberCount::new(7).unwrap()).unwrap();
    let zone = Zone::new(span, Zone::DEFAULT_RANGE).with_response(ChannelResponse::Polyphonic);
    receiver.set_layout(Some(ZoneSet::single(zone)));
    receiver
}

fn send(receiver: &mut Profiled, on: u8, voice: ChannelVoice, id: u32) -> Vec<Event<u32>> {
    receiver.receive(channel(on), voice, id, |_| None);
    events(receiver)
}

fn events(receiver: &mut Profiled) -> Vec<Event<u32>> {
    core::iter::from_fn(|| receiver.next_event()).collect()
}

fn strike(receiver: &mut Profiled, on: u8, number: u8, id: u32) {
    let on_message = ChannelVoice::note_on(key(number), Velocity::CENTER);
    send(receiver, on, on_message, id);
}

fn lift(receiver: &mut Profiled, on: u8, number: u8) -> Vec<Event<u32>> {
    let off = ChannelVoice::note_off(key(number), Velocity::CENTER);
    send(receiver, on, off, 0)
}

fn control_change(controller: ControllerNumber, value: u8) -> ChannelVoice {
    ChannelVoice::control_change(controller, U7::new(value).unwrap().into())
}

fn note_events(
    events: &[Event<u32>],
) -> Vec<midi1::Event<u32, channel_voice::NoteStart, channel_voice::NoteData>> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Note(note) => Some(*note),
            _ => None,
        })
        .collect()
}

fn released(events: &[Event<u32>]) -> Vec<u32> {
    note_events(events)
        .into_iter()
        .filter_map(|event| match event {
            midi1::Event::Release { id, .. } => Some(id),
            _ => None,
        })
        .collect()
}

/// The damper of the Manager Channel keeps the Member Channels' notes, and one on a Member
/// Channel is ignored.
///
/// Spec: m2-120/4.1#2, m2-120/rx/manager-message-on-member
#[test]
fn the_damper_is_the_manager_channels() {
    let mut receiver = enabled();
    let damper = ControllerNumber::DAMPER_PEDAL;
    strike(&mut receiver, 2, 60, 1);
    send(&mut receiver, 2, control_change(damper, 127), 0);
    assert_eq!(released(&lift(&mut receiver, 2, 60)), [1]);
    // Its sound over, so General MIDI 2's re-damper cannot catch it again.
    receiver.end(1);
    send(&mut receiver, 1, control_change(damper, 127), 0);
    strike(&mut receiver, 3, 62, 2);
    assert_eq!(released(&lift(&mut receiver, 3, 62)), [] as [u32; 0]);
    let up = send(&mut receiver, 1, control_change(damper, 0), 0);
    assert_eq!(released(&up), [2]);
}

/// The Profile has a receiver answer All Notes Off and Reset All Controllers on the Manager
/// Channel alone, and each acts on the zone.
///
/// Spec: m2-120/4.7#4, m2-120/4.7#7
#[test]
fn all_notes_off_and_reset_are_taken_from_the_manager_channel() {
    let mut receiver = enabled();
    strike(&mut receiver, 2, 60, 1);
    strike(&mut receiver, 3, 62, 2);
    let off = control_change(ControllerNumber::ALL_NOTES_OFF, 0);
    assert_eq!(send(&mut receiver, 2, off, 0), []);
    assert_eq!(released(&send(&mut receiver, 1, off, 0)), [1, 2]);

    let damper = ControllerNumber::DAMPER_PEDAL;
    send(&mut receiver, 1, control_change(damper, 127), 0);
    strike(&mut receiver, 4, 64, 3);
    lift(&mut receiver, 4, 64);
    let reset = control_change(ControllerNumber::RESET_ALL_CONTROLLERS, 0);
    assert_eq!(released(&send(&mut receiver, 4, reset, 0)), [] as [u32; 0]);
    assert!(released(&send(&mut receiver, 1, reset, 0)).contains(&3));
}

/// Turning the Profile off stops the zone's notes, and its channels are conventional again.
///
/// Spec: m2-120/3.3#1
#[test]
fn turning_the_profile_off_stops_the_zones_notes() {
    let mut receiver = enabled();
    strike(&mut receiver, 2, 60, 1);
    receiver.set_layout(None);
    assert_eq!(note_events(&events(&mut receiver)), [midi1::Event::Stop(1)]);
    strike(&mut receiver, 2, 60, 2);
    let bend = ChannelVoice::PitchBend(tutti_ump::midi2::BendValue::MAX);
    send(&mut receiver, 2, bend, 0);
    // The note is bent by its own channel alone, by the General MIDI 2 sensitivity.
    let notes = receiver
        .general_midi()
        .universal_receiver()
        .channel_voice_receiver();
    assert_eq!(notes.pitch(2), Some(Semitones::new(62.0)));
}
