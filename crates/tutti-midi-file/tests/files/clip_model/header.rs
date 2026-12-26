use super::*;
use tutti_ump::midi2;

// ---- the configuration header (M2-116 sections 6 to 6.1.2) ----------------

/// Section 6: Set Profile On messages come first, carry no DCS, and the DCTPQ follows them. Kept in
/// the header, written back before the DCTPQ. Spec: m2-116/hdr/1, m2-116/hdr/2, m2-116/hdr/3,
/// m2-116/hdr/4, m2-116/hdr/5, m2-116/hdr/6, m2-116/hdr/7, m2-116/hdr/8, m2-116/5#2, m2-116/5#3,
/// m2-116/6#1, m2-116/6#3, m2-116/6#4, m2-116/6#5, m2-116/6#6, m2-116/3.2.1#1, m2-116/3.2.1#2,
/// m2-116/6.2#1
#[test]
fn set_profile_on_before_the_dctpq_is_accepted() {
    let messages = concat(&[&set_profile_on(), &set_profile_on_for(MPE)]);
    let mut parts = messages.clone();
    parts.extend(with_header(&[]));
    let file = read_clip(clip(&parts)).unwrap();
    let header = file.configuration_header().messages();
    assert_eq!(header.len(), messages.len());
    assert!(header.iter().all(|(t, _)| *t == Tick::new(0)));
    // The write puts them before the DCTPQ again, with no DCS between.
    let written = encoded_clip(&file);
    let mut expected = MAGIC.to_vec();
    for ump in concat(&[&messages, &[delta_clockstamp(0), dctpq(TPQ)]]) {
        for w in ump.words() {
            expected.extend_from_slice(&w.to_be_bytes());
        }
    }
    assert!(written.starts_with(&expected));
    assert_eq!(read_clip(&written).unwrap(), file);
}

/// Anything else before the DCTPQ is not allowed: a note, or a SysEx that is
/// not a Set Profile On.
/// Spec: m2-116/3.2.1#1, m2-116/6#5
#[test]
fn a_message_before_the_dctpq_is_refused() {
    let mut note_first = vec![delta_clockstamp(0), clip_note_on(60, 1)];
    note_first.extend(with_header(&[]));
    assert_eq!(
        clip_error(&note_first),
        (0, clip::ParseError::DctpqNotFirst)
    );
    let other_sysex = sysex7(tutti_ump::Form::Complete, &[0x7E, 0x7F, 0x06, 0x01]);
    let mut parts = vec![other_sysex];
    parts.extend(with_header(&[]));
    assert_eq!(clip_error(&parts), (0, clip::ParseError::DctpqNotFirst));
}

/// Section 6: the header may hold other messages that configure a receiver,
/// each behind its own DCS. They are in the model, in order with their delta
/// times, are not events of the sequence, and write back.
/// Spec: m2-116/6#7, m2-116/6.1#1, m2-116/6.3#1, m2-116/2#1
#[test]
fn a_header_with_program_change_cc_and_sysex_round_trips() {
    let control = Ump::from(Message::Midi2ChannelVoice(
        Address::from(MidiChannel::MIN),
        midi2::ChannelVoice::ControlChange {
            controller: tutti_midi1::control_change::ControllerNumber::new(7).unwrap(),
            value: ControlValue::CENTER,
        },
    ));
    let sysex = sysex7(tutti_ump::Form::Complete, &[0x7D, 1, 2, 3]);
    let file = read_clip(clip(&with_header(&[
        delta_clockstamp(0),
        program_change(),
        delta_clockstamp(10),
        control,
        delta_clockstamp(5),
        sysex,
    ])))
    .unwrap();
    let ticks: Vec<u64> = file
        .configuration_header()
        .messages()
        .iter()
        .map(|(t, _)| t.get())
        .collect();
    assert_eq!(ticks, [0, 10, 15]);
    assert_eq!(file.configuration_header().messages()[2].1, sysex);
    // Not on the sequence's timeline, not sounding at bar 1.
    assert_eq!(file.sequence_data().events().len(), 2);
    assert_eq!(file.timeline().packets.len(), 2);
    assert_eq!(read_clip(encoded_clip(&file)).unwrap(), file);
}

/// Spec: m2-116/6.1#3, m2-116/6.1.1#3
#[test]
fn two_header_set_tempos_are_refused() {
    let parts = with_header(&[
        delta_clockstamp(0),
        set_tempo(100.0),
        delta_clockstamp(0),
        set_tempo(90.0),
    ]);
    assert_eq!(
        clip_error(&parts),
        (4, clip::ParseError::DuplicateConfigurationHeaderSetTempo)
    );
}

/// Section 6.1.1: the Set Tempo is the first message after the DCTPQ,
/// at a delta of 0 (or sharing the DCTPQ's DCS, which is also 0).
/// Spec: m2-116/6.1.1#1, m2-116/6.1.1#2
#[test]
fn a_header_set_tempo_not_first_or_not_at_delta_zero_is_misplaced() {
    let after_other = with_header(&[
        delta_clockstamp(0),
        program_change(),
        delta_clockstamp(0),
        set_tempo(100.0),
    ]);
    assert_eq!(
        clip_error(&after_other),
        (4, clip::ParseError::MisplacedConfigurationHeaderSetTempo)
    );
    let late = with_header(&[delta_clockstamp(7), set_tempo(100.0)]);
    assert_eq!(
        clip_error(&late),
        (2, clip::ParseError::MisplacedConfigurationHeaderSetTempo)
    );
    // Sharing the DCTPQ's DCS (no DCS of its own) is first at delta 0.
    let sharing = with_header(&[set_tempo(100.0)]);
    assert!(read_clip(clip(&sharing)).is_ok());
}

