use super::*;

// ---- track chunks -----------------------------------------------------------

/// A track chunk may carry all 16 channels.
/// Spec: smf/chunks#9
#[test]
fn a_track_carries_16_channels() {
    let mut t = Track::new();
    for c in 0..16u8 {
        t = t.note(
            Tick::new(u64::from(c)),
            Tick::new(u64::from(c) + 5),
            MidiChannel::new(c).unwrap(),
            NoteNumber::new(60).unwrap(),
            U7::new(100).unwrap(),
        );
    }
    let file = smf(FileFormat::Zero, vec![t]).unwrap();
    let back = read_bytes(encoded(&file)).unwrap();
    let channels: Vec<u8> = back.tracks()[0].notes().map(|n| n.channel.get()).collect();
    assert_eq!(channels, (0..16).collect::<Vec<u8>>());
}

/// A track chunk is a type, a length and one or more events: a writer gives an
/// empty track its End of Track, and a reader keeps a chunk with no event as an
/// empty track.
/// Spec: smf/track-chunks#2
#[test]
fn a_track_chunk_always_has_an_event() {
    let written = smf(FileFormat::Zero, vec![Track::new()]).unwrap();
    assert_eq!(body(&written), [0x00, 0xFF, 0x2F, 0x00]);
    let mut bytes = smf_bytes(0, Division::Metrical(TPQ), &[vec![]]);
    bytes.truncate(bytes.len() - 4);
    bytes[18..22].copy_from_slice(&0u32.to_be_bytes());
    let read = read_bytes(&bytes).unwrap();
    assert!(unspecified(&read, 0).is_empty());
    assert_eq!(read.tracks()[0].end_of_track(), Tick::new(0));
}

/// A System Exclusive message ends in `F7` however a device sent it: whole in an
/// `F0` event, whose `F7` the writer adds, or in packets with the last ending
/// it, and nothing that is transmitted between its packets (a meta event may
/// be). A writer refuses a divided message that is not ended or is interrupted,
/// and a lone `F7` escape needs no `F7` at its end.
/// Spec: smf/track-chunks#12, smf/track-chunks#18, smf/track-chunks#19, smf/track-chunks#20
#[test]
fn a_sysex_message_ends_in_f7() {
    let escape = |d: &[u8]| Event::SysEx(sysex::Event::Escape(d.into()));
    let marker = meta_event(meta::Event::text(TextType::Marker, "m"));
    let check = |events| single_track(events).map(drop);
    let file = single_track(vec![(0, complete_sysex(&[0x43, 0x12, 0x00, 0x07]))]).unwrap();
    assert_eq!(
        body(&file)[..8],
        [0x00, 0xF0, 0x05, 0x43, 0x12, 0x00, 0x07, 0xF7]
    );
    let ended = |t| {
        Err(smf::read::BuildError::SysExNotEnded {
            track: 0,
            tick: Tick::new(t),
        })
    };
    let interrupted = |t| {
        Err(smf::read::BuildError::SysExInterrupted {
            track: 0,
            tick: Tick::new(t),
        })
    };
    assert_eq!(check(vec![(5, first_packet(&[0x43, 0x12]))]), ended(5));
    assert_eq!(check(vec![(5, first_packet(&[]))]), ended(5));
    // Divided: the last packet ends it.
    let divided = |last: &[u8]| {
        vec![
            (0, first_packet(&[0x43])),
            (1, escape(&[0x12])),
            (2, marker.clone()),
            (3, escape(last)),
        ]
    };
    assert_eq!(check(divided(&[0x00, 0xF7])), Ok(()));
    assert_eq!(check(divided(&[0x00])), ended(0));
    // A channel message or another `F0` inside it.
    assert_eq!(
        check(vec![(0, first_packet(&[1])), (2, note(0, 60))]),
        interrupted(2)
    );
    assert_eq!(
        check(vec![(0, first_packet(&[1])), (2, complete_sysex(&[2]))]),
        interrupted(2)
    );
    // An escape with no open message needs no `F7`.
    let lone = vec![
        (0, escape(&[0xF3, 1])),
        (0, complete_sysex(&[0x43])),
        (1, escape(&[9])),
    ];
    assert_eq!(check(lone), Ok(()));
}

