//! Note Off, the pedals, the all-off messages and Reset All Controllers.

use tutti_midi1::channel_voice;
use tutti_midi1::control_change::SWITCH_CONTROLLERS;
use tutti_midi1::receiver::{Event, Receiver};

use super::*;

/// M1 p.A-5: a Note Off while the damper is down is acted on when it comes up; each Channel
/// has its own.
///
/// Spec: m1/rx/damper-pedal, m2-113/b#11
#[test]
fn the_pedal_holds_until_it_comes_up() {
    let mut rig = Rig::new(POLY);
    rig.control_change(0, 64, 127);
    rig.note_on(0, 60);
    assert_eq!(rig.note_off(0, 60), []);
    let holds = rig.receiver.holds(1).unwrap();
    assert!(holds.is_kept_by_pedal() && !holds.is_key_down());
    assert_eq!(rig.control_change(0, 64, 0), [release(1)]);
    // Another channel's pedal keeps nothing.
    let mut rig = Rig::new(POLY);
    rig.control_change(1, 64, 127);
    rig.note_on(0, 60);
    assert_eq!(rig.note_off(0, 60), [release(1)]);
}

/// M1 p.A-5 and p.25: the damper has priority over All Notes Off; All Sound Off silences at
/// once.
///
/// Spec: m1/rx/all-notes-off, m1/rx/all-sound-off, m1/rx/damper-pedal
#[test]
fn all_notes_off_respects_the_pedal_and_all_sound_off_does_not() {
    let mut rig = Rig::new(POLY);
    rig.control_change(0, 64, 127);
    rig.note_on(0, 60);
    rig.note_on(0, 62);
    rig.note_off(0, 62);
    assert_eq!(rig.control_change(0, 123, 0), [], "the pedal keeps it");
    assert_eq!(
        rig.control_change(0, 120, 0),
        [Event::Stop(1), Event::Stop(2)]
    );
    assert_eq!(rig.sounding(), 0);
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    assert_eq!(rig.control_change(0, 123, 0), [release_without_note_off(1)]);
}

/// M1 p.20: Control Changes 124 to 127 end the notes as All Notes Off does.
///
/// Spec: m1/rx/mode-messages-end-notes, m1/channel-mode-messages
#[test]
fn the_mode_messages_also_release_what_a_pedal_keeps() {
    for controller in 124..=127 {
        // A Mono Mode On is read with M = 1 alone.
        let value = u8::from(controller == 126);
        let mut rig = Rig::new(POLY);
        rig.note_on(0, 60);
        assert_eq!(
            rig.control_change(0, controller, value),
            [release_without_note_off(1)],
            "CC {controller}"
        );
        let mut rig = Rig::new(POLY);
        rig.control_change(0, 64, 127);
        rig.note_on(0, 60);
        assert_eq!(
            rig.control_change(0, controller, value),
            [],
            "CC {controller} with the pedal down"
        );
        assert_eq!(rig.control_change(0, 64, 0), [release_without_note_off(1)]);
    }
}

/// RP-015: Reset All Controllers puts the pedals up, so a note either kept goes.
///
/// Spec: rp-015/rx/resets
#[test]
fn reset_all_controllers_lifts_the_pedal() {
    let mut rig = Rig::new(POLY);
    rig.control_change(0, 64, 127);
    rig.note_on(0, 60);
    rig.note_off(0, 60);
    assert_eq!(rig.control_change(0, 121, 0), [release(1)]);
    rig.note_on(0, 62);
    assert_eq!(rig.note_off(0, 62), [release(2)], "the pedal is up now");
    // The Sostenuto pedal goes up too: a note it keeps is released.
    rig.note_on(0, 64);
    rig.control_change(0, 66, 127);
    assert_eq!(rig.note_off(0, 64), []);
    assert_eq!(rig.control_change(0, 121, 0), [release(3)]);
    assert!(!rig.receiver.is_sostenuto_down(channel(0)));
}

