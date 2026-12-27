//! When packets are sent: tempo, System On, the Set-Up Bar, repeats and the calls themselves.

use tutti_midi_file::smf::gm_lite;

use super::*;

/// Spec: rp-033/5.3.4#1, rp-033/4.1.6#1
#[test]
fn a_time_follows_the_tempo_map_from_the_start_of_the_file() {
    // 100 beats at 7 to the second would add an error up, were each counted from the last.
    let notes = (0..100).map(|beat| (beat * BEAT, midi(0, on(60))));
    let smf = file([(0, tempo(420.0))].into_iter().chain(notes), 100 * BEAT);
    let sent = play(&mut player(&smf, Config::new()));
    // 420 beats a minute is 142 857 microseconds a beat, as the file has it.
    for (beat, &(at, _)) in (0..100).zip(&sent) {
        assert_eq!(at, 142_857 * beat, "beat {beat}");
    }

    let smf = file(
        [
            (0, midi(0, on(60))),
            (BEAT, tempo(60.0)),
            (2 * BEAT, midi(0, off(60))),
        ],
        3 * BEAT,
    );
    let mut player = player(&smf, Config::new());
    let sent = play(&mut player);
    assert_eq!(sent[1], (1_500_000, packet(0, off(60))));
    // All Notes Off at the End of Track.
    assert_eq!(sent[2].0, 2_500_000);
    assert!(player.is_finished());
}

/// Spec: rp-033/5.1.3#2
#[test]
fn a_performance_ends_with_all_notes_off_and_all_sound_off_on_each_channel_used() {
    let smf = file([(0, midi(2, on(60))), (0, midi(5, program(1)))], BEAT);
    let end = [
        packet(2, cc(123, 0)),
        packet(2, cc(120, 0)),
        packet(5, cc(123, 0)),
        packet(5, cc(120, 0)),
    ];
    let mut player = player(&smf, Config::new());
    assert_eq!(packets(&play(&mut player))[2..], end);

    player.start(micros(0));
    player.on_timeout(micros(0), &mut Vec::new());
    assert!(!player.is_finished());
    let mut out = Vec::new();
    player.stop(&mut out);
    assert_eq!(out, end);
    assert!(player.is_finished());
    assert_eq!(player.deadline(), None);
    out.clear();
    player.stop(&mut out);
    assert_eq!(out, []);

    // A start while playing ends what plays first.
    player.start(micros(0));
    player.on_timeout(micros(0), &mut Vec::new());
    player.start(micros(10));
    player.on_timeout(micros(10), &mut out);
    assert_eq!(out[..4], end);
    // The file names no program before the note, and the target was told one, so it gets
    // program 0 back first.
    assert_eq!(
        out[4..],
        [
            packet(5, program(0)),
            packet(2, on(60)),
            packet(5, program(1))
        ]
    );
}

/// Spec: rp-033/5.3.2#1, rp-033/5.3.3#2, m1/gm/system-to-all-call
#[test]
fn system_on_goes_first_and_125_milliseconds_before_anything_else() {
    let plain = file([(0, midi(0, on(60)))], BEAT);
    let has_one = file([(0, midi(0, on(60))), (0, sys(&GM_ON))], BEAT);
    for smf in [&plain, &has_one] {
        let sent = play(&mut player(smf, Config::new().with_system_on(true)));
        assert_eq!(sent[..2], [(0, system_on()), (125_000, packet(0, on(60)))]);
        assert_eq!(sent.len(), 4, "one System On: {sent:?}");
    }
    // Without it the file is as it is.
    let sent = play(&mut player(&has_one, Config::new()));
    assert_eq!(sent[..2], [(0, packet(0, on(60))), (0, system_on())]);

    // The time runs from when System On went out, however late that was.
    let mut late = player(&plain, Config::new().with_system_on(true));
    late.start(micros(0));
    let mut out = Vec::new();
    late.on_timeout(micros(3_000_000), &mut out);
    assert_eq!(out, [system_on()]);
    assert_eq!(late.deadline(), Some(micros(3_125_000)));
    out.clear();
    late.on_timeout(micros(3_124_999), &mut out);
    assert_eq!(out, []);
}

/// A time signature of one quarter note to the bar.
fn one_four() -> Event {
    Event::Meta(meta::Event::TimeSignature(meta::TimeSignature {
        numerator: 1,
        denominator_power: 2,
        midi_clocks_per_metronome_click: 24,
        thirty_second_notes_per_midi_quarter_note: 8,
        extra: Box::default(),
    }))
}