// ---- what a read changes ------------------------------------------------------

/// A Sequence Number or an SMPTE Offset after a channel message, and a Track
/// Name or copyright notice after tick 0, are not where SMF 1.0 section 3.3
/// puts them: a read drops each and lists it as `Late`, and the file then
/// writes and reads back with nothing to change.
#[test]
fn a_late_opening_meta_is_dropped_and_listed() {
    let at = smpte_offset(1, 0, 0, 0, SmpteFrameRate::Fps25, 0);
    let file = read(
        0,
        &[vec![
            RawEvent::note_on(0, 0, 60, 100),
            meta(0, 0x00, &[0, 4]),
            meta(0, 0x54, &[1 << 5 | 1, 0, 0, 0, 0]),
            meta(5, 0x03, b"late"),
            meta(475, 0x02, b"(C)"),
        ]],
    );
    let t = &file.tracks()[0];
    assert_eq!(
        (
            file.sequence_number(0),
            t.track_name(),
            file.copyright_notice()
        ),
        (None, None, None)
    );
    assert_eq!(file.smpte_offset(0), None);
    assert_eq!(unspecified(&file, 0).len(), 1);
    assert_eq!(
        placed(&file),
        [
            changed(
                0,
                0,
                meta::Opening::SequenceNumber(4),
                read::Placement::Late
            ),
            changed(0, 0, meta::Opening::SmpteOffset(at), read::Placement::Late),
            changed(
                0,
                5,
                meta::Opening::SequenceTrackName(b"late".as_slice().into()),
                read::Placement::Late
            ),
            changed(
                0,
                480,
                meta::Opening::CopyrightNotice(b"(C)".as_slice().into()),
                read::Placement::Late
            ),
        ]
    );
    let again = read_bytes(encoded(&file)).unwrap();
    assert_eq!((&again, again.read_changes()), (&file, [].as_slice()));
}

/// A Track Name or copyright notice at tick 0 but after a channel message is at
/// time 0 as the specification asks: it becomes the track's field, written
/// first, and the read lists it as moved. One before any such event is where it
/// belongs and is not listed.
#[test]
fn an_opening_meta_at_time_0_after_an_event_is_moved() {
    let moved = read(
        0,
        &[vec![
            RawEvent::note_on(0, 0, 60, 100),
            meta(0, 0x03, b"n"),
            meta(0, 0x02, b"(C)"),
        ]],
    );
    let t = &moved.tracks()[0];
    assert_eq!(
        (t.track_name(), moved.copyright_notice()),
        (Some("n"), Some(&b"(C)"[..]))
    );
    assert_eq!(unspecified(&moved, 0).len(), 1);
    assert_eq!(
        placed(&moved),
        [
            changed(
                0,
                0,
                meta::Opening::SequenceTrackName(b"n".as_slice().into()),
                read::Placement::Moved
            ),
            changed(
                0,
                0,
                meta::Opening::CopyrightNotice(b"(C)".as_slice().into()),
                read::Placement::Moved
            ),
        ]
    );
    assert_eq!(
        body(&moved)[..9],
        [0, 0xFF, 0x02, 3, b'(', b'C', b')', 0, 0xFF]
    );
    let first = read(
        0,
        &[vec![meta(0, 0x03, b"n"), RawEvent::note_on(0, 0, 60, 100)]],
    );
    assert_eq!(placed(&first), []);
}

/// A track holds one of each: a second Sequence Number, Track Name, SMPTE
/// Offset or copyright notice is dropped and listed as a duplicate, the first
/// kept.
#[test]
fn a_second_opening_meta_is_a_listed_duplicate() {
    let file = read(
        0,
        &[vec![
            meta(0, 0x00, &[0, 1]),
            meta(0, 0x00, &[0, 2]),
            meta(0, 0x03, b"a"),
            meta(0, 0x03, b"b"),
            meta(0, 0x02, b"(C) 1"),
            meta(0, 0x02, b"(C) 2"),
        ]],
    );
    let t = &file.tracks()[0];
    assert_eq!(
        (
            file.sequence_number(0),
            t.track_name(),
            file.copyright_notice()
        ),
        (Some(1), Some("a"), Some(&b"(C) 1"[..]))
    );
    assert_eq!(
        placed(&file),
        [
            changed(
                0,
                0,
                meta::Opening::SequenceNumber(2),
                read::Placement::Duplicate
            ),
            changed(
                0,
                0,
                meta::Opening::SequenceTrackName(b"b".as_slice().into()),
                read::Placement::Duplicate
            ),
            changed(
                0,
                0,
                meta::Opening::CopyrightNotice(b"(C) 2".as_slice().into()),
                read::Placement::Duplicate
            ),
        ]
    );
}

