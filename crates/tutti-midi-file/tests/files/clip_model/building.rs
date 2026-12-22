use super::*;

// ---- building a clip ------------------------------------------------------

#[test]
fn what_a_clip_cannot_hold_is_refused() {
    let one = |event| {
        Clip::new(
            DIVISION,
            ConfigurationHeader::new(),
            sequence(vec![(0, event)]),
        )
    };
    // The file's own structure is not an event.
    for structure in [
        Message::Stream(Stream::StartOfClip),
        Message::Stream(Stream::EndOfClip),
        Message::Utility(Utility::Noop),
        Message::Utility(Utility::DeltaClockstamp(
            DeltaClockstamp::TicksPerQuarterNote(TicksPerQuarterNote::new(1).unwrap()),
        )),
    ] {
        let refusal = if matches!(structure, Message::Stream(_)) {
            Unsupported::StartOrEndOfClip
        } else {
            Unsupported::Utility
        };
        assert!(
            matches!(
                one(structure.into()),
                Err(clip::BuildError::Unsupported { part: clip::Part::SequenceData, message: got }) if got == refusal
            ),
            "{structure:?}"
        );
    }
}

/// M2-116 section 3.2.2: a Delta Clockstamp holds 20 bits and a Null message
/// restarts the count, so a gap of any length is written and read back. Past
/// a `u32` it is 4096 restarts.
#[test]
fn a_gap_past_a_u32_round_trips() {
    let at = u64::from(u32::MAX) + 1;
    let file = Clip::new(
        DIVISION,
        ConfigurationHeader::new(),
        clip::SequenceData::new()
            .push(Tick::new(at), clip_note_on(60, 1))
            .unwrap()
            .end_of_clip_at_least(Tick::new(at + 7)),
    )
    .unwrap();
    let bytes = encoded_clip(&file);
    // 4096 restarts of two words each, and the Delta Clockstamps around them.
    assert!(bytes.len() > 4096 * 8);
    assert_eq!(read_clip(&bytes).unwrap(), file);
}

/// A gap whose Null restarts would not fit 4 GB is refused when the clip is
/// built, not written into memory.
#[test]
fn a_gap_too_long_to_write_is_too_large() {
    assert_eq!(
        Clip::new(
            DIVISION,
            ConfigurationHeader::new(),
            clip::SequenceData::new().end_of_clip_at_least(Tick::new(u64::MAX))
        ),
        Err(clip::BuildError::TooLarge)
    );
}

// ---- notes ----------------------------------------------------------------

fn notes_of(events: Vec<(u64, Ump)>) -> Vec<tutti_midi_file::events::Note> {
    Clip::new(DIVISION, ConfigurationHeader::new(), sequence(events))
        .unwrap()
        .sequence_data()
        .notes()
        .collect()
}

#[test]
fn a_note_off_only_closes_its_own_group() {
    let g1 = Group::new(1).unwrap();
    let notes = notes_of(vec![
        (0, clip_note_on(60, 100)),
        (
            10,
            note_off(
                Address {
                    group: g1,
                    channel: MidiChannel::MIN,
                },
                60,
                0,
            ),
        ),
        (20, clip_note_off(60)),
    ]);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].end, Tick::new(20));
}

/// A MIDI 2.0 Note On at velocity 0 is a note (M2-104 section 7.4.2), and
/// neither starts nor ends one here.
#[test]
fn a_midi2_note_on_at_velocity_zero_is_neither_start_nor_end() {
    let notes = notes_of(vec![
        (0, clip_note_on(60, 100)),
        (10, clip_note_on(60, 0)),
        (20, clip_note_off(60)),
    ]);
    assert_eq!(notes.len(), 1);
    assert_eq!(
        (notes[0].start, notes[0].end),
        (Tick::new(0), Tick::new(20))
    );
}

/// An SMF and a Clip File holding the same MIDI 1.0 messages pair the same
/// notes: the file layer keeps the vocabulary one.
#[test]
fn an_smf_and_a_clip_of_the_same_messages_pair_the_same_notes() {
    let message = |on: bool| {
        let (note, velocity) = (NoteNumber::new(64).unwrap(), U7::new(90).unwrap());
        if on {
            tutti_midi1::channel_voice::Message::NoteOn { note, velocity }
        } else {
            tutti_midi1::channel_voice::Message::NoteOff { note, velocity }
        }
    };
    let smf_event = |on| Event::Midi {
        channel: MidiChannel::MIN,
        message: message(on),
    };
    let packet = |on| Message::Midi1ChannelVoice(Address::from(MidiChannel::MIN), message(on));
    let smf = crate::common::format0(
        SMF_DIVISION,
        common::track(vec![(0, smf_event(true)), (96, smf_event(false))]),
    )
    .unwrap();
    let clip = Clip::new(
        DIVISION,
        ConfigurationHeader::new(),
        sequence(vec![(0, packet(true).into()), (96, packet(false).into())]),
    )
    .unwrap();
    let a = read_bytes(encoded(&smf)).unwrap();
    let b = read_clip(encoded_clip(&clip)).unwrap();
    assert!(a.tracks()[0].notes().eq(b.sequence_data().notes()));
    // The file's Set Tempo and Time Signature come first.
    let Event::Midi { channel, message } = a.tracks()[0].events()[2].1 else {
        panic!("a channel message");
    };
    assert_eq!(
        Ump::from(Message::midi1(channel, message)),
        b.sequence_data().events()[0].1
    );
}
