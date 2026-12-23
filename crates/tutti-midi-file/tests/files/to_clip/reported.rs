use super::*;
use tutti_midi_file::smf;
use tutti_midi_file::smf::sysex;
use tutti_ump::flex;

/// Each event with no UMP form, with its tick and reason, in clip order.
#[test]
fn what_has_no_successor_is_reported_with_its_tick() {
    let other = |kind: u8| {
        meta(meta::Event::Unknown(smf::meta::Unknown {
            event_type: meta::Type::new(kind).unwrap(),
            data: vec![1, 2].into(),
        }))
    };
    let escape = Event::SysEx(sysex::Event::Escape(vec![0xF3, 1].into()));
    let offset = SmpteOffset::new(
        SmpteTimecode::zero(SmpteFrameRate::Fps25),
        Subframes::new(0).unwrap(),
    )
    .unwrap();
    let whole_note = meta(meta::Event::TimeSignature(smf::meta::TimeSignature {
        numerator: 4,
        denominator_power: 0,
        midi_clocks_per_metronome_click: 24,
        thirty_second_notes_per_midi_quarter_note: 8,
        extra: Box::default(),
    }));
    let events = vec![
        (
            0,
            meta(meta::Event::midi_channel_prefix(
                MidiChannel::new(3).unwrap(),
            )),
        ),
        (5, other(0x21)), // port prefix
        (7, text(TextType::Marker, "A")),
        (7, text(TextType::CuePoint, "door")),
        (8, text(TextType::InstrumentName, "piano")),
        (8, text(TextType::ProgramName, "p")),
        (9, text(TextType::DeviceName, "d")),
        (10, text(TextType::Marker, "late")),
        (
            11,
            meta(meta::Event::SequencerSpecific(
                smf::meta::SequencerSpecific {
                    manufacturer: ManufacturerId::new([0x7D, 0, 0]).unwrap(),
                    data: vec![1, 2].into(),
                },
            )),
        ),
        (12, escape.clone()),
        (13, whole_note.clone()),
        (
            13,
            meta(meta::Event::TimeSignature(smf::meta::TimeSignature {
                numerator: 0,
                denominator_power: 2,
                midi_clocks_per_metronome_click: 24,
                thirty_second_notes_per_midi_quarter_note: 8,
                extra: Box::default(),
            })),
        ),
        (
            14,
            meta(meta::Event::KeySignature(smf::meta::KeySignature {
                sharps_flats: 8,
                minor: false,
                extra: Box::default(),
            })),
        ),
        (15, other(0x30)), // unregistered
    ];
    // The Sequence Number and the SMPTE Offset (Appendix B names a successor
    // M2-104 lacks) are the track's fields, listed first: they are at tick 0.
    let smf = format0_lead(
        FirstTrack::new(track(events.clone()))
            .sequence_number(1)
            .smpte_offset(offset),
    );
    let converted = smf.to_clip().unwrap();
    let reasons: Vec<(u64, to_clip::Reason)> = converted
        .dropped
        .iter()
        .map(|d| (d.tick.get(), d.reason))
        .collect();
    use to_clip::Reason::*;
    assert_eq!(
        reasons,
        [
            (0, NoReplacement),
            (0, ReplacementUndefined),
            (0, Addressing),
            (5, Addressing),
            (7, NoReplacement),
            (7, NoReplacement),
            (8, NoReplacement),
            (8, NoReplacement),
            (9, NoReplacement),
            (10, NoReplacement),
            (11, NoReplacement),
            (12, NoReplacement),
            (13, WholeNoteDenominator),
            (13, ZeroNumerator),
            (14, KeySignatureOutOfRange),
            (15, NoReplacement),
        ]
    );
    // The report holds the event itself.
    assert_eq!(
        converted.dropped[0].part,
        smf::to_clip::Part::Opening(meta::Opening::SequenceNumber(1))
    );
    assert_eq!(
        converted.dropped[1].part,
        smf::to_clip::Part::Opening(meta::Opening::SmpteOffset(offset))
    );
    assert_eq!(
        converted.dropped[11].part,
        smf::to_clip::Part::Event(escape)
    );
    assert_eq!(
        converted.dropped[12].part,
        smf::to_clip::Part::Event(whole_note)
    );
    // The dropped signature was at tick 13, so the clip's only one is the
    // default 4/4 at tick 0 (the file declared none at its start).
    let signatures: Vec<_> = events_of(&converted.clip)
        .iter()
        .filter(|(_, e)| {
            matches!(
                message(e),
                Some(Message::FlexData(
                    _,
                    Data::Setup(Setup::SetTimeSignature(_))
                ))
            )
        })
        .map(|(t, _)| t.get())
        .collect();
    assert_eq!(signatures, [0]);
}

