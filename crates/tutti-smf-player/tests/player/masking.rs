//! Scalable Polyphony: the channels a player mutes.

use super::*;

/// A Maximum Instantaneous Polyphony message of pairs of channel and value, in priority order.
fn mip(pairs: &[(u8, u8)]) -> Vec<u8> {
    let mut bytes = vec![0x7F, 0x7F, 0x0B, 0x01];
    for &(channel, value) in pairs {
        bytes.extend([channel, value]);
    }
    bytes
}

fn polyphony(value: u8) -> MipValue {
    MipValue::new(value).unwrap()
}

/// Channel 0 needs 8 voices, and channel 1 16 with it.
fn pairs() -> Vec<u8> {
    mip(&[(0, 8), (1, 16)])
}

/// Spec: spmidi-1.0b/2.3.1#2, spmidi-1.0b/2.3.1#4, spmidi-1.0b/2.3.2#2
#[test]
fn a_muted_channel_is_sent_nothing_and_is_brought_up_to_date_when_unmuted() {
    let both = mip(&[(0, 4), (1, 8)]);
    let smf = file(
        [
            (0, sys(&pairs())),
            (0, midi(1, program(33))),
            (0, midi(1, cc(7, 44))),
            (BEAT, midi(1, on(40))),
            (BEAT, midi(1, bend(100))),
            (2 * BEAT, midi(1, off(40))),
            // A table that leaves channel 1 its voices.
            (3 * BEAT, sys(&both)),
            (3 * BEAT + 1, midi(1, on(41))),
        ],
        4 * BEAT,
    );
    let mut player = player(&smf, Config::new().with_polyphony(polyphony(8)));
    let sent = play(&mut player);
    let unmute = 1_500_000;
    let before: Vec<Ump> = sent
        .iter()
        .filter(|&&(at, _)| at < unmute)
        .map(|&(_, packet)| packet)
        .collect();
    assert_eq!(before, exclusive(&pairs()), "the table passes on");
    let after: Vec<Ump> = sent
        .iter()
        .filter(|&&(at, _)| at == unmute)
        .map(|&(_, packet)| packet)
        .collect();
    let table = exclusive(&both);
    assert_eq!(after[..table.len()], table);
    let chased = &after[table.len()..];
    assert_eq!(chased.len(), 3, "{chased:?}");
    for expected in [program(33), cc(7, 44), bend(100)] {
        assert!(chased.contains(&packet(1, expected)), "{expected:?}");
    }
    assert!(packets(&sent).contains(&packet(1, on(41))));
}

/// The values a start in the middle sends leave a muted channel out too, its parameter
/// selection and the position of a controller routed by Controller Destination Setting
/// included. The setting itself is System Exclusive, and is sent.
#[test]
fn a_start_in_the_middle_sends_nothing_of_a_muted_channel() {
    // Control Change 1 of channel 1 moves the pitch.
    let routed = [0x7F, 0x7F, 0x09, 0x03, 0x01, 0x01, 0x00, 0x42];
    let smf = file(
        [
            (0, sys(&pairs())),
            (0, midi(0, program(7))),
            (0, midi(1, program(33))),
            (0, midi(1, cc(101, 0))),
            (0, midi(1, cc(100, 0))),
            (0, midi(1, cc(6, 12))),
            (0, sys(&routed)),
            (0, midi(1, cc(1, 90))),
        ],
        4 * BEAT,
    );
    let mut player = player(&smf, Config::new().with_polyphony(polyphony(8)));
    player.start_at(Beat::new(1.0), micros(0)).unwrap();
    let sent = packets(&play_until(&mut player, 0));
    let mut expected = exclusive(&pairs());
    expected.extend(exclusive(&routed));
    expected.push(packet(0, program(7)));
    assert_eq!(sent.len(), expected.len(), "{sent:?}");
    for packet in expected {
        assert!(sent.contains(&packet), "{packet:?}");
    }
}

#[test]
fn a_polyphony_set_while_playing_mutes_and_unmutes_at_once() {
    let smf = file(
        [
            (0, sys(&pairs())),
            (0, midi(1, program(33))),
            (0, midi(1, on(40))),
            (2 * BEAT, midi(1, cc(7, 44))),
        ],
        4 * BEAT,
    );
    let mut player = player(&smf, Config::new().with_polyphony(polyphony(16)));
    player.start(micros(0));
    let sent = packets(&play_until(&mut player, 0));
    assert!(sent.contains(&packet(1, on(40))));

    // Muted with a note: All Sound Off, and then nothing.
    let mut out = Vec::new();
    player.set_polyphony(Some(polyphony(8)), &mut out);
    assert_eq!(out, [packet(1, cc(120, 0))]);
    assert_eq!(play_until(&mut player, 1_000_000), []);

    out.clear();
    player.set_polyphony(None, &mut out);
    assert_eq!(out, [packet(1, cc(7, 44))]);
}

/// Spec: spmidi-1.0b/2.3.1#3
#[test]
fn under_a_polyphony_percussion_goes_first_among_what_is_due_together() {
    let table = mip(&[(0, 1), (9, 2), (10, 3)]);
    let events = [
        (0, midi(0, program(1))),
        (0, midi(0, on(60))),
        (0, midi(10, on(36))),
        (0, midi(9, program(2))),
        (0, midi(9, on(35))),
        (0, sys(&table)),
    ];
    let smf = file(events, BEAT);
    let in_file_order = [
        packet(0, program(1)),
        packet(0, on(60)),
        packet(10, on(36)),
        packet(9, program(2)),
        packet(9, on(35)),
    ];
    let sent = packets(&play(&mut player(&smf, Config::new())));
    assert_eq!(sent[..5], in_file_order);

    let config = Config::new().with_polyphony(polyphony(16));
    let sent = packets(&play(&mut player(&smf, config)));
    let [one, two, percussion, three, four] = in_file_order;
    // The table takes two packets.
    assert_eq!(sent[2..7], [percussion, three, four, one, two]);
}

/// A muted channel's controllers are all kept: whatever a Device Profile requires of them is
/// there when the channel is unmuted.
///
/// Spec: spmidi-1.0b/2.3.2#4
#[test]
fn every_controller_of_a_muted_channel_is_sent_when_it_is_unmuted() {
    // Every controller that keeps a value: not the Data Entry, the parameter numbers or the
    // Channel Mode messages, and not Bank Select, which waits for a Program Change.
    let kept: Vec<u8> = (1..96)
        .filter(|number| ![6, 32, 38, 88].contains(number))
        .collect();
    let events = [(0, sys(&pairs()))]
        .into_iter()
        .chain(kept.iter().map(|&number| (0, midi(1, cc(number, 77)))));
    let smf = file(events, 4 * BEAT);
    let mut player = player(&smf, Config::new().with_polyphony(polyphony(8)));
    player.start(micros(0));
    assert_eq!(packets(&play_until(&mut player, 0)), exclusive(&pairs()));
    let mut out = Vec::new();
    player.set_polyphony(None, &mut out);
    for number in kept {
        assert!(out.contains(&packet(1, cc(number, 77))), "CC {number}");
    }
}