/// A Sequence Number or SMPTE Offset with data past the bytes it defines keeps
/// the event and drops the rest (SMF 1.0 section 3.3: a program ignores
/// everything past what it knows); the read lists the bytes it dropped, also
/// for an event it drops as late.
#[test]
fn bytes_past_a_sequence_number_or_an_smpte_offset_are_dropped_and_listed() {
    let at = smpte_offset(1, 2, 3, 4, SmpteFrameRate::Fps25, 5);
    let file = read(
        0,
        &[vec![
            meta(0, 0x00, &[0, 7, 0xAA, 0xBB]),
            meta(0, 0x54, &[1 << 5 | 1, 2, 3, 4, 5, 0xCC]),
        ]],
    );
    assert_eq!(file.sequence_number(0), Some(7));
    assert_eq!(file.smpte_offset(0), Some(at));
    let truncated =
        |lead, extra: &[u8]| changed(0, 0, lead, read::Placement::Truncated(extra.into()));
    assert_eq!(
        placed(&file),
        [
            truncated(meta::Opening::SequenceNumber(7), &[0xAA, 0xBB]),
            truncated(meta::Opening::SmpteOffset(at), &[0xCC]),
        ]
    );
    assert_eq!(body(&file)[..6], [0, 0xFF, 0x00, 2, 0, 7]);
    let again = read_bytes(encoded(&file)).unwrap();
    assert_eq!((&again, again.read_changes()), (&file, [].as_slice()));
    // Late as well: both changes are listed.
    let late = read(
        0,
        &[vec![
            RawEvent::note_on(0, 0, 60, 100),
            meta(0, 0x00, &[0, 7, 0xAA]),
        ]],
    );
    assert_eq!(
        placed(&late),
        [
            truncated(meta::Opening::SequenceNumber(7), &[0xAA]),
            changed(
                0,
                0,
                meta::Opening::SequenceNumber(7),
                read::Placement::Late
            ),
        ]
    );
}

/// A track with no End of Track ends at its last item, a dropped late event
/// included: dropping it does not move the end.
#[test]
fn a_dropped_late_event_does_not_move_the_end_of_a_track_with_no_end_of_track() {
    let mut bytes = smf_bytes(
        0,
        Division::Metrical(TPQ),
        &[vec![
            RawEvent::note_on(0, 0, 60, 100),
            RawEvent::note_off(50, 0, 60, 0),
            meta(50, 0x03, b"late"),
        ]],
    );
    // Cut the End of Track (`00 FF 2F 00`) and the chunk's length with it.
    bytes.truncate(bytes.len() - 4);
    let length = u32::from_be_bytes(bytes[18..22].try_into().unwrap()) - 4;
    bytes[18..22].copy_from_slice(&length.to_be_bytes());
    let file = read_bytes(&bytes).unwrap();
    assert_eq!(file.tracks()[0].end_of_track(), Tick::new(100));
    assert_eq!(unspecified(&file, 0).len(), 2);
    assert_eq!(
        placed(&file),
        [changed(
            0,
            100,
            meta::Opening::SequenceTrackName(b"late".as_slice().into()),
            read::Placement::Late
        )]
    );
}

/// A SysEx payload is 7-bit: `F0` and `F7` are not part of it, and a byte of
/// 128 or more is refused when it is built.
#[test]
fn a_sysex_payload_refuses_a_byte_of_128_or_more() {
    for byte in [0x80, 0xF0, 0xF7, 0xFF] {
        assert_eq!(sysex::Event::complete(&[1, byte]), None, "{byte:#x}");
        assert_eq!(sysex::Event::first_packet(&[byte]), None, "{byte:#x}");
    }
    assert!(sysex::Event::complete(&[0, 0x7F]).is_some());
    assert!(sysex::Event::first_packet(&[]).is_some());
}