/// RP-015: Portamento On/Off (65) is set to 0 and Hold 2 with it; the Legato Footswitch,
/// which it names in no line, stays.
///
/// Spec: rp-015/rx/resets, m1/rx/hold-2
#[test]
fn reset_all_controllers_turns_portamento_and_hold_2_off() {
    let mut rig = Rig::new(POLY);
    for controller in [65, 68, 69] {
        rig.control_change(0, controller, 127);
    }
    let channel = channel(0);
    assert!(rig.receiver.is_hold_2_down(channel));
    rig.control_change(0, 121, 0);
    assert!(!rig.receiver.is_portamento_on(channel));
    assert!(!rig.receiver.is_hold_2_down(channel));
    assert!(rig.receiver.is_legato_on(channel));
}

/// GM2 section 3.3.10: the Soft pedal is off at first, on from 64, moves no note, and RP-015
/// sets it to 0 on Reset All Controllers.
///
/// Spec: m1/rx/soft-pedal, rp-015/rx/resets
#[test]
fn the_soft_pedal_is_a_position_that_reset_all_controllers_lifts() {
    let mut rig = Rig::new(POLY);
    let channel = channel(0);
    assert!(!rig.receiver.is_soft_down(channel));
    rig.note_on(0, 60);
    assert_eq!(rig.control_change(0, 67, 64), []);
    assert!(rig.receiver.is_soft_down(channel));
    assert_eq!(rig.control_change(0, 67, 63), []);
    assert!(!rig.receiver.is_soft_down(channel));
    rig.control_change(0, 67, 127);
    rig.control_change(0, 121, 0);
    assert!(!rig.receiver.is_soft_down(channel));
    rig.control_change(0, 67, 127);
    rig.receiver.forget_notes();
    assert!(!rig.receiver.is_soft_down(channel));
}

/// M1 Sostenuto: it keeps the notes down when it goes down, and no other; an instrument may
/// not have it.
///
/// Spec: m1/rx/sostenuto, gm2/rx/sostenuto
#[test]
fn sostenuto_holds_what_sounds_when_it_goes_down() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    rig.control_change(0, 66, 127);
    rig.note_on(0, 62);
    assert_eq!(rig.note_off(0, 60), []);
    assert_eq!(rig.note_off(0, 62), [release(2)], "struck after the pedal");
    assert_eq!(rig.control_change(0, 66, 0), [release(1)]);
    let mut rig = Rig::new(POLY.with_sostenuto(false));
    rig.note_on(0, 60);
    rig.control_change(0, 66, 127);
    assert_eq!(rig.note_off(0, 60), [release(1)]);
}

/// The damper pressed after the Note Off leaves the note to its release, unless its caller
/// asks for re-damper: then it takes the releasing note again. With the pedal up there is
/// nothing to take it with.
///
/// Spec: gm2/rx/re-damper, m2-113/b#8, m2-113/b#12
#[test]
fn a_damper_pressed_after_the_release_catches_the_voice_when_asked() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    assert_eq!(rig.note_off(0, 60), [release(1)]);
    assert_eq!(rig.receiver.recapture(channel(0)), [], "the pedal is up");
    assert_eq!(rig.control_change(0, 64, 127), []);
    assert_eq!(rig.receiver.recapture(channel(0)), [Event::Recapture(1)]);
    assert_eq!(rig.receiver.recapture(channel(0)), [], "already taken");
    assert_eq!(rig.control_change(0, 64, 0), [release(1)]);
}

/// GM2 section 3.3.9: a note the damper keeps has had its Note Off, so a Sostenuto pressed
/// then does not latch it.
///
/// Spec: m1/rx/sostenuto, gm2/rx/sostenuto
#[test]
fn sostenuto_does_not_latch_a_note_the_damper_keeps() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    rig.control_change(0, 64, 127);
    assert_eq!(rig.note_off(0, 60), []);
    rig.control_change(0, 66, 127);
    assert_eq!(rig.control_change(0, 64, 0), [release(1)]);
}

/// GM2 section 3.3.9: the latch is on the change from off to on, so a repeated value latches
/// no note struck since.
///
/// Spec: m1/rx/sostenuto, gm2/rx/sostenuto
#[test]
fn a_repeated_sostenuto_value_latches_no_later_note() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    rig.control_change(0, 66, 127);
    rig.note_on(0, 62);
    rig.control_change(0, 66, 100);
    assert_eq!(rig.note_off(0, 62), [release(2)]);
}

