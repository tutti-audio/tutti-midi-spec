//! What a start in the middle sends.

use core::num::NonZeroUsize;

use tutti_midi_receiver::midi1::receiver as midi1;
use tutti_midi_receiver::{self as receiver, ChannelSettings, Receiver};
use tutti_smf_player::PastEnd;

use super::*;

/// Spec: rp-003/dg/p.17#5
#[test]
fn a_start_in_the_middle_first_sends_what_is_in_force_there() {
    let smf = file(
        [
            (0, midi(1, program(12))),
            (0, midi(1, cc(7, 10))),
            // A maker's own message, which is not state.
            (0, sys(&[0x43, 0x10, 0x01])),
            (BEAT, midi(1, on(60))),
            (BEAT, midi(1, cc(7, 30))),
            (BEAT, midi(1, bend(0))),
            (3 * BEAT, midi(1, off(60))),
        ],
        4 * BEAT,
    );
    let mut player = player(&smf, Config::new());
    player.start_at(Beat::new(2.0), micros(0)).unwrap();
    let sent = play_until(&mut player, 500_000);
    let (chased, music): (Vec<_>, Vec<_>) = sent.into_iter().partition(|&(at, _)| at == 0);
    let chased = packets(&chased);
    // The last volume and the bend, the program, and neither the note nor the maker's message.
    assert_eq!(chased.len(), 3, "{chased:?}");
    for expected in [program(12), cc(7, 30), bend(0)] {
        assert!(chased.contains(&packet(1, expected)), "{expected:?}");
    }
    assert_eq!(music, [(500_000, packet(1, off(60)))]);

    assert_eq!(
        player.start_at(Beat::new(5.0), micros(0)),
        Err(PastEnd {
            end: Beat::new(4.0)
        })
    );
}

/// A Bank Select waits for its Program Change (M2-104 Appendix D.3.4), so a start between the
/// two sends the bank that waits, and the program of the file then finds it.
#[test]
fn a_start_between_bank_select_and_program_change_sends_the_bank() {
    let smf = file(
        [
            (0, midi(1, cc(0, 121))),
            (0, midi(1, cc(32, 2))),
            (BEAT, midi(1, program(10))),
        ],
        2 * BEAT,
    );
    let mut player = player(&smf, Config::new());
    player.start_at(Beat::new(0.5), micros(0)).unwrap();
    let sent = packets(&play_until(&mut player, 250_000));
    assert_eq!(
        sent,
        [
            packet(1, cc(0, 121)),
            packet(1, cc(32, 2)),
            packet(1, program(10))
        ]
    );
}

/// Spec: rp-033/5.2#1
#[test]
fn what_the_player_does_not_understand_is_left_to_the_device() {
    let smf = file(
        [
            (
                0,
                Event::Meta(meta::Event::text(meta::TextType::Text, "words")),
            ),
            (0, sys(&[0x43, 0x10, 0x01])),
            (0, midi(0, cc(3, 3))),
        ],
        BEAT,
    );
    let mut player = player(&smf, Config::new());
    let sent = packets(&play(&mut player));
    assert_eq!(sent[0], exclusive(&[0x43, 0x10, 0x01])[0]);
    assert_eq!(sent[1], packet(0, cc(3, 3)));
    assert_eq!(player.not_sent(), []);
}

/// A repeat puts the bank back too: the program the file opens with, which names no bank, plays
/// the bank it played the first time.
#[test]
fn a_repeat_plays_the_first_program_on_the_bank_it_had() {
    let smf = file(
        [
            (0, midi(1, program(5))),
            (BEAT, midi(1, cc(0, 8))),
            (BEAT, midi(1, program(9))),
        ],
        2 * BEAT,
    );
    let mut player = player(&smf, Config::new().with_repeat(true));
    let settings = ChannelSettings::DEFAULT;
    let notes = midi1::Config::new(NonZeroUsize::new(1).unwrap());
    let mut device = Receiver::<u32>::new(Group::MIN, receiver::Config::new(notes, settings));
    let mut hear = |sent: Vec<(u64, Ump)>| {
        for (_, packet) in sent {
            let Ok(Message::Midi1ChannelVoice(address, voice)) = packet.decode() else {
                continue;
            };
            if let Some(voice) = device.translate(address.channel, voice) {
                device.receive(address.channel, voice, 0, |_| None);
            }
        }
        let heard = device.channel(channel(1)).program().unwrap();
        let bank = heard
            .bank
            .map_or((0, 0), |bank| (bank.msb.get(), bank.lsb.get()));
        (heard.number.get(), bank)
    };
    player.start(micros(0));
    assert_eq!(hear(play_until(&mut player, 999_999)), (9, (8, 0)));
    assert_eq!(hear(play_until(&mut player, 1_000_000)), (5, (0, 0)));
}

/// Notes before the first Program Change play the preset the device starts with, so a repeat
/// puts that back before them.
#[test]
fn a_repeat_plays_the_notes_before_the_first_program_change_on_program_0() {
    let smf = file(
        [
            (0, midi(1, on(60))),
            (BEAT / 2, midi(1, off(60))),
            (BEAT, midi(1, program(9))),
        ],
        2 * BEAT,
    );
    let mut player = player(&smf, Config::new().with_repeat(true));
    player.start(micros(0));
    // The first lap leaves the device's preset alone until the file changes it.
    let first = packets(&play_until(&mut player, 999_999));
    assert_eq!(first.first(), Some(&packet(1, on(60))));
    assert_eq!(first.last(), Some(&packet(1, program(9))));
    let second = packets(&play_until(&mut player, 1_000_000));
    assert_eq!(second, [packet(1, program(0)), packet(1, on(60))]);
}
