use super::*;
use tutti_midi_file::smf;
use tutti_midi_file::smf::sysex;
use tutti_ump::flex;

/// SMF 1.0: 500000 us per quarter is 120 bpm; M2-104 section 7.5.3: the field
/// is 10 ns units per quarter, so 0.5 s is 50,000,000.
#[test]
fn a_set_tempo_is_ten_ns_units_per_quarter() {
    let smf = format0(vec![
        (
            0,
            meta(meta::Event::SetTempo(smf::meta::SetTempo {
                microseconds_per_quarter_note: MicrosecondsPerQuarterNote::new(500_000).unwrap(),
                extra: Box::default(),
            })),
        ),
        (0, note(0, 60)),
    ]);
    let clip = smf.to_clip().unwrap().clip;
    assert_eq!(
        events_of(&clip)[0],
        (
            Tick::new(0),
            flex(Data::Setup(Setup::SetTempo(SetTempo::new(50_000_000))))
        )
    );
    // The widest the wire holds still fits the field: 0xFFFFFF us is 1_677_721_500.
    let slow = format0(vec![(
        0,
        meta(meta::Event::SetTempo(smf::meta::SetTempo {
            microseconds_per_quarter_note: MicrosecondsPerQuarterNote::new(0xFF_FFFF).unwrap(),
            extra: Box::default(),
        })),
    )]);
    let clip = slow.to_clip().unwrap().clip;
    assert_eq!(
        events_of(&clip)[0].1,
        flex(Data::Setup(Setup::SetTempo(SetTempo::new(1_677_721_500))))
    );
}

/// SMF 1.0: `58 04 06 03 18 08` is 6/8, 24 MIDI clocks a click, 8 32nds per
/// quarter. M2-104 sections 7.5.4 and 7.5.5: the signature carries numerator,
/// denominator power and the 32nds; the metronome the clocks per click, and
/// 0 for the accents and subdivisions SMF has no field for. The one bar
/// accent part is the bar's six beats, so the parts add up to the beats.
/// Spec: m2-104/7.5.5#5, m2-104/7.5.5#9
#[test]
fn a_time_signature_is_a_signature_and_a_metronome() {
    let smf = format0(vec![
        (
            0,
            meta(meta::Event::SetTempo(smf::meta::SetTempo {
                microseconds_per_quarter_note: MicrosecondsPerQuarterNote::new(500_000).unwrap(),
                extra: Box::default(),
            })),
        ),
        (
            0,
            meta(meta::Event::TimeSignature(smf::meta::TimeSignature {
                numerator: 6,
                denominator_power: 3,
                midi_clocks_per_metronome_click: 36,
                thirty_second_notes_per_midi_quarter_note: 8,
                extra: Box::default(),
            })),
        ),
    ]);
    let events = smf.to_clip().unwrap().clip;
    let [_, a, b] = events_of(&events) else {
        panic!("{:?}", events_of(&events));
    };
    let [sig, metronome] = signature_events(6, 3, 8, 36);
    assert_eq!((&a.1, &b.1), (&sig, &metronome));
    // The SetMetronome's accent parts add up to the Time Signature's beats.
    let (
        Some(Message::FlexData(_, Data::Setup(Setup::SetTimeSignature(time)))),
        Some(Message::FlexData(_, Data::Setup(Setup::SetMetronome(click)))),
    ) = (message(&a.1), message(&b.1))
    else {
        panic!("{a:?} {b:?}")
    };
    assert_eq!(click.accents.beats(), u16::from(time.numerator));
    assert_eq!(time.numerator, 6);
}