/// The release carries the Note Off's velocity, also when a pedal lets it through later; a
/// release with no Note Off carries none. The velocity is the caller's type, so a MIDI 2.0
/// one is carried whole.
/// Spec: m1/p.10#7
#[test]
fn a_release_carries_its_velocity() {
    let released = |velocity| Event::Release {
        id: 1_u32,
        data: velocity,
    };
    let struck = || {
        let mut receiver = Receiver::<u32, u16>::new(POLY);
        receiver.note_on(channel(0), key(60), 0x8000, 1);
        receiver
    };
    let mut receiver = struck();
    let ended = receiver.note_off(channel(0), key(60), 0x1234, |_| None);
    assert_eq!(ended.events, [released(Some(0x1234))]);

    let mut receiver = struck();
    let damper = tutti_midi1::control_change::ControllerNumber::DAMPER_PEDAL;
    receiver.control_change(channel(0), damper, U7::MAX);
    receiver.note_off(channel(0), key(60), 0x4321, |_| None);
    assert_eq!(
        receiver.control_change(channel(0), damper, U7::MIN),
        [released(Some(0x4321))]
    );

    let mut receiver = struck();
    let all_notes_off = tutti_midi1::control_change::ControllerNumber::ALL_NOTES_OFF;
    assert_eq!(
        receiver.control_change(channel(0), all_notes_off, U7::MIN),
        [released(None)]
    );
}

/// M1 p.10: a Note On with velocity 0 is a Note Off, with velocity 64. A wider velocity is a
/// MIDI 2.0 caller's, for whom 0 is a Note On (M2-104 section 7.4.2).
///
/// Spec: m1/rx/velocity-zero-is-a-note-off, m1/p.10#5
#[test]
fn velocity_zero_is_an_off_in_midi1_and_an_on_in_midi2() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    let off = channel_voice::Message::NoteOn {
        note: key(60),
        velocity: U7::MIN,
    };
    let received = rig.receiver.receive(channel(0), off, 2, last);
    assert_eq!(received.note, Some(1));
    assert_eq!(received.events, [release(1)]);

    let mut receiver = Receiver::<u32, u16>::new(POLY);
    let received = receiver.note_on(channel(0), key(62), 0, 1);
    assert!(matches!(received.events, [Event::Start(note)] if note.data == 0));
}

/// A whole MIDI 1.0 message: a Note On starts, a Control Change is the pedal's, and a Pitch
/// Bend is no note's.
#[test]
fn a_midi1_message_is_read_by_its_kind() {
    let mut receiver = Receiver::<u32>::new(POLY);
    let mut read = |message, id| {
        let received = receiver.receive(channel(0), message, id, last);
        (received.note, received.events.to_vec())
    };
    let on = channel_voice::Message::note_on(key(60), VELOCITY);
    assert_eq!(read(on, 1), (Some(1), vec![start(1, 0, 60)]));
    let bend = channel_voice::Message::PitchBend(tutti_midi1::U14::MAX);
    assert_eq!(read(bend, 2), (None, vec![]));
    let damper = channel_voice::Message::control_change(
        tutti_midi1::control_change::ControllerNumber::DAMPER_PEDAL,
        U7::MAX,
    );
    assert_eq!(read(damper, 3), (None, vec![]));
    let off = channel_voice::Message::note_off(key(60), VELOCITY);
    assert_eq!(read(off, 4), (Some(1), vec![]));
}

/// M1 p.A-5: a pedal is its Channel's.
///
/// Spec: m1/rx/damper-pedal
#[test]
fn a_pedal_holds_its_own_channels_notes_only() {
    let mut rig = Rig::new(POLY);
    rig.note_on(1, 60);
    rig.note_on(2, 64);
    rig.control_change(0, 64, 127);
    assert_eq!(rig.note_off(1, 60), [release(1)]);
    rig.control_change(1, 64, 127);
    assert_eq!(
        rig.note_off(2, 64),
        [release(2)],
        "channel 1's pedal is not 2's"
    );
}

