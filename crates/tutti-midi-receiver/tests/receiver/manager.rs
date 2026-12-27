//! Channels with a Manager Channel: what a note has of the two (M1-100).

use tutti_midi_receiver::RoutedTimbre;
use tutti_midi1::U14;
use tutti_midi1::channel_voice::Message as Midi1;
use tutti_ump::midi2::RegisteredPerNoteController;

use super::*;

const MANAGER: u8 = 0;
const MEMBER: u8 = 1;
const OTHER: u8 = 2;

const TIMBRE: u8 = 74;
const DAMPER: u8 = 64;

/// Channel 1 as the Manager Channel of Channels 2 and 3, the Member Channels with a sensitivity
/// of 48 semitones and the Manager Channel with 2 (M1-100 section 2.2.5).
fn zone() -> Rig {
    let mut rig = Rig::new(POLY);
    for number in [MANAGER, MEMBER, OTHER] {
        rig.receiver
            .set_manager(channel(number), Some(channel(MANAGER)));
        let semitones = if number == MANAGER { 2 } else { 48 };
        rig.send(number, registered(0, semitones << 25));
    }
    rig
}

fn pressure(value: u32) -> ChannelVoice {
    ChannelVoice::ChannelPressure(ControlValue::new(value))
}

fn timbre(value: u32) -> ChannelVoice {
    let controller = ControllerNumber::new(TIMBRE).unwrap();
    ChannelVoice::control_change(controller, ControlValue::new(value))
}

/// The pressure note `id` is told last in `events`.
fn told_pressure(events: &[Event<u32>], id: u32) -> Option<u32> {
    events.iter().rev().find_map(|event| match *event {
        Event::PerNote(NoteEvent::Control {
            id: of,
            control: NoteControl::Pressure(value),
            ..
        }) if of == id => Some(value.get()),
        _ => None,
    })
}

/// The third dimension of note `id`.
fn timbre_of(rig: &Rig, id: u32) -> Option<u32> {
    let knob = RegisteredPerNoteController::SoundController5;
    rig.receiver
        .note_values(id)
        .find_map(|control| match control {
            NoteControl::Registered(of, value) if of == knob => Some(value.get()),
            _ => None,
        })
}

fn close(pitch: Option<f64>, to: f64) {
    let pitch = pitch.unwrap();
    assert!((pitch - to).abs() < 0.01, "{pitch}, not {to}");
}

/// M1-100 Appendix C.6: sensitivities of 2 and 48, the Manager Channel's bend at 16383 and the
/// Member Channel's at 9387, give 2 and 7 semitones, 9 together.
#[test]
fn the_two_bends_add() {
    let mut rig = zone();
    rig.send(MEMBER, note_on(60));
    for (on, value) in [(MANAGER, 16383), (MEMBER, 9387)] {
        let value = Midi1::PitchBend(U14::new(value).unwrap());
        let message = rig.receiver.translate(channel(on), value).unwrap();
        rig.send(on, message);
    }
    close(rig.pitch(1), 69.0);
    // The note's own part has all of it.
    let parts = rig.receiver.note_pitch(1).unwrap();
    close(Some(parts.per_note_bend.get()), 9.0);
    assert_eq!(parts.channel_bend, Semitones::new(0.0));
}

/// A note starts with the bend both channels already have (section 2.2.6).
#[test]
fn a_start_has_both_bends_and_the_pressure() {
    let mut rig = zone();
    rig.send(MANAGER, bend(u32::MAX));
    rig.send(MEMBER, bend(0));
    rig.send(MEMBER, pressure(0x4000_0000));
    let events = rig.send(MEMBER, note_on(60));
    let start = events.iter().find_map(|event| match event {
        Event::Note(midi1::Event::Start(note)) => Some(note.data),
        _ => None,
    });
    let start = start.unwrap();
    close(Some(start.pitch.per_note_bend.get()), 2.0 - 48.0);
    assert_eq!(start.pressure, ControlValue::new(0x4000_0000));
}

/// Sections 2.2.6 to 2.2.8: after its Note Off a note no longer follows its Member Channel, and
/// goes on following the Manager Channel.
#[test]
fn a_released_note_keeps_its_member_channels_values() {
    for damper in [false, true] {
        let mut rig = zone();
        if damper {
            rig.send(MANAGER, control_change(DAMPER, 127));
            rig.send(MEMBER, control_change(DAMPER, 127));
        }
        rig.send(MEMBER, note_on(60));
        rig.send(MEMBER, bend(u32::MAX));
        rig.send(MEMBER, pressure(0x6000_0000));
        rig.send(MEMBER, timbre(0xA000_0000));
        rig.send(MEMBER, note_off(60));

        let mut events = rig.send(MEMBER, bend(0));
        events.extend(rig.send(MEMBER, pressure(0xF000_0000)));
        events.extend(rig.send(MEMBER, timbre(0x1000_0000)));
        assert!(controlled(&events).is_empty(), "damper {damper}");
        close(rig.pitch(1), 108.0);
        assert_eq!(timbre_of(&rig, 1), Some(0xA000_0000));

        let events = rig.send(MANAGER, bend(0));
        close(note_pitches(&events).last().map(|&(_, pitch)| pitch), 106.0);
        close(rig.pitch(1), 106.0);
        let events = rig.send(MANAGER, pressure(0x7000_0000));
        assert_eq!(told_pressure(&events, 1), Some(0x7000_0000));
        rig.send(MANAGER, timbre(0x9000_0000));
        assert_eq!(timbre_of(&rig, 1), Some(0xB000_0000));
    }
}

