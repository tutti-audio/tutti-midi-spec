//! What a device keeps whatever it is sent, and what it can set itself (M1 pp.6, 14, 20 to 23
//! and A-5).

use tutti_midi1::Message;
use tutti_midi1::channel_mode::Mode;
use tutti_midi1::data_format::Parser;

use tutti_midi1::receiver::Instrument;

use super::*;

/// One instrument on Basic Channel 2, starting in `mode`.
fn one(mode: Mode) -> Config {
    POLY.with_basic_channels(BasicChannels::One(
        Instrument::new(channel(2)).with_mode(mode),
    ))
}

/// The move of note `from` to note `id`, on the Basic Channel.
fn moved(from: u32, id: u32, number: u8) -> Event<u32> {
    Event::Retarget {
        from,
        to: note(id, 2, number, None),
    }
}

/// M1 p.6, Unimplemented Status: a status for a function the receiver lacks is ignored with its
/// data bytes. The note receiver has no Pitch Bend, Program Change or Poly Pressure, and their
/// data bytes, repeated under running status, are not read as notes.
///
/// Spec: m1/p.6#1
#[test]
fn a_status_it_has_no_use_for_is_ignored_with_its_data_bytes() {
    let mut rig = Rig::new(POLY);
    let bytes = [
        0x90, 60, 64, // a note
        0xE0, 60, 100, 60, 100, // two Pitch Bends
        0xC0, 60, 62, // two Program Changes
        0xA0, 60, 100, // Poly Pressure
        0x80, 60, 64, // its Note Off
    ];
    let mut events = Vec::new();
    for (n, message) in Parser::new().push_all(&bytes).enumerate() {
        let Message::ChannelVoice(on, message) = message else {
            panic!("{message:?}");
        };
        let id = u32::try_from(n).unwrap();
        events.extend_from_slice(rig.receiver.receive(on, message, id, last).events);
    }
    assert_eq!(events, [start(0, 0, 60), release(0)]);
}

/// M1 p.14, Legato Footswitch: turned off, the voice assignment mode is what it was before,
/// Mono as well as Poly.
///
/// Spec: m1/p.14#1
#[test]
fn the_legato_footswitch_leaves_a_mono_channel_mono() {
    let mut rig = Rig::new(MONO);
    rig.control_change(0, 68, 127);
    rig.control_change(0, 68, 0);
    assert!(rig.receiver.is_mono(channel(0)));
    assert_eq!(rig.receiver.mode(channel(0)), Mode::OmniOffMono);
    rig.note_on(0, 60);
    assert!(matches!(
        rig.note_on(0, 62)[..],
        [Event::Retrigger { from: 1, .. }]
    ));
}

/// M1 p.23, Omni-On/Mono: notes from any channel drive one voice, one note at a time.
///
/// Spec: m1/rx/omni-mono-one-voice
#[test]
fn omni_on_mono_is_one_voice_for_every_channel() {
    let mut rig = Rig::new(one(Mode::OmniOnMono));
    assert_eq!(rig.note_on(5, 60), [start(1, 2, 60)]);
    assert_eq!(rig.note_on(9, 64), [moved(1, 2, 64)]);
    assert_eq!(rig.note_on(2, 67), [moved(2, 3, 67)]);
    assert_eq!(rig.receiver.voice_channel(channel(15)), Some(channel(2)));
}

/// M1 p.20: no mode or voice message changes the Basic Channel.
///
/// Spec: m1/rx/basic-channel-fixed
#[test]
fn no_message_moves_the_basic_channel() {
    let mut rig = Rig::new(one(Mode::OmniOnPoly));
    // Omni Off, Mono with 1 channel, Poly, Omni On: each on every channel.
    for (controller, value) in [(124, 0), (126, 1), (127, 0), (125, 0)] {
        for on in 0..16 {
            rig.control_change(on, controller, value);
        }
    }
    assert_eq!(rig.note_on(9, 60), [start(1, 2, 60)]);
    rig.control_change(2, 124, 0);
    for on in 0..16 {
        let read = (on == 2).then_some(channel(2));
        assert_eq!(rig.receiver.voice_channel(channel(on)), read, "{on}");
    }
    rig.control_change(5, 125, 0);
    assert!(!rig.receiver.is_omni_on(channel(2)));
    rig.control_change(2, 125, 0);
    assert!(rig.receiver.is_omni_on(channel(2)));
}

/// M1 p.A-5, Release of Omni: the receiver itself can turn Omni off, and the notes end as at
/// any change of mode.
///
/// Spec: m1/rx/omni-off-from-panel
#[test]
fn omni_is_turned_off_without_a_message() {
    let mut rig = Rig::new(one(Mode::OmniOnPoly));
    rig.note_on(2, 60);
    let mut settings = rig.receiver.mode_settings(channel(2));
    settings.omni = false;
    let events = rig
        .receiver
        .set_mode_settings(channel(2), settings)
        .to_vec();
    assert_eq!(events, [release_without_note_off(1)]);
    assert!(!rig.receiver.is_omni_on(channel(2)));
    assert_eq!(rig.note_on(5, 60), []);
}
