//! What Key-Based Instrument Control sets of a key.

use tutti_general_midi::key_based_instrument_control::Controls;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_universal_sysex::key_based_instrument_control::{
    Control, ControllerNumber as KeyController, Message as KeyMessage,
};

use super::*;

fn number(key: u8) -> NoteNumber {
    NoteNumber::new(key).unwrap()
}

/// A Key-Based Instrument Control of `pairs` of `(nn, vv)` for key `key` of channel `on`.
pub(super) fn key_message(on: u8, key: u8, pairs: &[(u8, u8)]) -> Universal {
    let message = pairs.iter().fold(
        KeyMessage::new(channel(on), number(key)),
        |message, &(controller, value)| {
            let control = Control {
                controller: KeyController::new(controller).unwrap(),
                value: u7(value),
            };
            message.with_control(control).unwrap()
        },
    );
    Universal::RealTime(universal::RealTime::KeyBasedInstrumentControl(message))
}

/// GM2 section 4.8: the values of a key of a Rhythm Channel, kept through Reset All
/// Controllers and returned to the presets by a new Drum Set and by System On; a Melody
/// Channel does not respond.
///
/// Spec: gm2/rx/key-based-controllers
#[test]
fn a_key_of_a_drum_set_keeps_what_it_is_given() {
    let mut rig = Rig::new(config());
    let at = |rig: &Rig, on: u8, key: u8| {
        let c = rig.receiver.key_controls(channel(on), number(key));
        let pan = rig.receiver.key_pan(channel(on), number(key)).map(U7::get);
        (c.volume.get(), pan, c.reverb_send.map(U7::get))
    };
    assert_eq!(at(&rig, 9, 41), (64, Some(34), None), "the preset");
    rig.universal(ALL, key_message(9, 41, &[(7, 100), (10, 1)]));
    rig.universal(OWN, key_message(9, 41, &[(91, 5)]));
    assert_eq!(at(&rig, 9, 41), (100, Some(1), Some(5)));
    assert_eq!(at(&rig, 9, 43), (64, Some(46), None), "one key alone");
    rig.send(9, control_change(121, 0));
    rig.drum_set(9, 0);
    assert_eq!(
        at(&rig, 9, 41),
        (100, Some(1), Some(5)),
        "the same Drum Set"
    );
    rig.drum_set(9, 48);
    assert_eq!(at(&rig, 9, 41), (64, Some(34), None));
    assert_eq!(at(&rig, 9, 27), (64, Some(84), None), "the Orchestra Set's");
    rig.universal(ALL, key_message(9, 27, &[(10, 0)]));
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    assert_eq!(at(&rig, 9, 27), (64, Some(49), None));

    rig.universal(ALL, key_message(0, 41, &[(7, 1)]));
    assert_eq!(
        rig.receiver.key_controls(channel(0), number(41)),
        Controls::PRESET
    );
    assert_eq!(rig.receiver.key_pan(channel(0), number(41)), None);
}

/// A Rhythm Channel plays program 0 of its bank before any Program Change, so one that names it
/// is no new Drum Set and leaves the keys what they were given; another is.
#[test]
fn a_first_program_0_is_no_new_drum_set() {
    for (program, kept) in [(0, 100), (8, 64)] {
        let mut rig = Rig::new(config());
        rig.universal(ALL, key_message(9, 41, &[(7, 100)]));
        rig.drum_set(9, program);
        let volume = rig.receiver.key_controls(channel(9), number(41)).volume;
        assert_eq!(volume.get(), kept, "{program}");
    }
}