/// Appendix D, Max for the pressure and Add for Control Change 74, which M1-100 leaves to the
/// maker.
#[test]
fn the_pressure_is_the_larger_and_the_third_dimension_an_offset() {
    let mut rig = zone();
    rig.send(MEMBER, note_on(60));
    rig.send(OTHER, note_on(62));
    let events = rig.send(MEMBER, pressure(0x6000_0000));
    assert_eq!(told_pressure(&events, 1), Some(0x6000_0000));
    assert_eq!(told_pressure(&events, 2), None);
    let events = rig.send(MANAGER, pressure(0x4000_0000));
    assert_eq!(told_pressure(&events, 1), None);
    assert_eq!(told_pressure(&events, 2), Some(0x4000_0000));

    rig.send(MEMBER, timbre(0xA000_0000));
    assert_eq!(timbre_of(&rig, 1), Some(0xA000_0000));
    assert_eq!(timbre_of(&rig, 2), Some(0x8000_0000));
    rig.send(MANAGER, timbre(0x7000_0000));
    assert_eq!(timbre_of(&rig, 1), Some(0x9000_0000));
    assert_eq!(timbre_of(&rig, 2), Some(0x7000_0000));
}

/// A Manager Channel's own note has its Poly Pressure and its Channel Pressure, the larger.
#[test]
fn a_note_of_the_manager_channel_has_its_own_channel_once() {
    let mut rig = zone();
    rig.send(MANAGER, note_on(60));
    rig.send(MANAGER, bend(u32::MAX));
    close(rig.pitch(1), 62.0);
    let value = ControlValue::new(0x5000_0000);
    let note = key(60);
    rig.send(MANAGER, ChannelVoice::PolyPressure { note, value });
    let events = rig.send(MANAGER, pressure(0x3000_0000));
    assert_eq!(told_pressure(&events, 1), None);
    let events = rig.send(MANAGER, pressure(0x7000_0000));
    assert_eq!(told_pressure(&events, 1), Some(0x7000_0000));
    // It goes on following its channel once released.
    rig.send(MANAGER, note_off(60));
    rig.send(MANAGER, bend(0));
    close(rig.pitch(1), 58.0);
}

/// The Pitch Control a routing gives follows each note's own pressure and position.
#[test]
fn routed_pitch_control_is_each_notes_own() {
    let mut rig = zone();
    for number in [MEMBER, OTHER] {
        let on = channel(number);
        rig.receiver
            .set_channel_pressure_pitch_control(on, Semitones::new(12.0));
    }
    rig.send(MEMBER, note_on(60));
    rig.send(MEMBER, pressure(u32::MAX));
    rig.send(MEMBER, note_off(60));
    rig.send(MEMBER, pressure(0));
    rig.send(OTHER, note_on(62));
    close(rig.pitch(1), 72.0);
    close(rig.pitch(2), 62.0);
    rig.send(MANAGER, pressure(u32::MAX));
    close(rig.pitch(2), 74.0);

    let routed = RoutedTimbre {
        pitch_at_full: Semitones::new(-2.0),
        position: ControlValue::MAX,
    };
    rig.receiver.set_routed_timbre(channel(OTHER), Some(routed));
    close(rig.pitch(2), 72.0);
    close(rig.pitch(1), 72.0);
    assert_eq!(rig.receiver.note_routed_timbre(1), None);
    assert_eq!(rig.receiver.note_routed_timbre(2), Some(ControlValue::MAX));
    rig.receiver.set_routed_timbre(channel(OTHER), None);
    close(rig.pitch(2), 74.0);
}

/// Given or taken while a note sounds, a Manager Channel tells the note what moves.
#[test]
fn set_manager_tells_the_notes_of_the_channel() {
    let mut rig = Rig::new(POLY);
    rig.send(MANAGER, bend(u32::MAX));
    rig.send(MEMBER, note_on(60));
    rig.receiver
        .set_manager(channel(MANAGER), Some(channel(MANAGER)));
    rig.receiver
        .set_manager(channel(MEMBER), Some(channel(MANAGER)));
    let events = rig.receiver.events();
    close(note_pitches(&events).last().map(|&(_, pitch)| pitch), 62.0);
    close(rig.pitch(1), 62.0);
    rig.receiver.set_manager(channel(MEMBER), None);
    let events = rig.receiver.events();
    close(note_pitches(&events).last().map(|&(_, pitch)| pitch), 60.0);
}

/// A checkpoint has no Manager Channels, and a restore keeps those the receiver has.
#[test]
fn a_reset_and_a_restore_keep_the_manager_channels() {
    let mut rig = zone();
    rig.send(MEMBER, bend(u32::MAX));
    let saved = rig.receiver.checkpoint();
    rig.receiver.reset();
    assert_eq!(
        rig.receiver.manager(channel(MEMBER)),
        Some(channel(MANAGER))
    );
    rig.send(MEMBER, note_on(60));
    close(rig.pitch(1), 60.0);
    rig.receiver.restore(&saved).unwrap();
    rig.send(MEMBER, note_on(60));
    close(rig.pitch(2), 108.0);
}

/// A channel with no Manager Channel has its shares of the Pitch Control with its channel's.
#[test]
fn without_a_manager_channel_the_pitch_control_is_the_channels() {
    let mut rig = Rig::new(POLY);
    let on = channel(MEMBER);
    rig.receiver
        .set_channel_pressure_pitch_control(on, Semitones::new(12.0));
    rig.send(MEMBER, note_on(60));
    let events = rig.send(MEMBER, pressure(u32::MAX));
    assert_eq!(channel_pitches(&events), [(MEMBER, 12.0)]);
    close(rig.pitch(1), 72.0);
}
