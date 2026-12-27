//! Omni, and the one Basic Channel of an instrument (M1 pp.20 to 25).

use tutti_midi1::channel_mode::Mode;

use tutti_midi1::receiver::Instrument;

use super::*;

/// One instrument on Basic Channel 2, starting in `mode`.
fn one_channel_config(mode: Mode) -> Config {
    POLY.with_basic_channels(BasicChannels::One(
        Instrument::new(channel(2)).with_mode(mode),
    ))
}

/// M1 p.21: with Omni on the receiver reads the voice messages of every channel; with Omni off
/// those of its Basic Channel.
///
/// Spec: m1/rx/channel-modes, m1/p.4#1, m1/rx/omni-voice-channels
#[test]
fn omni_on_reads_every_channel_as_the_basic_channels() {
    let mut rig = Rig::new(one_channel_config(Mode::OmniOnPoly));
    assert_eq!(rig.note_on(5, 60), [start(1, 2, 60)]);
    assert_eq!(rig.note_off(9, 60), [release(1)]);

    let mut rig = Rig::new(one_channel_config(Mode::OmniOffPoly));
    assert_eq!(rig.note_on(5, 60), []);
    assert_eq!(rig.receiver.sounding_notes().next(), None);
    assert_eq!(rig.note_on(2, 60), [start(2, 2, 60)]);
    assert_eq!(rig.note_off(5, 60), []);
}

/// M1 p.20: a mode message is recognized on the Basic Channel alone, whatever the mode.
///
/// Spec: m1/rx/channel-modes
#[test]
fn a_mode_message_is_read_on_the_basic_channel_alone() {
    let mut rig = Rig::new(one_channel_config(Mode::OmniOnPoly));
    rig.note_on(2, 60);
    assert_eq!(rig.control_change(5, 124, 0), []);
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOnPoly);
    assert_eq!(rig.control_change(2, 124, 0), [release_without_note_off(1)]);
    assert_eq!(rig.receiver.mode(channel(2)), Mode::OmniOffPoly);
    assert_eq!(rig.note_on(5, 60), [], "Omni is off now");
}

/// M1 p.24: a receiver ignores All Notes Off while Omni is on.
///
/// Spec: m1/rx/all-notes-off-omni-on
#[test]
fn all_notes_off_is_ignored_while_omni_is_on() {
    let mut rig = Rig::new(one_channel_config(Mode::OmniOnPoly));
    rig.note_on(2, 60);
    assert_eq!(rig.control_change(2, 123, 0), []);
    assert_eq!(rig.note_off(2, 60), [release(1)]);
}

/// M1 p.25: Reset All Controllers follows the rules of All Notes Off: ignored while Omni is
/// on.
///
/// Spec: m1/rx/reset-all-controllers-omni-on
#[test]
fn reset_all_controllers_is_ignored_while_omni_is_on() {
    let mut rig = Rig::new(one_channel_config(Mode::OmniOnPoly));
    rig.control_change(2, 64, 127);
    rig.note_on(2, 60);
    rig.note_off(2, 60);
    assert_eq!(rig.control_change(2, 121, 0), []);
    assert!(rig.receiver.is_damper_down(channel(2)));
}

/// M1 p.23: with Omni on, the receiver plays one voice whatever M says.
///
/// Spec: m1/rx/channel-modes, m1/rx/omni-mono-ignores-m
#[test]
fn a_mono_mode_on_with_omni_on_takes_any_channel_count() {
    for count in [0, 2, 100] {
        let mut rig = Rig::new(one_channel_config(Mode::OmniOnPoly));
        rig.control_change(2, 126, count);
        assert_eq!(
            rig.receiver.mode(channel(2)),
            Mode::OmniOnMono,
            "M = {count}"
        );
    }
}

/// M1 p.23: a receiver without a mode may ignore its message. With every Channel its own Basic
/// Channel Omni is not offered: an Omni message does All Notes Off and leaves the mode, so All
/// Notes Off is obeyed after Omni On.
///
/// Spec: m1/rx/channel-modes, m1/rx/mode-messages-end-notes
#[test]
fn omni_mode_on_leaves_all_notes_off_obeyed_and_the_channel_polyphonic() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    assert_eq!(rig.control_change(0, 125, 0), [release_without_note_off(1)]);
    assert_eq!(rig.receiver.mode(channel(0)), Mode::OmniOffPoly);
    rig.note_on(0, 62);
    rig.note_on(0, 64);
    assert_eq!(
        rig.control_change(0, 123, 0),
        [release_without_note_off(2), release_without_note_off(3)]
    );
}

/// M1 p.21: a voice message is read as the Basic Channel's while Omni is on, and on the Basic
/// Channel alone while it is off. Without Basic Channels of its own an instrument has no Omni,
/// and each Channel is read as itself.
#[test]
fn a_voice_channel_is_the_channel_a_message_is_read_as() {
    let mut rig = Rig::new(one_channel_config(Mode::OmniOnPoly));
    assert!(rig.receiver.is_omni_on(channel(2)));
    assert_eq!(rig.receiver.voice_channel(channel(9)), Some(channel(2)));
    rig.control_change(2, 124, 0);
    assert!(!rig.receiver.is_omni_on(channel(2)));
    assert_eq!(rig.receiver.voice_channel(channel(9)), None);
    assert_eq!(rig.receiver.voice_channel(channel(2)), Some(channel(2)));

    let rig = Rig::new(POLY);
    assert!(!rig.receiver.is_omni_on(channel(9)));
    assert_eq!(rig.receiver.voice_channel(channel(9)), Some(channel(9)));
}
