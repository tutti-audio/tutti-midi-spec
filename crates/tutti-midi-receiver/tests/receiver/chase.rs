//! What a receiver tells its successor.

use tutti_midi_set::Set;
use tutti_midi1::channel_mode::Mode;
use tutti_ump::Message;

use super::*;

/// The messages a chase writes, as their channel and message.
fn chase(rig: &Rig) -> Vec<(u8, ChannelVoice)> {
    let mut messages = Vec::new();
    rig.receiver.chase(|ump| match ump.decode() {
        Ok(Message::Midi2ChannelVoice(address, voice)) => {
            assert_eq!(address.group, Group::MIN);
            messages.push((address.channel.get(), voice));
        }
        other => panic!("a chase message is MIDI 2.0 channel voice: {other:?}"),
    });
    messages
}

/// A receiver fed the chase has every channel's state, pedals, switches, waiting Portamento
/// Control and modes.
#[test]
fn a_fresh_receiver_fed_the_chase_has_the_same_channels() {
    let mut a = Rig::new(POLY);
    for (on, controller, value) in [
        (0, 7, 33),
        (0, 39, 5),
        (0, 10, 100),
        (0, 11, 60),
        (0, 1, 90),
        (0, 33, 17),
        (0, 5, 40),
        (0, 65, 127),
        (0, 67, 127),
        (0, 68, 127),
        (0, 69, 127),
        (0, 64, 127),
        (0, 84, 61),
        (3, 7, 12),
        (4, 126, 1),
        (15, 42, 99),
    ] {
        a.send(on, control_change(controller, value));
    }
    a.send(2, registered(0, (7 << 25) | (25 << 18)));
    a.send(2, registered(1, 0x1234 << 18));
    a.send(2, registered(2, 70 << 25));
    a.send(2, registered(3, 5 << 25));
    a.send(2, registered(4, 2 << 25));
    a.send(2, registered(5, (3 << 25) | (64 << 18)));
    a.send(2, bend(0xC000_0000));
    a.send(
        2,
        ChannelVoice::ChannelPressure(ControlValue::new(0x4000_0000)),
    );

    let messages = chase(&a);
    assert!(messages.len() <= a.receiver.config().chase_messages());
    let mut b = Rig::new(POLY);
    for (on, voice) in messages {
        b.send(on, voice);
    }
    for number in 0..16 {
        let on = channel(number);
        assert_eq!(b.receiver.channel(on), a.receiver.channel(on), "{number}");
        let (a, b) = (a.receiver.channel_notes(), b.receiver.channel_notes());
        assert_eq!(
            (
                b.mode(on),
                b.is_damper_down(on),
                b.is_soft_down(on),
                b.is_portamento_on(on),
                b.is_hold_2_down(on),
                b.is_legato_on(on),
                b.portamento_source(on),
            ),
            (
                a.mode(on),
                a.is_damper_down(on),
                a.is_soft_down(on),
                a.is_portamento_on(on),
                a.is_hold_2_down(on),
                a.is_legato_on(on),
                a.portamento_source(on),
            ),
            "{number}"
        );
    }
}

/// A receiver nobody told anything has nothing to chase.
#[test]
fn a_fresh_receiver_chases_nothing() {
    assert_eq!(chase(&Rig::new(POLY)), []);
}

/// The mode of the Basic Channel is carried both ways, Omni and Mono, and `reset` returns the
/// configured one.
#[test]
fn a_moved_mode_of_the_basic_channel_is_chased() {
    let one = |mode| Config {
        channel_notes: POLY
            .channel_notes
            .with_basic_channels(midi1::BasicChannels::One {
                channel: channel(2),
                mode,
            }),
        ..POLY
    };
    for (moved, mode) in [(125, Mode::OmniOnPoly), (126, Mode::OmniOffMono)] {
        let mut a = Rig::new(one(Mode::OmniOffPoly));
        a.send(2, control_change(moved, 1));
        let mut b = Rig::new(one(Mode::OmniOffPoly));
        for (on, voice) in chase(&a) {
            b.send(on, voice);
        }
        assert_eq!(b.receiver.channel_notes().mode(channel(2)), mode);
        b.receiver.reset();
        assert_eq!(
            b.receiver.channel_notes().mode(channel(2)),
            Mode::OmniOffPoly
        );
    }
}

/// [`Receiver::chase_from`] writes what tells a successor whose channels were given other
/// initial values and modes: here every channel in Mono with a narrower Volume, told of a
/// writer in Poly, whose channel 4 alone is in Mono.
#[test]
fn a_chase_from_a_status_brings_a_successor_in_that_status_here() {
    let status = ChannelSettings::DEFAULT.with_midi1(
        ControllerNumber::CHANNEL_VOLUME,
        const { U7::new(10).unwrap() },
    );
    let every: Set<MidiChannel> = MidiChannel::all().collect();
    let mut a = Rig::new(POLY);
    a.send(4, control_change(126, 1));
    let mut b = Rig::new(POLY);
    for on in MidiChannel::all() {
        b.receiver.reset_channel(on, &status);
        b.receiver.set_mono(on, true);
    }
    let mut messages = Vec::new();
    a.receiver
        .chase_from(&status, every, |ump| messages.push(ump));
    for ump in messages {
        let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() else {
            panic!("a chase message is MIDI 2.0 channel voice")
        };
        b.send(address.channel.get(), voice);
    }
    for on in MidiChannel::all() {
        let differs = b.receiver.items(on).differences(&a.receiver.items(on));
        assert!(differs.is_empty(), "{on:?}: {differs:?}");
        assert_eq!(
            b.receiver.channel_notes().mode(on),
            a.receiver.channel_notes().mode(on),
            "{on:?}"
        );
    }
}

/// A pedal or switch is chased in the position the channel notes have it in: with the value the
/// channel was told where that says the same, and not at all once the position was forgotten.
#[test]
fn a_pedal_is_chased_in_the_position_the_notes_have_it() {
    let mut a = Rig::new(POLY);
    a.send(0, control_change(64, 100));
    a.send(0, control_change(66, 90));
    let successor = |a: &Rig| {
        let mut b = Rig::new(POLY);
        for (on, voice) in chase(a) {
            b.send(on, voice);
        }
        b
    };
    let b = successor(&a);
    let notes = b.receiver.channel_notes();
    assert!(notes.is_damper_down(channel(0)) && notes.is_sostenuto_down(channel(0)));
    for controller in [ControllerNumber::DAMPER_PEDAL, ControllerNumber::SOSTENUTO] {
        assert_eq!(
            b.receiver.channel(channel(0)).controller(controller),
            a.receiver.channel(channel(0)).controller(controller)
        );
    }
    a.receiver.forget_notes();
    let b = successor(&a);
    assert!(!b.receiver.channel_notes().is_damper_down(channel(0)));
}