/// M1 p.24: All Notes Off is for the Channel it arrives on.
///
/// Spec: m1/rx/all-notes-off, m1/rx/all-notes-off-mode-3
#[test]
fn all_notes_off_releases_its_own_channels_notes_only() {
    let mut rig = Rig::new(POLY);
    rig.note_on(1, 60);
    rig.note_on(2, 64);
    rig.note_on(3, 67);
    assert_eq!(rig.control_change(2, 123, 0), [release_without_note_off(2)]);
    assert_eq!(rig.control_change(0, 123, 0), []);
}

/// RP-015: Reset All Controllers puts its own Channel's pedal up and no other's.
///
/// Spec: rp-015/rx/resets
#[test]
fn reset_all_controllers_lifts_its_own_channels_pedal_only() {
    let mut rig = Rig::new(POLY);
    rig.note_on(1, 60);
    rig.note_on(2, 62);
    rig.control_change(1, 64, 127);
    rig.control_change(2, 64, 127);
    rig.note_off(1, 60);
    rig.note_off(2, 62);
    assert_eq!(rig.control_change(1, 121, 0), [release(1)]);
    assert!(rig.receiver.is_damper_down(channel(2)));
}

/// M1 p.A-4: a transmitter sends a Note Off for every Note On, and a receiver may sound two
/// Note Ons of a key at once. So each Note Off ends one strike, the oldest first.
#[test]
fn each_note_off_ends_the_oldest_layered_strike() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    rig.note_on(0, 60);
    assert_eq!(rig.note_off(0, 60), [release(1)]);
    assert_eq!(rig.note_off(0, 60), [release(2)]);
    let none = rig.receiver.note_off(channel(0), key(60), VELOCITY, last);
    assert_eq!(none.note, None);
    // A strike the damper keeps has had its Note Off: the next one is for the strike whose
    // key is down.
    let mut rig = Rig::new(POLY);
    rig.control_change(0, 64, 127);
    rig.note_on(0, 60);
    rig.note_off(0, 60);
    rig.note_on(0, 60);
    rig.note_off(0, 60);
    assert_eq!(rig.control_change(0, 64, 0), [release(1), release(2)]);
}

/// A note the caller released by its own rule is kept by no pedal, takes no Note Off and is
/// not taken again by the damper.
#[test]
fn a_note_the_caller_released_is_kept_by_nothing() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    rig.note_on(0, 60);
    rig.receiver.release(1);
    assert_eq!(rig.receiver.holds(1), None);
    assert_eq!(
        rig.note_off(0, 60),
        [release(2)],
        "the Note Off is the second's"
    );
    assert_eq!(rig.control_change(0, 64, 127), []);
    assert_eq!(rig.receiver.recapture(channel(0)), [Event::Recapture(2)]);
}

/// A note told to ignore its Note Off takes none, so a Note Off ends another strike of its key,
/// or none; All Notes Off releases it as any other. Once its sound ends nothing is left of it.
#[test]
fn a_note_that_ignores_its_note_off_takes_none() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    rig.receiver.ignore_note_off(1);
    rig.note_on(0, 60);
    assert_eq!(
        rig.note_off(0, 60),
        [release(2)],
        "the Note Off passes over the first"
    );
    assert_eq!(rig.note_off(0, 60), []);
    assert_eq!(rig.control_change(0, 123, 0), [release_without_note_off(1)]);
    rig.receiver.end(1);
    rig.receiver.end(2);

    rig.note_on(0, 62);
    rig.receiver.ignore_note_off(3);
    rig.receiver.end(3);
    assert_eq!(rig.receiver.keys_down(channel(0)).count(), 0);
}

