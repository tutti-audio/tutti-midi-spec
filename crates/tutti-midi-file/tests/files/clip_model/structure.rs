use super::*;

// ---- structure (M2-116 sections 6 and 7): one error variant per rule ------

/// Spec: m2-116/3.2.1#1, m2-116/6#5
#[test]
fn a_dctpq_after_a_message_is_refused() {
    // Start of Clip, then the DCTPQ: the DCTPQ is not first.
    let parts = [
        delta_clockstamp(0),
        start(),
        delta_clockstamp(0),
        dctpq(TPQ),
        delta_clockstamp(0),
        end(),
    ];
    assert_eq!(clip_error(&parts), (0, clip::ParseError::DctpqNotFirst));
}

/// Spec: m2-116/3.2.1#1
#[test]
fn a_second_dctpq_is_refused() {
    let mut parts = valid_clip_packets();
    parts.splice(2..2, [delta_clockstamp(0), dctpq(TPQ)]);
    // The second DCTPQ, behind its Delta Clockstamp.
    assert_eq!(clip_error(&parts), (2, clip::ParseError::DuplicateDctpq));
}

/// Spec: m2-116/7#3
#[test]
fn a_second_start_of_clip_is_refused() {
    let mut parts = valid_clip_packets();
    parts.splice(4..4, [delta_clockstamp(0), start()]);
    assert_eq!(
        clip_error(&parts),
        (4, clip::ParseError::DuplicateStartOfClip)
    );
}

/// Spec: m2-116/7.3#2
#[test]
fn data_after_end_of_clip_is_refused() {
    let mut parts = valid_clip_packets();
    parts.extend([delta_clockstamp(0), clip_note_on(61, 1)]);
    // The Delta Clockstamp after the ten packets of the clip.
    assert_eq!(
        clip_error(&parts),
        (10, clip::ParseError::DataAfterEndOfClip)
    );
}

/// Spec: m2-116/3.2.1#1, m2-116/6#5
#[test]
fn a_clip_without_a_dctpq_is_refused() {
    let parts = [delta_clockstamp(0), start(), delta_clockstamp(0), end()];
    assert_eq!(clip_error(&parts), (0, clip::ParseError::MissingDctpq));
}

/// The ticks per quarter note run from 1 to 65535, and 0 is reserved
/// (M2-104 section 7.2.3.1).
/// Spec: m2-104/7.2.3.1#1
#[test]
fn a_dctpq_is_1_to_65535_and_zero_is_refused() {
    let mut parts = valid_clip_packets();
    parts[1] = dctpq(0);
    assert_eq!(clip_error(&parts), (0, clip::ParseError::ZeroDctpq));
    for ticks in [1, u16::MAX] {
        parts[1] = dctpq(ticks);
        let file = read_clip(clip(&parts)).unwrap();
        assert_eq!(file.dctpq().get(), ticks);
    }
}

/// M2-104 section 7.2.3.1: an application may use a wall clock time base, a
/// Set Tempo of 60 beats per minute and a DCTPQ equal to the ticks a second.
/// With 1000 ticks per quarter note at 60 bpm a tick is a millisecond, so a note
/// at tick 2500 sounds at 2.5 seconds.
/// Spec: m2-104/7.2.3.1#2
#[test]
fn a_wall_clock_clip_has_a_millisecond_tick() {
    let parts = [
        delta_clockstamp(0),
        dctpq(1000),
        delta_clockstamp(0),
        start(),
        delta_clockstamp(0),
        set_tempo(60.0),
        delta_clockstamp(2500),
        clip_note_on(60, 0x8000),
        delta_clockstamp(500),
        clip_note_off(60),
        delta_clockstamp(0),
        end(),
    ];
    let file = read_clip(clip(&parts)).unwrap();
    let events = &file.sequence_data().events();
    let note = events
        .iter()
        .find(|(_, e)| matches!(e.decode(), Ok(Message::Midi2ChannelVoice(..))))
        .unwrap();
    assert_eq!(note.0, Tick::new(2500));
    let seconds = file.seconds_at(note.0).get();
    assert!((seconds - 2.5).abs() < 1e-9, "{seconds}");
}

/// Spec: m2-116/7#3, m2-116/7.1#1
#[test]
fn a_clip_without_start_of_clip_is_refused() {
    let parts = [delta_clockstamp(0), dctpq(TPQ), delta_clockstamp(0), end()];
    assert_eq!(
        clip_error(&parts),
        (2, clip::ParseError::MissingStartOfClip)
    );
}

/// Spec: m2-116/7#4, m2-116/7.3#1
#[test]
fn a_clip_without_end_of_clip_is_refused() {
    let mut parts = valid_clip_packets();
    parts.truncate(parts.len() - 2);
    // Where the eight packets end.
    assert_eq!(clip_error(&parts), (8, clip::ParseError::MissingEndOfClip));
}

/// Timing and padding are not structure: a Delta Clockstamp, a Null and JR
/// messages may come before the DCTPQ and Start of Clip.
#[test]
fn clockstamps_and_jr_messages_do_not_count_as_content() {
    let mut parts = vec![
        utility(Utility::Noop),
        utility(Utility::Jr(Jr::Clock(Timestamp::new(7)))),
        delta_clockstamp(5),
    ];
    parts.extend(valid_clip_packets());
    assert!(read_clip(clip(&parts)).is_ok());
}

/// Spec: m2-116/5#1
#[test]
fn the_magic_alignment_and_a_cut_packet_are_refused() {
    let good = clip(&valid_clip_packets());
    assert!(matches!(
        MidiFile::from_bytes(b"SMF2CLI"),
        Err(midi_file::ReadError::Unrecognized)
    ));
    // A Clip File's own reader names the magic it did not find.
    assert_eq!(
        Clip::from_bytes(b"SMF2CLI"),
        Err(clip::ReadError::Parse {
            word: 0,
            error: clip::ParseError::FileHeader,
        })
    );
    // And the Standard MIDI File's reader names what it did not find: its header
    // chunk.
    assert_eq!(
        Smf::from_bytes(&good),
        Err(smf::read::ReadError::Parse {
            track: None,
            offset: 0,
            error: smf::read::ParseError::MissingHeaderChunk,
        })
    );
    assert_eq!(
        Clip::from_bytes(b"MThd\0\0\0\x06\0\0\0\x01\0\x60"),
        Err(clip::ReadError::Parse {
            word: 0,
            error: clip::ParseError::FileHeader,
        })
    );
    let mut odd = good.clone();
    odd.push(0);
    assert!(matches!(
        read_clip(&odd),
        // The word the stray byte starts.
        Err(clip::ReadError::Parse {
            word,
            error: clip::ParseError::Unaligned,
        }) if word == (good.len() - 8) / 4
    ));
    // End of Clip is a 128-bit message: cut it to one word.
    let cut = &good[..good.len() - 12];
    assert!(matches!(
        read_clip(cut),
        // The one word of the cut packet is past the whole packets.
        Err(clip::ReadError::Parse {
            word,
            error: clip::ParseError::MessageTruncated,
        }) if word == (cut.len() - 8) / 4 - 1
    ));
}

/// **No strict prefix of a valid clip is itself a clip, and none panics.**
#[test]
fn no_prefix_of_a_valid_clip_is_accepted() {
    let bytes = clip(&valid_clip_packets());
    assert!(read_clip(&bytes).is_ok());
    for n in 0..bytes.len() {
        assert!(
            read_clip(&bytes[..n]).is_err(),
            "the first {n} of {} bytes were accepted",
            bytes.len()
        );
    }
}
