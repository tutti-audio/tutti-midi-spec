//! Mono, Poly and legato.

use tutti_midi1::channel_mode::Mode;
use tutti_midi1::channel_mode::NumberOfChannels;
use tutti_midi1::receiver::Event;

use super::*;

/// The move to note `id` without a new attack.
fn retarget(from: u32, id: u32, number: u8) -> Event<u32> {
    Event::Retarget {
        from,
        to: note(id, 0, number, None),
    }
}

/// The new attack of note `id` in place of `from`.
fn retrigger(from: u32, id: u32, number: u8) -> Event<u32> {
    Event::Retrigger {
        from,
        to: note(id, 0, number, None),
    }
}

/// M1 p.21: a Mono Channel sounds one note; another Channel's note does not take it.
///
/// Spec: m1/rx/mono-mode
#[test]
fn mono_is_one_voice_for_each_channel() {
    let mut rig = Rig::new(MONO);
    rig.note_on(0, 60);
    assert_eq!(rig.note_on(1, 64), [start(2, 1, 64)]);
    assert_eq!(rig.note_on(0, 62), [retrigger(1, 3, 62)]);
    assert_eq!(rig.sounding(), 2);
    assert_eq!(rig.note_off(0, 60), [], "a key under the sounding one");
    assert_eq!(rig.note_off(1, 64), [release(2)]);
}

/// M1 p.A-5: the damper keeps the last note of a Mono Channel.
///
/// Spec: m1/rx/damper-pedal
#[test]
fn mono_obeys_the_pedal_when_the_last_key_goes() {
    let mut rig = Rig::new(MONO);
    rig.control_change(0, 64, 127);
    rig.note_on(0, 60);
    assert_eq!(rig.note_off(0, 60), []);
    assert_eq!(rig.control_change(0, 64, 0), [release(1)]);
}

/// M1 p.20: All Sound Off and every message that functions as All Notes Off end the keys that
/// are down, so nothing returns to them; [`Receiver::reset`] does too.
///
/// Spec: m1/rx/mode-messages-end-notes
#[test]
fn the_all_off_messages_and_reset_forget_the_keys_that_are_down() {
    for controller in [120, 123, 124, 125, 126, 127] {
        let mut rig = Rig::new(MONO);
        rig.note_on(0, 60);
        rig.note_on(0, 64);
        rig.control_change(0, controller, u8::from(controller == 126));
        rig.note_on(0, 67);
        assert_eq!(rig.note_off(0, 67), [release(3)], "CC {controller}");
    }
    let mut rig = Rig::new(MONO);
    rig.note_on(0, 60);
    rig.note_on(0, 64);
    rig.receiver.reset();
    rig.note_on(0, 67);
    assert_eq!(rig.note_off(0, 67), [release(3)]);
}

/// GM2 sections 3.5.6 and 3.5.7: Mono Mode On with one channel makes the Channel monophonic
/// and Poly Mode On polyphonic again.
///
/// Spec: gm2/rx/mono-poly-messages, m1/p.7#7, m1/rx/poly-mode, m1/tx/mono-mode-request
#[test]
fn mono_and_poly_mode_on_switch_the_channels_mode() {
    let mut rig = Rig::new(POLY);
    rig.control_change(0, 126, 1);
    assert_eq!(rig.receiver.mode(channel(0)), Mode::OmniOffMono);
    rig.note_on(0, 60);
    rig.note_on(0, 62);
    assert_eq!(rig.sounding(), 1, "one note on a Mono channel");
    rig.note_on(1, 60);
    rig.note_on(1, 62);
    assert_eq!(rig.sounding(), 3, "another channel is still Poly");
    rig.control_change(0, 127, 0);
    rig.receiver.forget_notes();
    rig.note_on(0, 60);
    rig.note_on(0, 62);
    assert_eq!(rig.sounding(), 2, "Poly again");
}

/// M1 p.22: in Mono a second Note On before the first Note Off changes the pitch without
/// restarting the envelopes.
///
/// Spec: m1/rx/mono-mode
#[test]
fn a_mono_mode_on_channel_moves_its_voice_on_an_overlap() {
    let mut rig = Rig::new(POLY);
    rig.control_change(0, 126, 1);
    rig.note_on(0, 60);
    assert_eq!(rig.note_on(0, 62), [retarget(1, 2, 62)]);
}