/// A GM Lite file: a Set-Up Bar of one quarter note at tempo 240 with System On, a program and
/// a volume, then a bar at tempo 120 that moves the volume and a controller the bar left alone.
fn gm_lite_file() -> gm_lite::File {
    let bar = [
        (0, tempo(240.0)),
        (0, one_four()),
        (0, sys(&GM_ON)),
        (240, midi(0, program(5))),
        (250, midi(0, cc(7, 90))),
        (BEAT, tempo(120.0)),
    ];
    let music = [
        (BEAT, midi(0, on(60))),
        (2 * BEAT, midi(0, off(60))),
        (2 * BEAT, midi(0, cc(7, 20))),
        (2 * BEAT, midi(0, cc(10, 0))),
    ];
    let smf = file(bar.into_iter().chain(music), 3 * BEAT);
    gm_lite::File::from_bytes(&smf.to_bytes()).unwrap()
}

/// Spec: rp-033/5.1#1, rp-033/5.3.3#1, rp-033/5.3.3#3, rp-033/5.3.3#4, rp-033/5.3.3#5, rp-033/5.3.3#6, rp-033/5.3.3#7
#[test]
fn a_gm_lite_file_is_set_up_once_and_repeats_without_a_gap() {
    let file = gm_lite_file();
    assert!(file.set_up_bar().is_some());
    let mut player = Player::from_gm_lite(&file, Config::new().with_repeat(true));
    player.start(micros(0));
    let sent = play_until(&mut player, 1_125_000);
    assert_eq!(
        sent,
        [
            (0, system_on()),
            (125_000, packet(0, program(5))),
            (125_000, packet(0, cc(7, 90))),
            (125_000, packet(0, on(60))),
            (625_000, packet(0, off(60))),
            (625_000, packet(0, cc(7, 20))),
            (625_000, packet(0, cc(10, 0))),
            // Bar 2 again, at the End of Track: the volume the bar set, the pan it left at
            // System On's, and no note, no System On and no program that did not move.
            (1_125_000, packet(0, cc(7, 90))),
            (1_125_000, packet(0, cc(10, 64))),
            // The other half of the pan, which a chase sends after it.
            (1_125_000, packet(0, cc(42, 0))),
            (1_125_000, packet(0, on(60))),
        ]
    );
    // Each repeat is a second long.
    let next = play_until(&mut player, 2_125_000);
    assert_eq!(next.last(), Some(&(2_125_000, packet(0, on(60)))));
}

#[test]
fn music_of_no_length_does_not_repeat() {
    let smf = file([(0, midi(0, program(1)))], 0);
    let mut player = player(&smf, Config::new().with_repeat(true));
    let sent = play(&mut player);
    assert_eq!(sent.len(), 3);
    assert!(player.is_finished());
}

/// What is sent and its order depend on the file alone, not on when the calls come.
#[test]
fn late_and_early_calls_send_what_a_call_at_each_deadline_does() {
    let events = (0..40).flat_map(|beat| {
        let on_channel = (beat % 3) as u8;
        [
            (beat * BEAT, midi(on_channel, cc(7, beat as u8))),
            (beat * BEAT, midi(on_channel, on(60 + beat as u8))),
            (beat * BEAT + 100, midi(on_channel, off(60 + beat as u8))),
        ]
    });
    let smf = file(events, 40 * BEAT);
    for config in [
        Config::new(),
        Config::new().with_repeat(true),
        Config::new().with_repeat(true).with_system_on(true),
    ] {
        let mut reference = player(&smf, config);
        reference.start(micros(0));
        // Three laps of 20 seconds.
        let expected = packets(&play_until(&mut reference, 60_000_000));
        let mut seed = 7_u64;
        for _ in 0..20 {
            let mut player = player(&smf, config);
            player.start(micros(0));
            let (mut now, mut sent) = (0, Vec::new());
            while sent.len() < expected.len() && !player.is_finished() {
                seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                // From early calls to ones that miss a whole lap.
                now += (seed >> 33) % (1 << ((seed >> 20) % 26));
                player.on_timeout(micros(now), &mut sent);
            }
            sent.truncate(expected.len());
            assert_eq!(sent, expected, "{config:?}");
        }
    }
}

#[test]
fn nothing_but_making_a_player_allocates() {
    let file = gm_lite_file();
    let config = Config::new()
        .with_repeat(true)
        .with_polyphony(MipValue::new(16).unwrap());
    let mut player = Player::from_gm_lite(&file, config);
    let mut out = Vec::with_capacity(1024);
    assert_no_alloc::assert_no_alloc(|| {
        player.start(micros(0));
        for _ in 0..40 {
            let due = player.deadline().unwrap();
            player.on_timeout(due, &mut out);
        }
        player.start_at(Beat::new(2.0), micros(0)).unwrap();
        player.on_timeout(micros(0), &mut out);
        player.on_timeout(micros(125_000), &mut out);
        player.set_polyphony(None, &mut out);
        player.stop(&mut out);
    });
    assert!(out.len() > 40);
}
