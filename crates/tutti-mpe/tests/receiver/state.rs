//! What the caller does to the receiver's notes and channels apart from messages, and the chase.

use core::num::NonZeroUsize;

use tutti_midi1::channel_voice;
use tutti_mpe::receiver::{Event, Receiver, Scope};
use tutti_ump::midi2::{ChannelVoice, Velocity};
use tutti_ump::{Group, Message, Ump};
use tutti_units::Losses;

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

/// A System Reset stops every note, a released one too, resets the controls of each channel of
/// a zone and leaves no zone, as a new receiver has none. The count of dropped notes stays.
///
/// Spec: m1/rx/system-reset
#[test]
fn a_system_reset_stops_every_note_and_leaves_no_zone() {
    let mut receiver: Mpe = Receiver::new(Group::MIN, NonZeroUsize::new(2).unwrap());
    configure(&mut receiver, 1, 3);
    configure(&mut receiver, 16, 2);
    for (on, number, id) in [(2, 60, 1), (3, 62, 2), (15, 64, 3)] {
        start(&mut receiver, on, number, id);
    }
    assert_eq!(release(&mut receiver, 3, 62), Some(2));
    let losses = receiver.losses();
    assert_ne!(losses, Losses::ZERO);

    let events = receiver.system_reset().to_vec();
    assert_eq!(stopped(&events), [2, 3]);
    assert_eq!(reset_channels(&events), [1, 2, 3, 4, 14, 15, 16]);
    assert_eq!(receiver.layout(), None);
    assert_eq!(receiver.expression(2), None);
    assert_eq!(receiver.expression(3), None);
    assert_eq!(receiver.losses(), losses);
    assert_eq!(
        feed(&mut receiver, 2, pitch_bend(0x3FFF)).0,
        Some(Scope::Conventional)
    );
    assert_eq!(receiver.system_reset(), []);
}

/// Zones given after a System Reset start as on a new receiver: at the sensitivities they are
/// given with, in Mode 3, with nothing a channel was told before.
///
/// Spec: m1/rx/system-reset
#[test]
fn zones_given_after_a_system_reset_carry_nothing_over() {
    let mut receiver = lower_zone(7);
    let given = receiver.layout().copied();
    sensitivity(&mut receiver, 1, 12);
    sensitivity(&mut receiver, 2, 12);
    feed(&mut receiver, 2, control_change(126, 1));
    feed(&mut receiver, 2, pitch_bend(0x3FFF));
    feed(&mut receiver, 1, pressure(90));

    receiver.system_reset();
    receiver.set_layout(given);
    start(&mut receiver, 2, 60, 1);
    assert!(stopped(&start(&mut receiver, 2, 62, 2)).is_empty());
    assert_eq!(pitch(&receiver, 1), 60.0);
    assert_eq!(pressure_of(&receiver, 1), 0);
    feed(&mut receiver, 2, pitch_bend(0x3FFF));
    assert_eq!(pitch(&receiver, 1), 108.0);
    feed(&mut receiver, 1, pitch_bend(0x3FFF));
    assert_eq!(pitch(&receiver, 1), 110.0);
}

/// A parameter selected before a System Reset is selected no more, and a High Resolution
/// Velocity Prefix from before it gives no later note its bits.
///
/// Spec: m1/rx/system-reset
#[test]
fn a_system_reset_forgets_an_unfinished_controller_sequence() {
    let mut receiver = lower_zone(7);
    // RPN 6 is selected with no Data Entry yet.
    feed(&mut receiver, 1, control_change(101, 0));
    feed(&mut receiver, 1, control_change(100, 6));
    feed(&mut receiver, 2, control_change(88, 127));

    receiver.system_reset();
    feed(&mut receiver, 1, control_change(6, 7));
    assert_eq!(receiver.layout(), None);
    let on = channel_voice::Message::note_on(key(60), u7(64));
    assert_eq!(
        receiver.translate(channel(2), on),
        Some(ChannelVoice::note_on(key(60), Velocity::new(0x8000)))
    );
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

/// A routed CC 74 leaves each note's timbre where it was and moves its routed position, the two
/// Channels' combined, a Member Channel's up to the Note Off; given back, the third dimension
/// is at the centre.
///
/// Spec: m1-100/rx/routed-third-dimension
#[test]
fn a_routed_cc_74_moves_the_routed_position_and_no_timbre() {
    let mut receiver = lower_zone(3);
    feed(&mut receiver, 2, control_change(74, 90));
    start(&mut receiver, 2, 60, 1);
    let position = |receiver: &Mpe| receiver.routed_position(1).map(|at| at.to_u7().get());
    assert_eq!(receiver.route_timbre(channel(2), true), []);
    assert_eq!(position(&receiver), Some(90));
    let (_, events) = feed(&mut receiver, 2, control_change(74, 30));
    assert_eq!(events, []);
    assert_eq!(timbre_of(&receiver, 1), 90);
    assert_eq!(position(&receiver), Some(30));
    // The Manager Channel routes nothing: its CC 74 offsets both.
    feed(&mut receiver, 1, control_change(74, 74));
    assert_eq!(timbre_of(&receiver, 1), 100);
    assert_eq!(position(&receiver), Some(40));
    release(&mut receiver, 2, 60);
    feed(&mut receiver, 2, control_change(74, 127));
    assert_eq!(position(&receiver), Some(40));
    feed(&mut receiver, 1, control_change(74, 64));

    start(&mut receiver, 2, 62, 2);
    let events = receiver.route_timbre(channel(2), false).to_vec();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(timbre_of(&receiver, 2), 64);
    feed(&mut receiver, 2, control_change(74, 30));
    assert_eq!(timbre_of(&receiver, 2), 30);
}

/// A successor fed the kept timbre, then routed, then the controls has both the timbre and the
/// position of a routed CC 74.
#[test]
fn a_chase_carries_the_kept_timbre_and_the_routed_position() {
    let mut original = lower_zone(3);
    feed(&mut original, 2, control_change(74, 90));
    original.route_timbre(channel(2), true);
    feed(&mut original, 2, control_change(74, 30));
    let mut successor: Mpe = Receiver::new(Group::MIN, NonZeroUsize::new(8).unwrap());
    let mut kept = Vec::<Ump>::new();
    original.chase_configuration(|ump| kept.push(ump));
    original.chase_kept_timbre(|ump| kept.push(ump));
    let mut controls = Vec::<Ump>::new();
    original.chase_controls(|ump| controls.push(ump));
    for (packets, routes) in [(kept, true), (controls, false)] {
        for ump in packets {
            let Ok(Message::Midi2ChannelVoice(address, voice)) = ump.decode() else {
                panic!("{ump:?}");
            };
            successor.receive(address.channel, voice);
        }
        if routes {
            successor.route_timbre(channel(2), true);
        }
    }
    start(&mut successor, 2, 60, 1);
    assert_eq!(timbre_of(&successor, 1), 90);
    assert_eq!(
        successor.routed_position(1).map(|at| at.to_u7().get()),
        Some(30)
    );
}
