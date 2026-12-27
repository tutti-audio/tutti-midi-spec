//! What a start in the middle sends.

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
