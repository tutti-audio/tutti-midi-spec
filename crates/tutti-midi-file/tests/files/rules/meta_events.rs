use super::*;
use tutti_midi_file::smf;

// ---- Sequence Number --------------------------------------------------------

/// `FF 00 02 ssss` is a 16-bit number, most significant byte first.
#[test]
fn a_sequence_number_is_two_bytes_most_significant_first() {
    let file = read(0, &[vec![meta(0, 0x00, &[0x01, 0x02])]]);
    assert_eq!(file.sequence_number(0), Some(0x0102));
    assert_eq!(
        body(&file),
        [0x00, 0xFF, 0x00, 0x02, 0x01, 0x02, 0x00, 0xFF, 0x2F, 0x00]
    );
}

/// A Sequence Number and a Track Name are written at time 0, before any
/// channel message, however and whenever the builder is given them: they are
/// fields of the track, not events that could be placed late.
/// Spec: smf/sequence-number#1, smf/meta-events#10
#[test]
fn a_sequence_number_and_a_track_name_are_written_first_at_time_0() {
    let track = FirstTrack::new(one_note_track().named("n")).sequence_number(9);
    assert_eq!(
        body(&format0_smf(track)),
        [
            0x00, 0xFF, 0x00, 0x02, 0x00, 0x09, // the Sequence Number
            0x00, 0xFF, 0x03, 0x01, b'n', // the Track Name
            0x00, 0x90, 60, 100, // the note
            0x0A, 0x80, 60, 64, //
            0x00, 0xFF, 0x2F, 0x00,
        ]
    );
}

/// The patterns of a format 2 file are identified by their Sequence Numbers, and
/// one without is its place in the file (the first is 0).
/// Spec: smf/sequence-number#2, smf/sequence-number#3
#[test]
fn a_format_2_pattern_is_its_number_or_its_place() {
    let file = Smf::new(
        DIVISION,
        Format::Format2 {
            copyright_notice: None,
            unknown: None,
            patterns: vec![
                Pattern::new(one_note_track()).sequence_number(7),
                Pattern::new(one_note_track()),
                Pattern::new(one_note_track()).sequence_number(0xFFFF),
            ],
        },
    )
    .unwrap();
    let numbers = |f: &Smf| {
        sequences(f)
            .into_iter()
            .map(|s| s.number())
            .collect::<Vec<_>>()
    };
    assert_eq!(numbers(&file), [7, 1, 0xFFFF]);
    let back = read_bytes(encoded(&file)).unwrap();
    assert_eq!(numbers(&back), [7, 1, 0xFFFF]);
}

/// A format 0 or 1 file holds one sequence, whose number is in its first track:
/// the writer puts the lead's number there and no other track has one, and a
/// reader drops a number in another track and says so.
/// Spec: smf/sequence-number#4
#[test]
fn a_format_1_file_has_one_sequence_number_in_its_first_track() {
    let written = Smf::new(
        DIVISION,
        Format::Format1 {
            first: FirstTrack::new(one_note_track()).sequence_number(5),
            tracks: vec![one_note_track()],
        },
    )
    .unwrap();
    assert_eq!(body(&written)[..6], [0x00, 0xFF, 0x00, 0x02, 0x00, 0x05]);
    let back = read_bytes(encoded(&written)).unwrap();
    assert_eq!(
        (back.sequence_number(0), back.sequence_number(1)),
        (Some(5), None)
    );
    let tracks = [
        vec![RawEvent::note_on(0, 0, 60, 100)],
        vec![meta(0, 0x00, &[0, 3])],
    ];
    let dropped = read(1, &tracks);
    assert_eq!(dropped.sequence_number(1), None);
    assert_eq!(
        placed(&dropped),
        [changed(
            1,
            0,
            meta::Opening::SequenceNumber(3),
            read::Placement::NotInFirstTrack
        )]
    );
    let kept = read(2, &tracks);
    assert_eq!(kept.sequence_number(1), Some(3));
    assert_eq!(placed(&kept), []);
}

// ---- MIDI Channel Prefix ----------------------------------------------------