/// An `F0` event with a byte of 128 or more is no SysEx message: it is read as
/// the escape of the bytes it sends, and it interrupts a divided message before
/// it.
#[test]
fn an_f0_event_with_an_8_bit_byte_is_read_as_an_escape() {
    let file = read(
        0,
        &[vec![
            RawEvent::new(0, [0xF0, 2, 1, 2]),
            RawEvent::new(1, [0xF0, 3, 0x90, 5, 0xF7]),
        ]],
    );
    let events: Vec<_> = unspecified(&file, 0).into_iter().map(|(_, e)| e).collect();
    assert_eq!(events[0], complete_sysex(&[1, 2]));
    assert_eq!(
        events[1],
        Event::SysEx(sysex::Event::Escape(vec![0xF0, 0x90, 5, 0xF7].into()))
    );
    assert_eq!(
        placed(&file),
        [
            read::Change::SysExEscaped {
                track: 0,
                tick: Tick::new(1)
            },
            read::Change::SysExClosed {
                track: 0,
                tick: Tick::new(0)
            },
        ]
    );
    let again = read_bytes(encoded(&file)).unwrap();
    assert_eq!((&again, again.read_changes()), (&file, [].as_slice()));
}

/// A copyright notice is in the first track: one in another track is dropped
/// and listed, in every format.
#[test]
fn a_copyright_notice_outside_the_first_track_is_dropped_and_listed() {
    let tracks = [vec![meta(0, 0x02, b"(C)")], vec![meta(0, 0x02, b"(C)")]];
    for format in [1, 2] {
        let file = read(format, &tracks);
        assert_eq!(file.copyright_notice(), Some(&b"(C)"[..]));
        assert_eq!(
            placed(&file),
            [changed(
                1,
                0,
                meta::Opening::CopyrightNotice(b"(C)".as_slice().into()),
                read::Placement::NotInFirstTrack
            )]
        );
    }
}

/// A divided System Exclusive message that is interrupted by a channel message
/// or another `F0` event, or never ended by an `F7` packet, is closed: its first
/// packet is a whole message and the writer ends it with `F7`. A divided message
/// that is ended is read as it is.
#[test]
fn an_unended_divided_sysex_is_closed_and_listed() {
    let closed = |at| read::Change::SysExClosed {
        track: 0,
        tick: Tick::new(at),
    };
    // Never ended.
    let file = read(0, &[vec![RawEvent::new(7, [0xF0, 2, 1, 2])]]);
    assert_eq!(
        unspecified(&file, 0),
        [(Tick::new(7), complete_sysex(&[1, 2]))]
    );
    assert_eq!(placed(&file), [closed(7)]);
    assert_eq!(body(&file)[..6], [7, 0xF0, 3, 1, 2, 0xF7]);
    // Interrupted by a channel message, and by another `F0`.
    let file = read(
        0,
        &[vec![
            RawEvent::new(0, [0xF0, 2, 1, 2]),
            RawEvent::note_on(3, 0, 60, 100),
            RawEvent::new(0, [0xF0, 2, 3, 4]),
            RawEvent::new(0, [0xF0, 2, 5, 0xF7]),
        ]],
    );
    let events: Vec<_> = unspecified(&file, 0).into_iter().map(|(_, e)| e).collect();
    assert_eq!(events[0], complete_sysex(&[1, 2]));
    assert_eq!(events[2], complete_sysex(&[3, 4]));
    assert_eq!(events[3], complete_sysex(&[5]));
    assert_eq!(placed(&file), [closed(0), closed(3)]);
    let again = read_bytes(encoded(&file)).unwrap();
    assert_eq!((&again, again.read_changes()), (&file, [].as_slice()));
    // Ended: the packets stay as the file has them.
    let ended = read(
        0,
        &[vec![
            RawEvent::new(0, [0xF0, 2, 1, 2]),
            RawEvent::new(1, [0xF7, 2, 3, 0xF7]),
        ]],
    );
    assert_eq!(unspecified(&ended, 0)[0].1, first_packet(&[1, 2]));
    assert_eq!(placed(&ended), []);
}