/// SMF 1.0 section 3.3: in a format 0 track or the first track of format 1 a
/// Track Name is the sequence's name (M2-116 Appendix B: Composition Name);
/// any other is a track's, which a clip has none of.
#[test]
fn the_first_track_names_the_sequence_and_the_others_are_reported() {
    let smf = crate::common::format1(
        SMF_DIVISION,
        vec![Track::new().named("Sonata"), Track::new().named("Violin")],
    )
    .unwrap();
    let converted = smf.to_clip().unwrap();
    assert_eq!(
        flex_texts(&converted.clip),
        [(
            flex::Status::Metadata(flex::MetadataStatus::CompositionName),
            Form::Complete,
            b"Sonata\0\0\0\0\0\0".to_vec()
        )]
    );
    assert_eq!(converted.dropped.len(), 1);
    assert_eq!(converted.dropped[0].track, 1);
    assert_eq!(converted.dropped[0].reason, to_clip::Reason::TrackName);
    // Format 0: its one track's name is the sequence's.
    let zero = format0_track(Track::new().named("Solo"));
    assert_eq!(
        flex_texts(&zero.to_clip().unwrap().clip)[0].0,
        flex::Status::Metadata(flex::MetadataStatus::CompositionName)
    );
}

/// `to_clip::Output::dropped` is by tick, then track, then the track's own order: a
/// track's dropped field (at tick 0) comes after the events of the tracks
/// before it at tick 0 and before its own.
#[test]
fn a_dropped_field_sorts_among_the_dropped_events_by_tick_then_track() {
    let marker = || text(TextType::Marker, "m");
    let smf = crate::common::format1(
        SMF_DIVISION,
        vec![
            track(vec![(0, marker())]),
            track(vec![(0, marker())]).named("Violin"),
        ],
    )
    .unwrap();
    let converted = smf.to_clip().unwrap();
    let order: Vec<_> = converted
        .dropped
        .iter()
        .map(|d| (d.track, d.reason))
        .collect();
    assert_eq!(
        order,
        [
            (0, to_clip::Reason::NoReplacement),
            (1, to_clip::Reason::TrackName),
            (1, to_clip::Reason::NoReplacement),
        ]
    );
}

/// Flex text is UTF-8 and zero-padded (M2-104 section 7.5.9); a generic text
/// event is Unknown Metadata Text.
#[test]
fn text_that_flex_cannot_carry_is_reported() {
    let latin1 = Event::Meta(meta::Event::Text(smf::meta::TextEvent {
        text_type: TextType::Text,
        bytes: vec![b'c', b'a', b'f', 0xE9].into(),
    }));
    let smf = format0_lead(
        FirstTrack::new(track(vec![
            (0, latin1),
            (0, text(TextType::Text, "remark")),
        ]))
        .copyright_notice("a\0b"),
    );
    let converted = smf.to_clip().unwrap();
    let reasons: Vec<_> = converted.dropped.iter().map(|d| d.reason).collect();
    assert_eq!(
        reasons,
        [
            to_clip::Reason::Text(BoundedTextError::Nul.into()),
            to_clip::Reason::TextNotUtf8,
        ]
    );
    assert_eq!(
        flex_texts(&converted.clip),
        [(
            flex::Status::Metadata(flex::MetadataStatus::UnknownMetadataTextEvent),
            Form::Complete,
            b"remark\0\0\0\0\0\0".to_vec()
        )]
    );
}