/// M2-104 section 7.5.7: sharps or flats, and the tonic's letter. 3 sharps
/// minor is F sharp minor (the relative minor of A major), so the tonic is F;
/// 0 major is C, 2 flats major is B flat, 3 flats minor is C minor, 7 sharps
/// major is C sharp.
#[test]
fn a_key_signature_is_the_sharps_and_the_tonic() {
    for (sharps, minor, tonic) in [
        (3, true, Note::F),
        (0, false, Note::C),
        (-2, false, Note::B),
        (-3, true, Note::C),
        (7, false, Note::C),
        (0, true, Note::A),
    ] {
        let smf = format0(vec![(
            0,
            meta(meta::Event::KeySignature(smf::meta::KeySignature {
                sharps_flats: sharps,
                minor,
                extra: Box::default(),
            })),
        )]);
        let clip = smf.to_clip().unwrap().clip;
        let key = events_of(&clip)
            .iter()
            .find_map(|(_, e)| match message(e) {
                Some(Message::FlexData(_, Data::Setup(Setup::SetKeySignature(a, k)))) => {
                    Some((a, k))
                }
                _ => None,
            })
            .unwrap();
        assert_eq!(
            key,
            (
                flex::Address::Group,
                SetKeySignature {
                    sharps_flats: KeySharpsFlats::new(sharps),
                    tonic: Some(MaybeReserved::Value(tonic)),
                }
            ),
            "{sharps} {minor}"
        );
    }
}

/// M2-116 Appendix B: Copyright Notice and Lyrics. M2-104 section 7.5.9: 12
/// bytes a packet, Start, Continue, End, zero padding.
#[test]
fn copyright_and_lyrics_are_flex_text_over_several_packets() {
    let notice = "(c) 2026 Someone Else"; // 21 bytes: 12 + 9
    let smf = format0_lead(
        FirstTrack::new(track(vec![(10, text(TextType::Lyric, "la"))])).copyright_notice(notice),
    );
    let clip = smf.to_clip().unwrap().clip;
    let got = flex_texts(&clip);
    let mut padded = b"Someone Else".to_vec();
    padded.truncate(12);
    assert_eq!(
        got,
        [
            (
                flex::Status::Metadata(flex::MetadataStatus::CopyrightNotice),
                Form::Start,
                b"(c) 2026 Som".to_vec()
            ),
            (
                flex::Status::Metadata(flex::MetadataStatus::CopyrightNotice),
                Form::End,
                b"eone Else\0\0\0".to_vec()
            ),
            (
                flex::Status::Performance(flex::PerformanceStatus::Lyrics),
                Form::Complete,
                b"la\0\0\0\0\0\0\0\0\0\0".to_vec()
            ),
        ]
    );
    let ticks: Vec<u64> = events_of(&clip)
        .iter()
        .filter(|(_, e)| {
            matches!(
                message(e),
                Some(Message::FlexData(
                    _,
                    Data::MetadataText(_) | Data::PerformanceText(_)
                ))
            )
        })
        .map(|(t, _)| t.get())
        .collect();
    assert_eq!(ticks, [0, 0, 10]);
}

/// M2-116 section 7.1.1: the first Set Tempo follows Start of Clip and uses the
/// Delta Clockstamp that precedes it. A clip with no configuration header has
/// a stamp of 0 before Start of Clip, and the Set Tempo comes right after
/// Start of Clip with none of its own.
/// Spec: m2-116/7.1.1#2
#[test]
fn the_first_set_tempo_has_the_delta_clockstamp_of_start_of_clip() {
    let smf = format0(vec![
        (
            0,
            meta(meta::Event::SetTempo(smf::meta::SetTempo {
                microseconds_per_quarter_note: MicrosecondsPerQuarterNote::new(500_000).unwrap(),
                extra: Box::default(),
            })),
        ),
        (480, note(0, 60)),
    ]);
    let bytes = encoded_clip(&smf.to_clip().unwrap().clip);
    let words: Vec<u32> = bytes[8..]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|w| u32::from_be_bytes(*w))
        .collect();
    let packets: Vec<Message> = packets(&words)
        .map(|u| u.decode().expect("a defined message"))
        .collect();
    let stamp = |p: &Message| match p {
        Message::Utility(Utility::DeltaClockstamp(DeltaClockstamp::Ticks(t))) => Some(t.get()),
        _ => None,
    };
    let start = packets
        .iter()
        .position(|p| matches!(p, Message::Stream(Stream::StartOfClip)))
        .expect("Start of Clip");
    assert_eq!(stamp(&packets[start - 1]), Some(0));
    assert!(matches!(
        packets[start + 1],
        Message::FlexData(_, Data::Setup(Setup::SetTempo(DEFAULT_TEMPO)))
    ));
}