/// M1 p.22 asks for legato where a key is down. With no key down, the note the damper keeps
/// gives way to a new attack.
///
/// Spec: m1/rx/mono-mode
#[test]
fn a_note_on_with_no_key_down_attacks_anew() {
    let mut rig = Rig::new(LEGATO);
    rig.control_change(0, 64, 127);
    rig.note_on(0, 60);
    rig.note_off(0, 60);
    assert_eq!(rig.note_on(0, 62), [retrigger(1, 2, 62)]);
}

/// M1 p.23: with every channel an instrument of its own, a Mono Mode On for an M of 2 or more
/// asks for a mode this receiver does not have, and is ignored with its All Notes Off.
#[test]
fn a_mono_mode_on_for_other_than_one_channel_is_ignored() {
    for count in [2, 16, 100] {
        let mut rig = Rig::new(POLY);
        rig.note_on(0, 60);
        assert_eq!(rig.control_change(0, 126, count), [], "M = {count}");
        rig.note_on(0, 62);
        assert_eq!(rig.sounding(), 2, "still Poly, M = {count}");
    }
}

/// M1 p.22: an M of 0 is one channel for each voice, and an instrument on a channel of its own
/// has that one channel.
#[test]
fn a_mono_mode_on_for_every_voice_is_mono_on_its_own_channel() {
    let mut rig = Rig::new(POLY);
    rig.note_on(3, 60);
    assert_eq!(rig.control_change(3, 126, 0), [release_without_note_off(1)]);
    assert!(rig.receiver.is_mono(channel(3)));
    assert!(!rig.receiver.is_mono(channel(4)));
}

/// M1 p.14, Legato Footswitch: 40-7F turns monophonic legato response on, so a Note On before
/// the Note Off of the sounding note changes pitch without re-attacking, and turning it off
/// returns the voice assignment mode to what it was; it is per channel.
///
/// Spec: m1/rx/legato-footswitch
#[test]
fn the_legato_footswitch_makes_a_channel_legato_until_it_is_up() {
    let mut rig = Rig::new(POLY);
    rig.control_change(0, 68, 0x40);
    rig.note_on(0, 60);
    assert_eq!(rig.note_on(0, 62), [retarget(1, 2, 62)]);
    // Another channel is still polyphonic.
    rig.note_on(1, 60);
    assert_eq!(rig.note_on(1, 62), [start(4, 1, 62)]);
    rig.control_change(0, 68, 0x3F);
    assert!(!rig.receiver.is_mono(channel(0)));
    assert_eq!(rig.note_on(0, 64), [start(5, 0, 64)]);
}

/// M1 p.14: the footswitch is legato even on an instrument that retriggers in Mono.
///
/// Spec: m1/rx/legato-footswitch
#[test]
fn the_legato_footswitch_is_legato_where_mono_retriggers() {
    let mut rig = Rig::new(MONO);
    rig.control_change(0, 68, 127);
    rig.note_on(0, 60);
    assert_eq!(rig.note_on(0, 62), [retarget(1, 2, 62)]);
    assert_eq!(rig.note_off(0, 62), [retarget(2, 1, 60)]);
}

/// M1 p.14: pressed while several notes sound, the footswitch leaves the next note alone on
/// the Channel.
///
/// Spec: m1/rx/legato-footswitch
#[test]
fn the_next_note_under_the_footswitch_ends_the_other_notes() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    rig.note_on(0, 64);
    rig.control_change(0, 68, 127);
    assert_eq!(
        rig.note_on(0, 67),
        [retarget(2, 3, 67), release_without_note_off(1)]
    );
}

/// Which key returns is the caller's: the sound moves to the one it names, without a new
/// attack on a legato Channel and with one where Mono retriggers, and with none named the note
/// is released.
#[test]
fn the_caller_chooses_the_key_that_returns() {
    for (config, moved) in [(LEGATO, retarget(3, 1, 60)), (MONO, retrigger(3, 1, 60))] {
        let mut rig = Rig::new(config);
        for number in [60, 62, 64] {
            rig.note_on(0, number);
        }
        let ended = rig
            .receiver
            .note_off(channel(0), key(64), VELOCITY, |keys| {
                assert_eq!(keys.clone().map(|k| k.id).collect::<Vec<_>>(), [1, 2]);
                Some(1)
            });
        assert_eq!(ended.note, Some(3));
        assert_eq!(ended.events, [moved]);
        // The other key is still down, under the one that returned.
        assert_eq!(rig.note_off(0, 62), []);
        assert_eq!(rig.note_off(0, 60), [release(1)]);
    }
    let mut rig = Rig::new(LEGATO);
    rig.note_on(0, 60);
    rig.note_on(0, 62);
    let ended = rig
        .receiver
        .note_off(channel(0), key(62), VELOCITY, |_| None);
    assert_eq!(ended.events, [release(2)]);
}

