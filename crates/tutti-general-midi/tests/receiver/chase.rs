//! What a fresh receiver is told of this one.

use tutti_ump::Message;

use super::*;

/// The messages of a chase, decoded.
fn chased(rig: &Rig) -> Vec<(u8, ChannelVoice)> {
    let mut messages = Vec::new();
    rig.receiver.chase(|ump| match ump.decode() {
        Ok(Message::Midi2ChannelVoice(address, voice)) => {
            assert_eq!(address.group, Group::MIN);
            messages.push((address.channel.get(), voice));
        }
        other => panic!("MIDI 2.0 voice: {other:?}"),
    });
    messages
}

/// The chase is addressed to the receiver's Group. A Rhythm Channel stays polyphonic (GM2
/// section 2.5), so a monophonic device's chase carries no mode for it.
#[test]
fn a_chase_is_addressed_to_its_group_and_carries_no_rhythm_channels_mode() {
    let group = Group::new(3).unwrap();
    let mut receiver = Receiver::<u32>::new(group, two_rhythm_channels(true));
    let mut messages = Vec::new();
    receiver.chase(|ump| messages.push(ump));
    assert_eq!(messages, []);
    let pressure = ChannelVoice::ChannelPressure(ControlValue::MAX);
    receiver.receive(channel(9), pressure, 1, |_| None);
    receiver.receive(channel(0), pressure, 2, |_| None);
    let orchestra = program_change(48, Some(PERCUSSION_BANK));
    receiver.receive(channel(9), orchestra, 3, |_| None);
    receiver.chase(|ump| messages.push(ump));
    let channels: Vec<(Group, u8)> = messages
        .iter()
        .map(|ump| match ump.decode() {
            Ok(Message::Midi2ChannelVoice(address, _)) => (address.group, address.channel.get()),
            other => panic!("MIDI 2.0 voice: {other:?}"),
        })
        .collect();
    // Channel 10's pressure is ignored there: it has its Drum Set alone to chase.
    assert_eq!(channels, [(group, 0), (group, 9)]);
}

/// A successor fed the chase has each channel's role, Drum Set and what it was told, the
/// controllers of a channel that changed role included.
#[test]
fn a_chase_gives_a_fresh_receiver_the_roles() {
    let mut rig = Rig::new(config());
    rig.send(10, control_change(65, 127));
    rig.drum_set(10, 48);
    rig.send(9, control_change(68, 0));
    rig.send(9, program_change(7, Some(SOUND_SET_BANK)));
    rig.send(9, control_change(65, 127));
    let mut successor = Rig::new(config());
    for (on, voice) in chased(&rig) {
        successor.send(on, voice);
    }
    assert_eq!(successor.receiver.role(channel(9)), Role::Melody);
    assert_eq!(successor.receiver.role(channel(10)), Role::Rhythm);
    for on in [9, 10] {
        assert!(
            successor.channel_notes().is_portamento_on(channel(on)),
            "{on}"
        );
    }
    assert_eq!(chased(&successor), chased(&rig));
    // Orchestra: its note 88 takes a Note Off there too.
    let id = successor.strike(10, 88);
    assert_eq!(successor.lift(10, 88), [id]);
}

/// A successor of `writer`, built with `config` and fed its chase.
fn succeed(writer: &Rig, config: Config) -> Rig {
    let mut successor = Rig::new(config);
    for (on, voice) in chased(writer) {
        successor.send(on, voice);
    }
    successor
}

/// A Channel that started as a Rhythm Channel and is now a Melody Channel is told its mode
/// after its role: a Rhythm Channel does not take Mono Mode On (GM2 section 2.5).
#[test]
fn a_mono_channel_that_started_as_rhythm_keeps_mono() {
    for config in [
        config(),
        two_rhythm_channels(false),
        two_rhythm_channels(true),
    ] {
        let mut rig = Rig::new(config);
        rig.send(9, program_change(0, Some(SOUND_SET_BANK)));
        rig.send(9, control_change(126, 1));
        let successor = succeed(&rig, config);
        assert_eq!(successor.receiver.role(channel(9)), Role::Melody);
        assert!(successor.channel_notes().is_mono(channel(9)), "{config:?}");
    }
}

/// A Channel that started as a Rhythm Channel, was a Melody Channel for a while and is a Rhythm
/// Channel again keeps what it was told in between: the mode, the wheel and the Legato
/// Footswitch, none of which a Rhythm Channel takes.
#[test]
fn a_rhythm_channel_keeps_what_it_was_told_as_a_melody_channel() {
    for config in [config(), two_rhythm_channels(true)] {
        let mut rig = Rig::new(config);
        rig.send(9, program_change(0, Some(SOUND_SET_BANK)));
        rig.send(9, control_change(126, 1));
        rig.send(9, bend(0xC000_0000));
        rig.send(9, control_change(68, 127));
        rig.drum_set(9, 48);
        let successor = succeed(&rig, config);
        assert_eq!(successor.receiver.role(channel(9)), Role::Rhythm);
        assert!(successor.channel_notes().is_mono(channel(9)), "{config:?}");
        assert!(successor.channel_notes().is_legato_on(channel(9)));
        assert_eq!(successor.state(9), rig.state(9));
        assert_eq!(chased(&successor), chased(&rig));
    }
}