/// M2-104 section 7.7: seven bytes are a Start of six and an End of one.
#[test]
fn a_complete_sysex_is_sysex7_packets() {
    let smf = format0(vec![(
        5,
        Event::SysEx(common::complete_sysex(&[0x7E, 1, 2, 3, 4, 5, 6])),
    )]);
    let converted = smf.to_clip().unwrap();
    assert!(converted.dropped.is_empty());
    let packets: Vec<_> = events_of(&converted.clip)
        .iter()
        .filter_map(|(t, e)| match message(e) {
            Some(Message::SysEx7(_, p)) => Some((t.get(), p.form(), p.bytes().to_vec())),
            _ => None,
        })
        .collect();
    assert_eq!(
        packets,
        [
            (5, Form::Start, vec![0x7E, 1, 2, 3, 4, 5]),
            (5, Form::End, vec![6]),
        ]
    );
}

#[test]
fn a_sysex_that_is_not_one_complete_message_is_reported() {
    let divided = Event::SysEx(common::first_packet(&[0x7E, 1, 2]));
    let rest = Event::SysEx(sysex::Event::Escape(vec![3, 0xF7].into()));
    // An `F0` event with an 8-bit byte is read as the escape of the bytes it sends.
    let eight_bit = Event::SysEx(sysex::Event::Escape(vec![0xF0, 0x7E, 0x80, 0xF7].into()));
    let smf = read_bytes(smf_bytes(
        0,
        Division::Metrical(TPQ),
        &[vec![
            RawEvent::new(0, [0xF0, 3, 0x7E, 1, 2]),
            RawEvent::new(1, [0xF7, 2, 3, 0xF7]),
            RawEvent::new(1, [0xF0, 3, 0x7E, 0x80, 0xF7]),
        ]],
    ))
    .unwrap();
    let converted = smf.to_clip().unwrap();
    let report: Vec<_> = converted
        .dropped
        .iter()
        .map(|d| (d.tick.get(), d.part.clone(), d.reason))
        .collect();
    assert_eq!(
        report,
        [
            (
                0,
                smf::to_clip::Part::Event(divided),
                to_clip::Reason::SysExNotComplete
            ),
            (
                1,
                smf::to_clip::Part::Event(rest),
                to_clip::Reason::NoReplacement
            ),
            (
                2,
                smf::to_clip::Part::Event(eight_bit),
                to_clip::Reason::NoReplacement
            ),
        ]
    );
}

/// The merge rule of `events`, on the clip: by tick, ties in track order then
/// the track's own order.
#[test]
fn format_1_merges_by_tick_ties_in_track_order() {
    let a = (note(0, 60), note(0, 61)); // track 0, both at 100
    let b = note(1, 62); // track 1 at 100
    let c = note(1, 63); // track 1 at 50
    let smf = crate::common::format1(
        SMF_DIVISION,
        vec![
            track(vec![(100, a.0.clone()), (100, a.1.clone())]),
            track(vec![(50, c.clone()), (100, b.clone())]),
        ],
    )
    .unwrap();
    let clip = smf.to_clip().unwrap().clip;
    let notes: Vec<(u64, Ump)> = events_of(&clip)
        .iter()
        .filter(|(_, e)| matches!(message(e), Some(Message::Midi1ChannelVoice(..))))
        .map(|(t, e)| (t.get(), *e))
        .collect();
    assert_eq!(
        notes,
        [
            (50, packet(c)),
            (100, packet(a.0)),
            (100, packet(a.1)),
            (100, packet(b))
        ]
    );
    // The end is the longest track's.
    assert_eq!(clip.end_of_clip(), Tick::new(100));
}