/// M1 p.32: turning the voices of a Channel off releases every note of it, those the pedals
/// keep too, lifts the pedals and leaves no key down; Omni On does not stop it, and another
/// Channel's notes stay.
///
/// Spec: m1/rx/active-sensing
#[test]
fn turning_the_voices_off_releases_every_note_of_the_channel() {
    let mut rig = Rig::new(POLY);
    rig.control_change(0, 125, 0);
    rig.control_change(0, 64, 127);
    rig.note_on(0, 60);
    rig.note_off(0, 60);
    rig.note_on(0, 62);
    rig.control_change(0, 66, 127);
    rig.note_on(1, 64);
    let off = rig.receiver.turn_voices_off(channel(0)).to_vec();
    let released = |id| Event::Release { id, data: None };
    assert_eq!(off, [released(1), released(2)]);
    assert!(!rig.receiver.is_damper_down(channel(0)));
    assert!(!rig.receiver.is_sostenuto_down(channel(0)));
    assert_eq!(rig.receiver.keys_down(channel(0)).count(), 0);
    assert_eq!(rig.receiver.keys_down(channel(1)).count(), 1);
    // A later note is struck as on a fresh Channel: its Note Off releases it.
    rig.note_on(0, 65);
    assert_eq!(rig.note_off(0, 65), [release(4)]);
}

/// Clearing a Channel stops its notes, a releasing one too, lifts its damper and drops its
/// pending Portamento Control, so the next note starts as on a new receiver. Another Channel
/// keeps what it has.
#[test]
fn a_cleared_channel_is_as_new_and_the_others_are_not_touched() {
    let mut rig = Rig::new(POLY);
    rig.control_change(1, 64, 127);
    rig.note_on(1, 60);
    rig.note_on(1, 62);
    rig.note_off(1, 62);
    rig.note_on(2, 64);
    rig.control_change(1, 84, 40);
    let events = rig.receiver.clear_channel(channel(1)).to_vec();
    assert_eq!(events, [Event::Stop(1), Event::Stop(2)]);
    assert!(!rig.receiver.is_damper_down(channel(1)));
    assert_eq!(rig.receiver.portamento_source(channel(1)), None);
    assert_eq!(rig.receiver.keys_down(channel(1)).count(), 0);
    assert_eq!(rig.sounding(), 1);
    // With the damper up, a Note Off releases.
    rig.note_on(1, 65);
    assert_eq!(rig.note_off(1, 65), [release(4)]);
}

/// All Sound Off stops every sound of its Channel (p. 25): a note the caller fades and the
/// note a Mono takeover left, until each is ended.
///
/// Spec: m1/rx/all-sound-off
#[test]
fn all_sound_off_stops_faded_and_taken_over_sounds() {
    let mut rig = Rig::new(POLY);
    rig.note_on(0, 60);
    rig.note_off(0, 60);
    rig.receiver.stop_fading(1);
    rig.note_on(0, 62);
    rig.receiver.stop_fading(2);
    rig.note_on(0, 64);
    rig.receiver.stop_fading(3);
    rig.receiver.end(3);
    assert_eq!(rig.sounding(), 0);
    assert_eq!(
        rig.control_change(0, 120, 0),
        [Event::Stop(1), Event::Stop(2)]
    );
    assert_eq!(rig.control_change(0, 120, 0), []);

    let mut rig = Rig::new(MONO);
    rig.note_on(0, 60);
    rig.note_on(0, 62);
    assert_eq!(
        rig.control_change(0, 120, 0),
        [Event::Stop(2), Event::Stop(1)]
    );
}

/// With every note sounding and as many faded, one All Sound Off reports them all, within
/// [`Config::max_events`].
#[test]
fn all_sound_off_of_a_full_receiver_names_every_sound() {
    let mut rig = Rig::new(POLY);
    for number in 0..16 {
        rig.note_on(0, number);
        rig.receiver.stop_fading(u32::from(number) + 1);
    }
    for number in 16..32 {
        rig.note_on(0, number);
    }
    let events = rig.control_change(0, 120, 0);
    assert_eq!(events.len(), 32);
    assert!(events.len() <= POLY.max_events());
}

