//! The list of events a call starts, the sounds it says are over, and what changed.

use tutti_midi_receiver::Changes;
use tutti_midi_receiver::midi1::control_change::ControllerNumber;
use tutti_midi_set::Set;
use tutti_midi1::parameter_number::PitchBendSensitivity;

use super::*;

/// A caller that keeps its voices by channel and cuts them by [`Event::SoundOff`] alone.
#[derive(Default)]
struct Cutter {
    voices: Vec<(u32, MidiChannel)>,
    cuts: Vec<MidiChannel>,
}

impl Cutter {
    fn hear(&mut self, receiver: &mut Receiver<u32>) {
        while let Some(event) = receiver.next_event() {
            match event {
                Event::Note(midi1::Event::Start(note)) => {
                    self.voices.push((note.id, note.channel));
                }
                Event::SoundOff { channel } => {
                    self.voices.retain(|&(_, on)| on != channel);
                    self.cuts.push(channel);
                }
                _ => {}
            }
        }
    }
}

/// A receiver with a sounding note and a released one on channel 0 and one note on channel 1,
/// and the caller that heard them.
fn sounding() -> (Receiver<u32>, Cutter) {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    let mut cutter = Cutter::default();
    for (on, message, id) in [
        (0, note_on(60), 1),
        (0, note_off(60), 9),
        (0, note_on(62), 2),
        (1, note_on(64), 3),
    ] {
        receiver.receive(channel(on), message, id, |_| None);
        cutter.hear(&mut receiver);
    }
    (receiver, cutter)
}

/// Each call that ends the sounds of a channel at once says so, so a caller that cuts by
/// nothing else has none left there. All Sound Off is MIDI 1.0 Detailed Specification 4.2.1
/// p.25.
#[test]
fn every_call_that_ends_sounds_at_once_cuts_them() {
    type Call = fn(&mut Receiver<u32>);
    let calls: [(&str, Call, &[u8]); 4] = [
        (
            "All Sound Off",
            |receiver| {
                receiver.receive(channel(0), control_change(120, 0), 9, |_| None);
            },
            &[1],
        ),
        ("clear_channel", |r| r.clear_channel(channel(0)), &[1]),
        (
            "restore",
            |receiver| {
                let fresh = Receiver::<u32>::new(Group::MIN, POLY).checkpoint();
                receiver.restore(&fresh).expect("the same capacity");
            },
            &[],
        ),
        ("reset", Receiver::reset, &[]),
    ];
    for (name, call, left) in calls {
        let (mut receiver, mut cutter) = sounding();
        call(&mut receiver);
        cutter.hear(&mut receiver);
        let channels: Vec<u8> = cutter.voices.iter().map(|&(_, on)| on.get()).collect();
        assert_eq!(channels, left, "{name}");
    }
}

/// A call that releases the notes, or touches none, cuts nothing: their release tails ring
/// out.
#[test]
fn a_call_that_releases_or_touches_no_note_cuts_nothing() {
    type Call = fn(&mut Receiver<u32>);
    let calls: [(&str, Call); 3] = [
        ("turn_voices_off", |r| {
            r.turn_voices_off();
        }),
        ("reset_channel", |r| r.reset_channel(channel(0))),
        ("All Notes Off", |receiver| {
            receiver.receive(channel(0), control_change(123, 0), 9, |_| None);
        }),
    ];
    for (name, call) in calls {
        let (mut receiver, mut cutter) = sounding();
        call(&mut receiver);
        cutter.hear(&mut receiver);
        assert_eq!(cutter.cuts, [], "{name}");
        assert_eq!(cutter.voices.len(), 3, "{name}");
    }
}

/// What a caller does to a note while it takes a list leaves the rest of the list; the next
/// call that reports events starts another.
#[test]
fn a_list_stays_until_a_call_starts_another() {
    let (mut receiver, _) = sounding();
    receiver.receive(channel(0), control_change(120, 0), 9, |_| None);
    assert_eq!(
        receiver.next_event(),
        Some(Event::Note(midi1::Event::Stop(1)))
    );
    receiver.release(2);
    receiver.stop(2);
    receiver.stop_fading(3);
    receiver.end(3);
    assert_eq!(
        receiver.next_event(),
        Some(Event::Note(midi1::Event::Stop(2)))
    );
    receiver.receive(channel(0), bend(0), 9, |_| None);
    assert!(matches!(
        receiver.next_event(),
        Some(Event::ChannelPitch { .. })
    ));
    assert_eq!(receiver.next_event(), None);
}

/// The changes build up until they are taken, and name each controller told, also one told the
/// value it had. A Reset All Controllers names what RP-015 returns, changed or not.
#[test]
fn changes_build_up_until_taken() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);
    let modulation = ControllerNumber::MODULATION_WHEEL;
    for on in [0, 1] {
        receiver.receive(channel(on), control_change(7, 100), 1, |_| None);
    }
    receiver.receive(channel(0), control_change(1, 0), 1, |_| None);
    let changes = receiver.take_changes();
    assert_eq!(changes.channels, Set::from_iter([channel(0), channel(1)]));
    assert_eq!(
        changes.controllers,
        Set::from_iter([ControllerNumber::CHANNEL_VOLUME, modulation])
    );
    assert_eq!(receiver.take_changes(), Changes::default());

    receiver.receive(channel(0), control_change(121, 0), 1, |_| None);
    let changes = receiver.take_changes();
    for controller in [modulation, ControllerNumber::DAMPER_PEDAL] {
        assert!(changes.controllers.contains(controller), "{controller:?}");
    }
    assert!(
        !changes
            .controllers
            .contains(ControllerNumber::CHANNEL_VOLUME)
    );
}

/// What is not yet taken is the receiver's state, so a copy made between a message and the
/// take has it: the events left of the list, and the changes.
#[test]
fn a_clone_keeps_what_is_not_taken() {
    let (mut receiver, _) = sounding();
    let _ = receiver.take_changes();
    receiver.receive(channel(0), control_change(7, 3), 9, |_| None);
    receiver.receive(channel(0), control_change(120, 0), 9, |_| None);
    assert_eq!(
        receiver.next_event(),
        Some(Event::Note(midi1::Event::Stop(1)))
    );
    let mut copy = receiver.clone();
    let left = receiver.events();
    assert_eq!(left.len(), 2);
    assert_eq!(copy.events(), left);
    let changes = receiver.take_changes();
    assert!(
        changes
            .controllers
            .contains(ControllerNumber::CHANNEL_VOLUME)
    );
    assert_eq!(copy.take_changes(), changes);
}

/// A call that moves a channel's setting without a message names that channel, and so does a
/// Control Change [`Receiver::translate`] takes up into a later message.
#[test]
fn a_call_that_changes_a_setting_names_its_channel() {
    let mut receiver = Receiver::<u32>::new(Group::MIN, POLY);

    receiver.reset_controllers(channel(3));
    assert_eq!(receiver.take_changes().channels, Set::from([channel(3)]));

    receiver.set_pitch_bend_sensitivity(
        channel(5),
        PitchBendSensitivity::from_semitones(U7::new(12).unwrap()),
    );
    assert_eq!(receiver.take_changes().channels, Set::from([channel(5)]));

    let bank = tutti_midi1::channel_voice::Message::ControlChange {
        controller: ControllerNumber::BANK_SELECT,
        value: U7::MIN,
    };
    assert_eq!(receiver.translate(channel(7), bank), None);
    assert_eq!(receiver.take_changes().channels, Set::from([channel(7)]));
}