/// `FF 20 01 cc`: a channel 0 to 15; another value is kept as the file has it.
/// Spec: smf/channel-prefix#1
#[test]
fn a_channel_prefix_is_one_byte_0_to_15() {
    let file = read(0, &[vec![meta(0, 0x20, &[15]), meta(0, 0x20, &[16])]]);
    let events = file.tracks()[0].events();
    assert_eq!(
        events[0].1,
        meta_event(meta::Event::midi_channel_prefix(
            MidiChannel::new(15).unwrap()
        ))
    );
    assert_eq!(kept(&events[1].1), malformed(0x20, &[16]));
    assert_eq!(
        body(&file),
        [0, 0xFF, 0x20, 1, 15, 0, 0xFF, 0x20, 1, 16, 0, 0xFF, 0x2F, 0]
    );
}

/// The prefix channel goes to the SysEx and meta events after it, until the next
/// channel message or prefix; an Instrument Name after a prefix is the
/// instrument of that channel.
/// Spec: smf/channel-prefix#2, smf/instrument-name#1
#[test]
fn a_prefix_holds_until_the_next_channel_message_or_prefix() {
    let text = |kind, s| meta_event(meta::Event::text(kind, s));
    let prefix = |c| {
        meta_event(meta::Event::midi_channel_prefix(
            MidiChannel::new(c).unwrap(),
        ))
    };
    let t = track(vec![
        (0, prefix(3)),
        (0, text(TextType::InstrumentName, "flute")),
        (1, text(TextType::Marker, "m")),
        (2, note(5, 60)),
        (3, text(TextType::Marker, "after")),
        (4, prefix(9)),
        (4, text(TextType::Text, "t")),
    ]);
    let channels: Vec<_> = t
        .events_with_channel()
        .map(|(_, _, c)| c.map(MidiChannel::get))
        .collect();
    assert_eq!(
        channels,
        [None, Some(3), Some(3), Some(5), None, None, Some(9)]
    );
}