/// M2-104 section 1.8: message text is NFC-normalized UTF-8 and has no Byte
/// Order Mark. A decomposed `e` + combining acute
/// (`65 CC 81`) is written composed (`C3 A9`), and a leading BOM goes.
#[test]
fn text_is_composed_to_nfc_without_a_byte_order_mark() {
    let smf = format0_lead(
        FirstTrack::new(track(vec![(
            0,
            text(TextType::Lyric, "\u{FEFF}cafe\u{301}"),
        )]))
        .copyright_notice("\u{FEFF}me"),
    );
    let converted = smf.to_clip().unwrap();
    assert!(converted.dropped.is_empty());
    assert_eq!(
        flex_texts(&converted.clip),
        [
            (
                flex::Status::Metadata(flex::MetadataStatus::CopyrightNotice),
                Form::Complete,
                b"me\0\0\0\0\0\0\0\0\0\0".to_vec()
            ),
            (
                flex::Status::Performance(flex::PerformanceStatus::Lyrics),
                Form::Complete,
                b"caf\xC3\xA9\0\0\0\0\0\0\0".to_vec()
            ),
        ]
    );
}

/// M2-116 sections 6.4 and 7.2: no Property Exchange message in a clip
/// (MIDI-CI sub-ID#2 `0x30` to `0x3F`, M2-101 Table 4); another MIDI-CI
/// message (Discovery, `0x70`) is not PE and is carried. M2-104 section
/// 7.5.10.1: an empty Lyric is a melisma, which an empty text of another kind
/// is not.
/// Spec: m2-116/6.4#1, m2-116/7.2#1
#[test]
fn property_exchange_and_empty_text_are_reported() {
    // F0 7E 7F 0D <sub-ID#2> ... F7, the bytes after the F0.
    let ci_status_packet =
        |sub_id2: u8| Event::SysEx(common::complete_sysex(&[0x7E, 0x7F, 0x0D, sub_id2, 0x02]));
    let smf = format0(vec![
        (0, ci_status_packet(0x34)), // Inquiry: Get Property Data
        (1, ci_status_packet(0x3F)), // Notify
        (2, ci_status_packet(0x70)), // Discovery: not PE
        (3, text(TextType::Text, "")),
    ]);
    let converted = smf.to_clip().unwrap();
    let reasons: Vec<(u64, to_clip::Reason)> = converted
        .dropped
        .iter()
        .map(|d| (d.tick.get(), d.reason))
        .collect();
    assert_eq!(
        reasons,
        [
            (0, to_clip::Reason::PropertyExchange),
            (1, to_clip::Reason::PropertyExchange),
            (3, to_clip::Reason::EmptyText),
        ]
    );
    let sysex_ticks: Vec<u64> = events_of(&converted.clip)
        .iter()
        .filter(|(_, e)| matches!(message(e), Some(Message::SysEx7(..))))
        .map(|(t, _)| t.get())
        .collect();
    assert_eq!(sysex_ticks, [2], "Discovery is carried");
}

/// The clip written and read back is the same clip.
#[test]
fn the_clip_round_trips_through_its_bytes() {
    let smf = Smf::new(
        SMF_DIVISION,
        Format::Format1 {
            first: FirstTrack::new(track(vec![
                (
                    0,
                    meta(meta::Event::SetTempo(smf::meta::SetTempo {
                        microseconds_per_quarter_note: MicrosecondsPerQuarterNote::new(500_000)
                            .unwrap(),
                        extra: Box::default(),
                    })),
                ),
                (0, note(0, 60)),
                (480, note(0, 62)),
                (
                    960,
                    Event::SysEx(common::complete_sysex(&[0x7E, 1, 2, 3, 4, 5, 6, 7])),
                ),
            ]))
            .copyright_notice("a rather long copyright notice"),
            tracks: vec![track(vec![
                (
                    0,
                    meta(meta::Event::KeySignature(smf::meta::KeySignature {
                        sharps_flats: -3,
                        minor: true,
                        extra: Box::default(),
                    })),
                ),
                (480, note(1, 64)),
            ])],
        },
    )
    .unwrap();
    let clip = smf.to_clip().unwrap().clip;
    let again = read_clip(encoded_clip(&clip)).unwrap();
    assert_eq!(again, clip);
}
