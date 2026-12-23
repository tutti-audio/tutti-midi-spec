//! What the caller does to the receiver's notes and channels apart from messages, and the chase.

use tutti_mpe::receiver::{Event, Receiver};
use tutti_ump::{Group, Message, Ump};

use crate::support::*;

/// A releasing by the caller keeps the Member Channel's bend as a Note Off does, and the note
/// goes on following the Manager Channel.
///
/// Spec: m1-100/rx/released-note
#[test]
fn a_note_the_caller_releases_keeps_its_member_values() {
    let mut receiver = lower_zone(7);
    start(&mut receiver, 2, 60, 1);
    feed(&mut receiver, 2, pitch_bend(0x3FFF));
    receiver.release(1);
    feed(&mut receiver, 2, pitch_bend(0x2000));
    assert_eq!(pitch(&receiver, 1), 108.0);
    feed(&mut receiver, 1, pitch_bend(0x3FFF));
    assert_eq!(pitch(&receiver, 1), 110.0);
    assert_eq!(receiver.pitch_bend(1).map(|bend| bend.get()), Some(50.0));
}

/// Active Sensing's end releases every note of both zones, once.
#[test]
fn turning_voices_off_releases_every_zones_notes() {
    let mut receiver = lower_zone(7);
    configure(&mut receiver, 16, 7);
    start(&mut receiver, 2, 60, 1);
    start(&mut receiver, 15, 62, 2);
    assert_eq!(
        receiver.turn_voices_off(),
        [Event::Release(1), Event::Release(2)]
    );
    assert_eq!(receiver.turn_voices_off(), []);
}

/// Resetting the controls keeps the zones and their sensitivities, and nothing a channel was
/// told: a new note sounds at its key.
#[test]
fn resetting_the_controls_keeps_the_zones_and_their_sensitivities() {
    let mut receiver = lower_zone(7);
    sensitivity(&mut receiver, 2, 12);
    feed(&mut receiver, 2, pitch_bend(0x3FFF));
    feed(&mut receiver, 2, control_change(126, 1));
    start(&mut receiver, 2, 60, 1);
    receiver.reset_controls();
    assert_eq!(receiver.expression(1), None);
    start(&mut receiver, 2, 60, 2);
    start(&mut receiver, 2, 62, 3);
    assert_eq!(pitch(&receiver, 2), 60.0);
    assert_eq!(pitch(&receiver, 3), 62.0);
    feed(&mut receiver, 2, pitch_bend(0x3FFF));
    assert_eq!(pitch(&receiver, 2), 72.0);
}

/// A fresh receiver fed the chase has both zones, their sensitivities, the Mono mode a message
/// switched one to and what every channel was told: a note struck on it sounds as on the
/// original, and it chases the same packets.
#[test]
fn a_fresh_receiver_fed_the_chase_is_as_the_original() {
    let mut original = lower_zone(5);
    configure(&mut original, 16, 4);
    sensitivity(&mut original, 1, 5);
    sensitivity(&mut original, 3, 24);
    feed(&mut original, 2, control_change(126, 1));
    for (channel, message) in [
        (1, pitch_bend(0x3FFF)),
        (3, pitch_bend(0x0000)),
        (3, pressure(77)),
        (16, control_change(74, 100)),
    ] {
        feed(&mut original, channel, message);
    }
    let chase = |receiver: &Mpe| {
        let mut packets = Vec::<Ump>::new();
        receiver.chase(|ump| packets.push(ump));
        packets
    };
    let packets = chase(&original);
    assert!(packets.len() <= Mpe::CHASE_MESSAGES);
    let mut successor: Mpe = Receiver::new(Group::MIN, core::num::NonZeroUsize::new(32).unwrap());
    for ump in &packets {
        let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() else {
            panic!("{ump:?}");
        };
        successor.receive(address.channel, voice);
    }
    assert_eq!(successor.layout(), original.layout());
    for receiver in [&mut original, &mut successor] {
        start(receiver, 3, 60, 1);
        start(receiver, 15, 60, 2);
        // Mono on the Lower Zone: the second note of a channel takes the first's place.
        start(receiver, 2, 64, 3);
        let second = start(receiver, 2, 65, 4);
        assert_eq!(stopped(&second), [3]);
    }
    for id in [1, 2, 4] {
        assert_eq!(successor.expression(id), original.expression(id), "{id}");
    }
    assert_eq!(pitch(&successor, 1), 60.0 - 24.0 + 5.0);
    assert_eq!(chase(&successor), packets);
}