/// Prefixes let several tracks share a format 0 track: their non-MIDI events
/// stay with the channel after a write and a read.
/// Spec: smf/channel-prefix#3
#[test]
fn prefixes_keep_the_tracks_of_a_format_0_file_apart() {
    let prefix = |c| {
        meta_event(meta::Event::midi_channel_prefix(
            MidiChannel::new(c).unwrap(),
        ))
    };
    let name = |s| meta_event(meta::Event::text(TextType::InstrumentName, s));
    let file = single_track(vec![
        (0, prefix(0)),
        (0, name("bass")),
        (0, note(0, 40)),
        (0, prefix(1)),
        (0, name("lead")),
        (0, note(1, 72)),
    ])
    .unwrap();
    let back = read_bytes(encoded(&file)).unwrap();
    let names: Vec<_> = back.tracks()[0]
        .events_with_channel()
        .filter_map(|(_, e, c)| match e {
            Event::Meta(meta::Event::Text(smf::meta::TextEvent { bytes, .. })) => {
                Some((c?.get(), bytes.to_vec()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(names, [(0, b"bass".to_vec()), (1, b"lead".to_vec())]);
}

// ---- SMPTE Offset -----------------------------------------------------------

/// `FF 54 05 hr mn se fr ff`: the hour byte is MIDI Time Code's, `0rrhhhhh`
/// with rate codes 0 to 3 for 24, 25, 29.97 drop and 30; `ff` is 100ths of a
/// frame.
/// Spec: smf/smpte-offset#1, smf/smpte-offset#3, smf/smpte-offset#5
#[test]
fn an_smpte_offset_is_the_mtc_hour_byte_and_hundredths_of_a_frame() {
    let rates = [
        (0u8, SmpteFrameRate::Fps24, 23u8),
        (1, SmpteFrameRate::Fps25, 24),
        (2, SmpteFrameRate::Fps2997Df, 29),
        (3, SmpteFrameRate::Fps30, 29),
    ];
    for (code, rate, last_frame) in rates {
        let data = [code << 5 | 23, 59, 58, last_frame, 99];
        let file = read(0, &[vec![meta(0, 0x54, &data)]]);
        assert_eq!(
            file.smpte_offset(0),
            Some(smpte_offset(23, 59, 58, last_frame, rate, 99))
        );
        assert_eq!(body(&file)[..4], [0, 0xFF, 0x54, 5]);
        assert_eq!(body(&file)[4..9], data);
    }
}

/// A field out of its range is no SMPTE Offset: hour 24, the hour byte's top
/// bit, minute 60, a frame past the rate's count (24 at 24 a second), 100
/// hundredths; it is kept as read.
/// Spec: smf/smpte-offset#3
#[test]
fn an_smpte_offset_out_of_range_is_kept_as_read() {
    for data in [
        [24u8, 0, 0, 0, 0],
        [0x80, 0, 0, 0, 0],
        [0, 60, 0, 0, 0],
        [0, 0, 0, 24, 0],
        [0, 0, 0, 0, 100],
    ] {
        let file = read(0, &[vec![meta(0, 0x54, &data)]]);
        assert_eq!(
            kept(&file.tracks()[0].events()[0].1),
            malformed(0x54, &data)
        );
    }
    // MTC has a code for four rates only (M1 p.53: 24, 25, 29.97 drop and 30):
    // an offset at any other is refused.
    let coded = [
        SmpteFrameRate::Fps24,
        SmpteFrameRate::Fps25,
        SmpteFrameRate::Fps2997Df,
        SmpteFrameRate::Fps30,
    ];
    for rate in SmpteFrameRate::ALL {
        let offset = SmpteOffset::new(SmpteTimecode::zero(rate), Subframes::new(0).unwrap());
        assert_eq!(offset.is_some(), coded.contains(&rate), "{rate:?}");
    }
    check_range_contract(&RangeContract {
        new: Subframes::new,
        get: Subframes::get,
        valid: &[0, 50, 99],
        invalid: &[100, 255],
    });
}

/// The offset is at the start of its track, before any delta and any channel
/// message: the builder cannot place it later, it is written first behind a
/// copyright notice, and a reader drops one after a delta or a channel message
/// and says so.
/// Spec: smf/smpte-offset#2
#[test]
fn an_smpte_offset_is_at_the_start_of_the_track() {
    let at = smpte_offset(1, 0, 0, 0, SmpteFrameRate::Fps25, 0);
    let wire = [1 << 5 | 1, 0, 0, 0, 0];
    let written = format0_smf(
        FirstTrack::new(one_note_track())
            .smpte_offset(at)
            .copyright_notice("(C)"),
    );
    assert_eq!(
        body(&written),
        [
            0x00, 0xFF, 0x02, 0x03, b'(', b'C', b')', // the notice
            0x00, 0xFF, 0x54, 0x05, wire[0], 0, 0, 0, 0, // the offset
            0x00, 0x90, 60, 100, // the note
            0x0A, 0x80, 60, 64, //
            0x00, 0xFF, 0x2F, 0x00,
        ]
    );
    let after_a_note = read(
        0,
        &[vec![RawEvent::note_on(0, 0, 60, 100), meta(0, 0x54, &wire)]],
    );
    assert_eq!(after_a_note.smpte_offset(0), None);
    assert_eq!(
        placed(&after_a_note),
        [changed(
            0,
            0,
            meta::Opening::SmpteOffset(at),
            read::Placement::Late
        )]
    );
    let after_a_delta = read(0, &[vec![meta(5, 0x54, &wire)]]);
    assert_eq!(after_a_delta.smpte_offset(0), None);
    assert_eq!(
        placed(&after_a_delta),
        [changed(
            0,
            5,
            meta::Opening::SmpteOffset(at),
            read::Placement::Late
        )]
    );
}

/// In a format 1 file the offset is stored in the first track and means
/// nothing in the others: the writer puts the lead's there and no other track
/// has one, and a reader drops it from another track and says so.
/// Spec: smf/smpte-offset#4
#[test]
fn a_format_1_smpte_offset_is_the_first_tracks() {
    let at = smpte_offset(1, 2, 3, 4, SmpteFrameRate::Fps25, 5);
    let written = Smf::new(
        DIVISION,
        Format::Format1 {
            first: FirstTrack::new(one_note_track()).smpte_offset(at),
            tracks: vec![one_note_track()],
        },
    )
    .unwrap();
    assert_eq!(
        body(&written)[..9],
        [0x00, 0xFF, 0x54, 0x05, 1 << 5 | 1, 2, 3, 4, 5]
    );
    let back = read_bytes(encoded(&written)).unwrap();
    assert_eq!(
        (back.smpte_offset(0), back.smpte_offset(1)),
        (Some(at), None)
    );
    let tracks = [(); 2].map(|()| vec![meta(0, 0x54, &[1 << 5 | 1, 2, 3, 4, 5])]);
    let first = read(1, &tracks);
    assert_eq!(
        (first.smpte_offset(0), first.smpte_offset(1)),
        (Some(at), None)
    );
    assert_eq!(
        placed(&first),
        [changed(
            1,
            0,
            meta::Opening::SmpteOffset(at),
            read::Placement::NotInFirstTrack
        )]
    );
    let second = read(2, &tracks);
    assert_eq!(
        (second.smpte_offset(0), second.smpte_offset(1)),
        (Some(at), Some(at))
    );
    assert_eq!(placed(&second), []);
}

// ---- Sequencer-Specific -----------------------------------------------------

/// `FF 7F len data`: the data starts with one manufacturer id byte, or after a
/// `00` three.
/// Spec: smf/sequencer-specific#1
#[test]
fn a_sequencer_specific_event_starts_with_its_manufacturer_id() {
    let one_byte = [0x7D, 1, 2];
    let three = [0x00, 0x00, 0x41, 9, 8];
    let file = read(0, &[vec![meta(0, 0x7F, &one_byte), meta(0, 0x7F, &three)]]);
    let events = file.tracks()[0].events();
    assert_eq!(
        events[0].1,
        meta_event(meta::Event::SequencerSpecific(
            smf::meta::SequencerSpecific {
                manufacturer: ManufacturerId::new([0x7D, 0, 0]).unwrap(),
                data: Box::new([1, 2])
            }
        ))
    );
    assert_eq!(
        events[1].1,
        meta_event(meta::Event::SequencerSpecific(
            smf::meta::SequencerSpecific {
                manufacturer: ManufacturerId::new([0, 0x00, 0x41]).unwrap(),
                data: Box::new([9, 8])
            }
        ))
    );
    let want: Vec<u8> = [
        &[0, 0xFF, 0x7F, 3][..],
        &one_byte,
        &[0, 0xFF, 0x7F, 5],
        &three,
    ]
    .concat();
    assert_eq!(body(&file)[..want.len()], want);
    // No id, an id of zeros, and a byte with the top bit set are no manufacturer.
    for data in [&[][..], &[0, 0, 0], &[0, 1], &[0x80]] {
        let file = read(0, &[vec![meta(0, 0x7F, data)]]);
        assert_eq!(kept(&file.tracks()[0].events()[0].1), malformed(0x7F, data));
    }
}

// ---- text -------------------------------------------------------------------

/// A program without non-ASCII characters ignores them: the ASCII view of a
/// text event drops the bytes with the top bit set, UTF-8 or Latin-1, and the
/// event keeps all of its bytes.
/// Spec: smf/text-event#5
#[test]
fn the_ascii_view_of_a_text_event_leaves_out_non_ascii_bytes() {
    let meta::Event::Text(smf::meta::TextEvent { bytes: utf8, .. }) =
        meta::Event::text(TextType::Lyric, "caf\u{e9}!")
    else {
        unreachable!()
    };
    assert_eq!(meta::Event::ascii_text(&utf8), "caf!");
    assert_eq!(meta::Event::ascii_text(b"caf\xE9!"), "caf!");
    assert_eq!(utf8.len(), 6);
}

/// A track opens with its copyright notice, Sequence Number, Track Name and
/// SMPTE Offset at tick 0, in that order whichever order they were given: the
/// order is tutti's, as the specification orders only the notice (first) and
/// puts the others at the start.
#[test]
fn a_track_opens_with_copyright_number_name_and_smpte_offset() {
    let at = smpte_offset(1, 0, 0, 0, SmpteFrameRate::Fps25, 0);
    let file = format0_smf(
        FirstTrack::new(Track::new().named("N"))
            .smpte_offset(at)
            .sequence_number(1)
            .copyright_notice("C"),
    );
    assert_eq!(
        body(&file),
        [
            0x00,
            0xFF,
            0x02,
            0x01,
            b'C', //
            0x00,
            0xFF,
            0x00,
            0x02,
            0x00,
            0x01, //
            0x00,
            0xFF,
            0x03,
            0x01,
            b'N', //
            0x00,
            0xFF,
            0x54,
            0x05,
            1 << 5 | 1,
            0,
            0,
            0,
            0, //
            0x00,
            0xFF,
            0x2F,
            0x00,
        ]
    );
    // The four opening metas are fields: the events are the defaults alone.
    assert_eq!(file.tracks()[0].events().len(), 2);
}

/// All of a file's copyright notices go together in one event, the first event
/// of the first track at time 0: the track holds one, a second joins it on a new
/// line, and it is written before the events however early they were added. In
/// a file of several tracks it is the first track's alone, and in a format 2
/// file the first pattern's.
/// Spec: smf/copyright-notice#3, smf/copyright-notice#4, smf/meta-events#9
#[test]
fn all_copyright_notices_are_one_event_first_in_the_first_track() {
    let t = FirstTrack::new(one_note_track())
        .copyright_notice("(C) A")
        .copyright_notice("(C) B");
    let file = format0_smf(t);
    assert_eq!(file.copyright_notice(), Some(&b"(C) A\n(C) B"[..]));
    assert_eq!(
        body(&file)[..14],
        [
            0, 0xFF, 0x02, 0x0B, b'(', b'C', b')', b' ', b'A', b'\n', b'(', b'C', b')', b' '
        ]
    );
    assert_eq!(body(&file)[14..19], [b'B', 0x00, 0x90, 60, 100]);
    let layouts = [
        Format::Format1 {
            first: FirstTrack::new(one_note_track()).copyright_notice("(C)"),
            tracks: vec![one_note_track()],
        },
        Format::Format2 {
            copyright_notice: Some(Box::from(&b"(C)"[..])),
            unknown: None,
            patterns: vec![
                Pattern::new(one_note_track()),
                Pattern::new(one_note_track()),
            ],
        },
    ];
    for layout in layouts {
        let file = Smf::new(DIVISION, layout).unwrap();
        assert_eq!(body(&file)[..7], [0, 0xFF, 0x02, 0x03, b'(', b'C', b')']);
        let back = read_bytes(encoded(&file)).unwrap();
        assert_eq!(back.copyright_notice(), Some(&b"(C)"[..]));
        assert_eq!(encoded(&back), encoded(&file));
    }
}

/// A track a file hands out carries no opening metas, so cloning the tracks of
/// a read format 2 file into a format 1 file puts no Sequence Number, SMPTE
/// Offset or copyright notice anywhere in what is written.
/// Spec: smf/sequence-number#4, smf/smpte-offset#4, smf/copyright-notice#3
#[test]
fn a_cloned_read_track_carries_no_opening_metas() {
    let opening = || {
        vec![
            meta(0, 0x02, b"(C)"),
            meta(0, 0x00, &[0, 3]),
            meta(0, 0x54, &[1 << 5 | 1, 2, 3, 4, 5]),
            RawEvent::note_on(0, 0, 60, 100),
        ]
    };
    let read_file = read(2, &[opening(), opening()]);
    assert_eq!(read_file.copyright_notice(), Some(&b"(C)"[..]));
    assert_eq!(read_file.sequence_number(1), Some(3));
    assert!(read_file.smpte_offset(1).is_some());
    let mut cloned: Vec<Track> = read_file
        .tracks()
        .iter()
        .enumerate()
        .map(|(i, _)| unspecified(&read_file, i).into_iter().collect())
        .collect();
    let lead = FirstTrack::new(cloned.remove(0));
    let file = Smf::new(
        DIVISION,
        Format::Format1 {
            first: lead,
            tracks: cloned,
        },
    )
    .unwrap();
    assert_eq!(
        (
            file.copyright_notice(),
            file.sequence_number(0),
            file.smpte_offset(0)
        ),
        (None, None, None)
    );
    let bytes = encoded(&file);
    for wire in [[0xFF, 0x02], [0xFF, 0x00], [0xFF, 0x54]] {
        assert!(!bytes.windows(2).any(|w| w == wire), "{wire:02X?}");
    }
    let back = read_bytes(&bytes).unwrap();
    assert_eq!(placed(&back), []);
}

/// Each pattern of a format 2 file has its own SMPTE Offset, written in its own
/// chunk (SMF 1.0 section 3.3: the time at which the track chunk starts).
/// Spec: smf/smpte-offset#1
#[test]
fn a_format_2_pattern_writes_its_own_smpte_offset() {
    let (a, b) = (
        smpte_offset(1, 0, 0, 0, SmpteFrameRate::Fps25, 0),
        smpte_offset(2, 0, 0, 0, SmpteFrameRate::Fps25, 0),
    );
    let file = Smf::new(
        DIVISION,
        Format::Format2 {
            copyright_notice: None,
            unknown: None,
            patterns: vec![
                Pattern::new(one_note_track()).smpte_offset(a),
                Pattern::new(one_note_track()),
                Pattern::new(one_note_track()).smpte_offset(b),
            ],
        },
    )
    .unwrap();
    assert_eq!(body(&file)[..4], [0x00, 0xFF, 0x54, 0x05]);
    let back = read_bytes(encoded(&file)).unwrap();
    assert_eq!(
        [0, 1, 2].map(|i| back.smpte_offset(i)),
        [Some(a), None, Some(b)]
    );
}