/// M2-116 sections 7.1.1 and 7.1.2: the first Set Tempo, then the first Set
/// Time Signature, lead the sequence at its start, whatever order the SMF had.
/// Spec: m2-116/7.1.1#1, m2-116/7.1.2#1
#[test]
fn the_first_tempo_and_signature_lead_the_clip() {
    let smf = crate::common::format1(
        SMF_DIVISION,
        vec![
            track(vec![
                (
                    0,
                    meta(meta::Event::TimeSignature(smf::meta::TimeSignature {
                        numerator: 3,
                        denominator_power: 2,
                        midi_clocks_per_metronome_click: 24,
                        thirty_second_notes_per_midi_quarter_note: 8,
                        extra: Box::default(),
                    })),
                ),
                (
                    0,
                    meta(meta::Event::SetTempo(smf::meta::SetTempo {
                        microseconds_per_quarter_note: MicrosecondsPerQuarterNote::new(1_000_000)
                            .unwrap(),
                        extra: Box::default(),
                    })),
                ),
            ]),
            track(vec![(0, note(0, 60))]),
        ],
    )
    .unwrap();
    let clip = smf.to_clip().unwrap().clip;
    let [sig, metronome] = signature_events(3, 2, 8, 24);
    let want = [
        flex(Data::Setup(Setup::SetTempo(SetTempo::new(100_000_000)))),
        sig,
        metronome,
        packet(note(0, 60)),
    ];
    let got: Vec<_> = events_of(&clip).iter().map(|(_, e)| *e).collect();
    assert_eq!(got, want);
}

/// SMF 1.0 section 3.3: with no Set Tempo 120 bpm is assumed, and with no Time
/// Signature 4/4 (24 clocks, 8 32nds). The clip says it (section 7.1.1).
/// Spec: m2-116/7.1.1#1, m2-116/7.1.2#1, smf/formats#12
#[test]
fn a_file_with_no_tempo_or_signature_gets_the_smf_defaults() {
    let smf = format0(vec![
        (0, note(0, 60)),
        (
            960,
            meta(meta::Event::SetTempo(smf::meta::SetTempo {
                microseconds_per_quarter_note: MicrosecondsPerQuarterNote::new(250_000).unwrap(),
                extra: Box::default(),
            })),
        ),
    ]);
    let clip = smf.to_clip().unwrap().clip;
    let [sig, metronome] = signature_events(4, 2, 8, 24);
    let got: Vec<_> = events_of(&clip)
        .iter()
        .map(|(t, e)| (t.get(), *e))
        .collect();
    assert_eq!(
        got,
        [
            (0, flex(Data::Setup(Setup::SetTempo(DEFAULT_TEMPO)))),
            (0, sig),
            (0, metronome),
            (0, packet(note(0, 60))),
            // The later tempo is on a 1/24-quarter position (960 is a multiple of 20), so it stays.
            (
                960,
                flex(Data::Setup(Setup::SetTempo(SetTempo::new(25_000_000))))
            ),
        ]
    );
    // Two beats at the default 120 bpm (1 s), then two at 240 bpm (0.5 s).
    assert_eq!(
        clip.seconds_at(Tick::new(4 * u64::from(TPQ))),
        Seconds::new(1.5)
    );
}

#[test]
fn a_tempo_at_tick_zero_is_not_defaulted() {
    let smf = format0(vec![(
        0,
        meta(meta::Event::SetTempo(smf::meta::SetTempo {
            microseconds_per_quarter_note: MicrosecondsPerQuarterNote::new(1_000_000).unwrap(),
            extra: Box::default(),
        })),
    )]);
    let clip = smf.to_clip().unwrap().clip;
    let tempos: Vec<_> = events_of(&clip)
        .iter()
        .filter_map(|(_, e)| match message(e) {
            Some(Message::FlexData(_, Data::Setup(Setup::SetTempo(t)))) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(tempos, [SetTempo::new(100_000_000)]);
}

#[test]
fn the_division_and_the_end_carry_over() {
    let smf = crate::common::format1(
        smf::header::Division::per_quarter_note(96),
        vec![
            Track::new()
                .push(Tick::new(10), note(0, 60))
                .unwrap()
                .end_of_track_at_least(Tick::new(400)),
            Track::new()
                .push(Tick::new(10), note(1, 60))
                .unwrap()
                .end_of_track_at_least(Tick::new(250)),
        ],
    )
    .unwrap();
    let clip = smf.to_clip().unwrap().clip;
    assert_eq!(clip.dctpq().get(), 96);
    assert_eq!(clip.end_of_clip(), Tick::new(400));
    assert!(clip.configuration_header().messages().is_empty());
}