/// Spec: m2-116/6.1#3, m2-116/6.1.2#3
#[test]
fn two_header_time_signatures_are_refused() {
    let parts = with_header(&[
        delta_clockstamp(0),
        time_signature(),
        delta_clockstamp(0),
        time_signature(),
    ]);
    assert_eq!(
        clip_error(&parts),
        (
            4,
            clip::ParseError::DuplicateConfigurationHeaderSetTimeSignature
        )
    );
}

/// Section 6.1.2: the Set Time Signature follows the Set Tempo immediately (or
/// is first when there is no Set Tempo).
/// Spec: m2-116/6.1#2, m2-116/6.1.2#1
#[test]
fn a_header_time_signature_must_follow_the_set_tempo_immediately() {
    let behind_other = with_header(&[
        delta_clockstamp(0),
        set_tempo(100.0),
        delta_clockstamp(0),
        program_change(),
        delta_clockstamp(0),
        time_signature(),
    ]);
    assert_eq!(
        clip_error(&behind_other),
        (
            6,
            clip::ParseError::MisplacedConfigurationHeaderSetTimeSignature
        )
    );
    let before_tempo = with_header(&[
        delta_clockstamp(0),
        time_signature(),
        delta_clockstamp(0),
        set_tempo(100.0),
    ]);
    // The tempo is then not first.
    assert_eq!(
        clip_error(&before_tempo),
        (4, clip::ParseError::MisplacedConfigurationHeaderSetTempo)
    );
    let after_other_no_tempo = with_header(&[
        delta_clockstamp(0),
        program_change(),
        delta_clockstamp(0),
        time_signature(),
    ]);
    assert_eq!(
        clip_error(&after_other_no_tempo),
        (
            4,
            clip::ParseError::MisplacedConfigurationHeaderSetTimeSignature
        )
    );
    for ok in [
        with_header(&[
            delta_clockstamp(0),
            set_tempo(100.0),
            delta_clockstamp(0),
            time_signature(),
        ]),
        with_header(&[delta_clockstamp(0), time_signature()]),
    ] {
        assert!(read_clip(clip(&ok)).is_ok());
    }
}

/// **The header's Set Tempo is the tempo from the start of the sequence**: the
/// header's clock runs before Start of Clip, so its tempo is at sequence tick
/// 0, and a Set Tempo in the sequence is an ordinary change after it.
/// Spec: m2-116/6.1.1#1, m2-116/6.1.1#4
#[test]
fn the_header_set_tempo_is_the_tempo_from_the_start_of_the_sequence() {
    let q = u32::from(TPQ);
    let mut parts = vec![
        delta_clockstamp(0),
        dctpq(TPQ),
        delta_clockstamp(0),
        set_tempo(100.0),
        delta_clockstamp(0),
        start(),
    ];
    parts.extend([
        delta_clockstamp(q),
        set_tempo(50.0),
        delta_clockstamp(q),
        clip_note_on(60, 1),
        delta_clockstamp(0),
        end(),
    ]);
    let file = read_clip(clip(&parts)).unwrap();
    let map = file.tempo_map();
    assert_eq!(map.tempo_at(Beat::new(0.5)), Bpm::new(100.0).unwrap());
    assert_eq!(map.tempo_at(Beat::new(1.5)), Bpm::new(50.0).unwrap());
    // One beat at 100 BPM (0.6 s) and one at 50 (1.2 s).
    let close = |a: Seconds, b: f64| assert!((a.get() - b).abs() < 1e-9, "{a:?} vs {b}");
    close(file.seconds_at(Tick::new(2 * u64::from(q))), 1.8);
    assert_eq!(file.configuration_header().messages().len(), 1);
}

/// Section 3.2.2: a gap past 1,048,575 ticks is written as a DCS of 1,048,575
/// followed by a Null message, once per restart, then the remainder's DCS.
/// Spec: m2-116/3.2.2#4, m2-104/7.2.3.2#3
#[test]
fn a_long_gap_is_written_as_dcs_then_a_null() {
    let gap: u32 = 2 * 0x000F_FFFF + 3;
    let sequence = sequence(vec![
        (0, clip_note_on(60, 1)),
        (u64::from(gap), clip_note_off(60)),
    ]);
    let bytes = encoded_clip(&Clip::new(DIVISION, ConfigurationHeader::new(), sequence).unwrap());
    let words: Vec<u32> = bytes[8..]
        .chunks(4)
        .map(|c| u32::from_be_bytes(c.try_into().unwrap()))
        .collect();
    let (max, noop) = (delta_clockstamp(0x000F_FFFF).words()[0], 0u32);
    let expect = [max, noop, max, noop, delta_clockstamp(3).words()[0]];
    assert!(
        words.windows(5).any(|w| w == expect),
        "no DCS, Null, DCS, Null, DCS run in {words:08x?}"
    );
}