/// A key struck again on a Mono Channel is down once: one Note Off ends it.
#[test]
fn a_key_struck_again_on_a_mono_channel_is_down_once() {
    let mut rig = Rig::new(LEGATO);
    rig.note_on(0, 60);
    assert_eq!(rig.note_on(0, 60), [retarget(1, 2, 60)]);
    assert_eq!(rig.note_off(0, 60), [release(2)]);
}

/// A note whose sound the caller ended keeps its key: a return to it is a new start, and the
/// Note Off of an ended sounding note still returns to the key under it.
#[test]
fn a_key_outlives_the_sound_the_caller_ended() {
    let mut rig = Rig::new(LEGATO);
    rig.note_on(0, 60);
    rig.note_on(0, 62);
    rig.receiver.end(2);
    assert_eq!(rig.sounding(), 0);
    assert_eq!(rig.note_off(0, 62), [start(1, 0, 60)]);
    assert_eq!(rig.note_off(0, 60), [release(1)]);
}

/// GM2 section 3.3.9: a note Sostenuto keeps is still kept when legato moves its sound.
///
/// Spec: m1/rx/sostenuto
#[test]
fn a_legato_move_keeps_a_sostenuto_latch() {
    let mut rig = Rig::new(LEGATO);
    rig.note_on(0, 60);
    rig.control_change(0, 66, 127);
    rig.note_on(0, 62);
    rig.note_off(0, 60);
    assert_eq!(rig.note_off(0, 62), []);
    assert_eq!(rig.control_change(0, 66, 0), [release(2)]);
}

/// RP-015 lists what Reset All Controllers resets: controllers, pedals, parameter numbers,
/// pitch bend and pressures. The keys that are down are none of them, so a Mono Channel still
/// returns to one.
///
/// Spec: rp-015/rx/keeps
#[test]
fn reset_all_controllers_keeps_the_keys_that_are_down() {
    for (config, returned) in [(MONO, retrigger(2, 1, 60)), (LEGATO, retarget(2, 1, 60))] {
        let mut rig = Rig::new(config);
        rig.note_on(0, 60);
        rig.note_on(0, 64);
        rig.control_change(0, 121, 0);
        assert_eq!(rig.note_off(0, 64), [returned]);
    }
}

/// Sostenuto off: a note whose sound the caller ended while the pedal was down leaves no latch
/// for the key that returns after the pedal is up.
#[test]
fn an_ended_sound_leaves_no_sostenuto_latch_behind() {
    let mut rig = Rig::new(LEGATO);
    rig.note_on(0, 60);
    rig.control_change(0, 66, 127);
    rig.note_on(0, 62);
    rig.receiver.end(2);
    rig.control_change(0, 66, 0);
    assert_eq!(rig.note_off(0, 62), [start(1, 0, 60)]);
    assert_eq!(rig.note_off(0, 60), [release(1)]);
}

/// M1 p.A-4: a switch between Poly and Mono turns the notes off by any means, so also where the
/// receiver itself is switched.
///
/// Spec: m1/rx/panel-mode-switch-ends-notes
#[test]
fn a_mode_switched_without_a_message_ends_the_notes() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    for mono in [true, false] {
        let mut settings = rig.receiver.mode_settings(channel(0));
        settings.mono = NumberOfChannels::new(1).filter(|_| mono);
        let released = rig.receiver.sounding_notes().count();
        let events = rig.receiver.set_mode_settings(channel(0), settings);
        assert_eq!(events.len(), released, "{events:?}");
        assert!(
            events
                .iter()
                .all(|event| matches!(event, Event::Release { data: None, .. }))
        );
        assert_eq!(rig.receiver.is_mono(channel(0)), mono);
        assert_eq!(rig.receiver.keys_down(channel(0)).count(), 0);
        rig.note_on(0, 62);
    }
}