/// A note you stop is let go of by the pedals and its key counts as up, but on a Mono
/// Channel the key stays down and sounds again when the note over it is let go (Mode 4,
/// pp. 20 to 24).
///
/// Spec: m1/rx/channel-modes
#[test]
fn a_stopped_note_returns_only_on_a_mono_channel() {
    for stop in [Receiver::stop, Receiver::stop_fading] {
        let mut rig = Rig::new(POLY);
        rig.control_change(0, 64, 127);
        rig.note_on(0, 60);
        stop(&mut rig.receiver, 1);
        assert_eq!(rig.receiver.keys_down(channel(0)).count(), 0);
        assert_eq!(rig.control_change(0, 64, 0), []);

        let mut rig = Rig::new(MONO);
        rig.note_on(0, 60);
        rig.note_on(0, 62);
        stop(&mut rig.receiver, 2);
        assert_eq!(rig.receiver.keys_down(channel(0)).count(), 2);
        let events = rig.note_off(0, 62);
        assert!(
            matches!(events[..], [Event::Start(Note { id: 1, .. })]),
            "{events:?}"
        );
    }
}

/// Every position the receiver keeps of a pedal or switch is among [`SWITCH_CONTROLLERS`], so
/// lifting those lifts all.
#[test]
fn lifting_the_switch_controllers_lifts_every_position_kept() {
    let mut rig = Rig::new(POLY);
    for controller in 64..=69 {
        rig.control_change(0, controller, 127);
    }
    let kept = |rig: &Rig| {
        let receiver = &rig.receiver;
        let on = channel(0);
        [
            receiver.is_damper_down(on),
            receiver.is_portamento_on(on),
            receiver.is_sostenuto_down(on),
            receiver.is_soft_down(on),
            receiver.is_legato_on(on),
            receiver.is_hold_2_down(on),
        ]
    };
    assert_eq!(kept(&rig), [true; 6]);
    for controller in SWITCH_CONTROLLERS {
        rig.control_change(0, controller.get(), 0);
    }
    assert_eq!(kept(&rig), [false; 6]);
}

/// Under [`PedalsAndModes::Keep`] a pedal keeps no note and lets none go: a Note Off releases
/// with the pedals down, and no switch or glide source is read.
#[test]
fn kept_pedals_and_switches_move_no_note() {
    let mut receiver = Receiver::<u32>::new(POLY.with_pedals_and_modes(PedalsAndModes::Keep));
    let on = channel(0);
    for number in [64, 65, 66, 67, 68, 69, 84] {
        let number = ControllerNumber::new(number).unwrap();
        assert!(receiver.control_change(on, number, U7::MAX).is_empty());
    }
    assert!(!receiver.is_damper_down(on));
    assert!(!receiver.is_sostenuto_down(on));
    assert!(!receiver.is_soft_down(on));
    assert!(!receiver.is_hold_2_down(on));
    assert!(!receiver.is_portamento_on(on));
    assert!(!receiver.is_legato_on(on));
    assert_eq!(receiver.portamento_source(on), None);
    receiver.note_on(on, key(60), VELOCITY, 1);
    let events = receiver.note_off(on, key(60), U7::MIN, |_| None).events;
    assert!(
        matches!(events, [Event::Release { id: 1, .. }]),
        "{events:?}"
    );
}

/// Under [`PedalsAndModes::Keep`] the Channel Mode messages end no note and change no mode, and
/// what the caller does itself still acts.
#[test]
fn kept_mode_messages_end_no_note_and_change_no_mode() {
    let mut receiver = Receiver::<u32>::new(POLY.with_pedals_and_modes(PedalsAndModes::Keep));
    let on = channel(0);
    receiver.note_on(on, key(60), VELOCITY, 1);
    let mode = receiver.mode_settings(on);
    for number in 120..=127 {
        let number = ControllerNumber::new(number).unwrap();
        let events = receiver.control_change(on, number, U7::new(1).unwrap());
        assert!(events.is_empty(), "{number:?}: {events:?}");
        assert_eq!(receiver.mode_settings(on), mode, "{number:?}");
    }
    assert!(receiver.keys_down(on).any(|key| key.id == 1));
    let events = receiver.turn_voices_off(on);
    assert!(
        matches!(events, [Event::Release { id: 1, .. }]),
        "{events:?}"
    );
}
