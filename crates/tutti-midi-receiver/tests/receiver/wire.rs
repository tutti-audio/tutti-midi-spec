//! What MIDI 1.0 messages do to a receiver that is told them one at a time (M1 pp.4, 12, 19 and
//! 26).

use tutti_midi1::U14;
use tutti_midi1::channel_mode::{Command, Mode};
use tutti_midi1::channel_voice;
use tutti_midi1::system::Common;
use tutti_ump::midi2::ControlValue;
use tutti_units::Normalized;

use super::*;

fn midi1_control(controller: u8, value: u8) -> channel_voice::Message {
    channel_voice::Message::ControlChange {
        controller: ControllerNumber::new(controller).unwrap(),
        value: U7::new(value).unwrap(),
    }
}

/// Reads `message` on channel `on`, and returns the events.
fn read(rig: &mut Rig, on: u8, message: channel_voice::Message) -> Vec<Event<u32>> {
    match rig.receiver.translate(channel(on), message) {
        Some(voice) => rig.send(on, voice),
        None => Vec::new(),
    }
}

/// The notes told a pressure of their own.
fn pressed(events: &[Event<u32>]) -> Vec<(u32, ControlValue)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::PerNote(NoteEvent::Control {
                id,
                control: NoteControl::Pressure(value),
                ..
            }) => Some((*id, *value)),
            _ => None,
        })
        .collect()
}

/// M1 p.4, System Messages: they are for the whole instrument, so one in Omni Off Mono on
/// Basic Channel 3 takes them as any other does.
///
/// Spec: m1/p.4#3
#[test]
fn a_system_message_is_taken_whatever_the_basic_channel_and_mode() {
    let basic =
        midi1::BasicChannels::One(midi1::Instrument::new(channel(2)).with_mode(Mode::OmniOffMono));
    let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap()).with_basic_channels(basic);
    let mut rig = Rig::new(Config::new(notes, INITIAL));
    let song = U7::new(5).unwrap();
    let position = U14::new(96).unwrap();
    rig.receiver.receive_system(Common::SongSelect(song));
    rig.receiver
        .receive_system(Common::SongPositionPointer(position));
    assert_eq!(rig.receiver.system().song_select, Some(song));
    assert_eq!(rig.receiver.system().song_position, Some(position));
}

/// M1 p.12, Controller Numbers: after an MSB and an LSB, an LSB sent alone refines the value
/// under the same MSB.
///
/// Spec: m1/p.12#3
#[test]
fn an_lsb_sent_alone_keeps_the_msb() {
    let mut rig = Rig::new(POLY);
    let volume = ControllerNumber::CHANNEL_VOLUME;
    read(&mut rig, 0, midi1_control(7, 100));
    read(&mut rig, 0, midi1_control(39, 65));
    read(&mut rig, 0, midi1_control(39, 3));
    assert_eq!(
        rig.receiver.channel(channel(0)).controller(volume),
        ControlValue::from(U14::new(100 * 128 + 3).unwrap())
    );
}

/// M1 p.19, Aftertouch: Channel Pressure is the whole channel's, and no note is given a value
/// of its own by it.
///
/// Spec: m1/p.19#7
#[test]
fn channel_pressure_is_the_channels() {
    let mut rig = Rig::new(POLY);
    rig.send(1, note_on(60));
    rig.send(1, note_on(64));
    let events = read(
        &mut rig,
        1,
        channel_voice::Message::ChannelPressure(U7::MAX),
    );
    assert_eq!(pressed(&events), []);
    let pressure = |on| rig.receiver.channel(channel(on)).pressure();
    assert_eq!(pressure(1), Normalized::MAX);
    assert_eq!(pressure(0), Normalized::MIN);
}

/// M1 p.19, Aftertouch: Polyphonic Key Pressure is for the note it names alone.
///
/// Spec: m1/p.19#8
#[test]
fn poly_pressure_reaches_the_note_it_names() {
    let mut rig = Rig::new(POLY);
    rig.send(1, note_on(60));
    rig.send(1, note_on(64));
    rig.send(2, note_on(64));
    let message = channel_voice::Message::PolyphonicKeyPressure {
        note: key(64),
        pressure: U7::MAX,
    };
    let events = read(&mut rig, 1, message);
    assert_eq!(pressed(&events), [(2, ControlValue::MAX)]);
}

/// M1 p.26, Local Control: 0 is Local Off and 127 is Local On.
///
/// Spec: m1/local-control-values
#[test]
fn local_control_is_off_at_0_and_on_at_127() {
    let mut rig = Rig::new(POLY);
    for on in [false, true] {
        let message = Command::LocalControl(on).message();
        assert_eq!(message, midi1_control(122, if on { 127 } else { 0 }));
        read(&mut rig, 0, message);
        assert_eq!(rig.receiver.channel(channel(0)).local_control(), on);
    }
}

/// M1 p.33: a System Reset returns every controller to its power-up value.
///
/// Spec: m1/rx/system-reset-controllers
#[test]
fn a_reset_returns_every_controller_to_its_start() {
    let mut rig = Rig::new(POLY);
    for (controller, value) in [(1, 90), (7, 20), (10, 3), (64, 127), (122, 0)] {
        read(&mut rig, 0, midi1_control(controller, value));
    }
    rig.send(0, bend(u32::MAX));
    read(
        &mut rig,
        0,
        channel_voice::Message::ChannelPressure(U7::MAX),
    );
    assert_ne!(*rig.receiver.channel(channel(0)), INITIAL);
    rig.receiver.reset();
    assert_eq!(*rig.receiver.channel(channel(0)), INITIAL);
}

/// The notes released with no Note Off.
fn ended(events: &[Event<u32>]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Note(midi1::Event::Release { id, data: None }) => Some(*id),
            _ => None,
        })
        .collect()
}

/// M1 p.A-4: a switch between Poly and Mono turns the notes off, one made on the receiver too,
/// and the caller is told.
#[test]
fn a_mode_set_on_the_receiver_releases_and_reports() {
    let mut rig = Rig::new(POLY);
    rig.send(1, note_on(60));
    rig.receiver.set_mono(channel(1), true);
    assert_eq!(ended(&rig.receiver.events()), [1]);
    rig.receiver.set_mono(channel(1), true);
    assert_eq!(rig.receiver.events(), []);
}

/// M1 pp.22 and 24: in Mode 4 All Notes Off on a voice channel ends that channel's note, and a
/// mode message on the Basic Channel ends those of every voice channel.
#[test]
fn a_voice_channels_notes_are_ended_from_it_and_from_the_basic_channel() {
    let basic = midi1::Instrument::new(channel(0)).with_mode(Mode::OmniOffPoly);
    let notes = midi1::Config::new(NonZeroUsize::new(16).unwrap())
        .with_basic_channels(midi1::BasicChannels::One(basic));
    let mut rig = Rig::new(Config::new(notes, INITIAL));
    rig.send(0, control_change(126, 3));
    rig.send(1, note_on(60));
    rig.send(2, note_on(64));
    assert_eq!(ended(&rig.send(1, control_change(123, 0))), [1]);
    assert_eq!(ended(&rig.send(0, control_change(127, 0))), [2]);
}
