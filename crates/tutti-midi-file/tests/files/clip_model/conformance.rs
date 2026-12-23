use super::*;
use tutti_ump::flex;
use tutti_ump::midi2;

// ---- M2-116 conformance of the reader and the writer -----------

fn is_dcs(ump: Ump) -> bool {
    matches!(
        ump.decode(),
        Ok(Message::Utility(Utility::DeltaClockstamp(_)))
    )
}

/// A MIDI-CI message `7E 7F 0D <sub_id2> ...` as one System Exclusive packet.
fn ci_status_packet(sub_id2: u8, status: tutti_ump::Form) -> Ump {
    sysex7(status, &[0x7E, 0x7F, 0x0D, sub_id2, 0, 0])
}

/// Section 3.2.1 and section 6: the DCTPQ has a preceding Delta
/// Clockstamp (DCS) with its tick count set to 0.
/// Spec: m2-116/3.2.1#2, m2-116/6#6
#[test]
fn the_dctpq_has_a_zero_delta_clockstamp_before_it() {
    let tail = [delta_clockstamp(0), start(), delta_clockstamp(0), end()];
    let with = |before: &[Ump]| -> Vec<Ump> {
        let mut parts = before.to_vec();
        parts.push(dctpq(TPQ));
        parts.extend_from_slice(&tail);
        parts
    };
    assert!(read_clip(clip(&with(&[delta_clockstamp(0)]))).is_ok());
    assert_eq!(
        clip_error(&with(&[])),
        (0, clip::ParseError::DctpqDeltaClockstamp)
    );
    assert_eq!(
        clip_error(&with(&[delta_clockstamp(5)])),
        (0, clip::ParseError::DctpqDeltaClockstamp)
    );
    // It follows the Set Profile On messages, and its DCS is the one after them.
    assert!(
        read_clip(clip(&with(&concat(&[
            &set_profile_on(),
            &[delta_clockstamp(0)]
        ]))))
        .is_ok()
    );
    assert_eq!(
        clip_error(&with(&concat(&[&set_profile_on(), &[delta_clockstamp(2)]]))),
        (
            set_profile_on().len(),
            clip::ParseError::DctpqDeltaClockstamp
        )
    );
}

/// Section 6: a Set Profile On message has no Delta
/// Clockstamp (DCS) before it.
/// Spec: m2-116/6#4
#[test]
fn a_set_profile_on_has_no_delta_clockstamp_before_it() {
    let after = [
        delta_clockstamp(0),
        dctpq(TPQ),
        delta_clockstamp(0),
        start(),
        delta_clockstamp(0),
        end(),
    ];
    let with = |before: &[Ump]| -> Vec<Ump> {
        let mut parts = before.to_vec();
        parts.extend_from_slice(&after);
        parts
    };
    assert!(read_clip(clip(&with(&set_profile_on()))).is_ok());
    assert_eq!(
        clip_error(&with(&concat(&[&[delta_clockstamp(0)], &set_profile_on()]))),
        (1, clip::ParseError::SetProfileOnDeltaClockstamp)
    );
    // Nor before a later packet of one message.
    let parts = set_profile_on();
    let cut = concat(&[&parts[..1], &[delta_clockstamp(0)], &parts[1..]]);
    assert_eq!(
        clip_error(&with(&cut)),
        (0, clip::ParseError::SetProfileOnDeltaClockstamp)
    );
}

/// Section 6.1.2: the header's Set Time Signature uses the Delta
/// Clockstamp that precedes the DCTPQ or has a preceding one of 0 ticks, as the
/// Set Tempo does (section 6.1.1).
/// Spec: m2-116/6.1.2#2
#[test]
fn the_header_time_signature_is_at_delta_zero() {
    for (header, packet) in [
        (vec![delta_clockstamp(5), time_signature()], 2),
        (
            vec![
                delta_clockstamp(0),
                set_tempo(100.0),
                delta_clockstamp(5),
                time_signature(),
            ],
            4,
        ),
    ] {
        assert_eq!(
            clip_error(&with_header(&header)),
            (
                packet,
                clip::ParseError::MisplacedConfigurationHeaderSetTimeSignature
            ),
            "{header:?}"
        );
    }
}

/// Section 6.4: Property Data for PE Resources is not included in a Clip File.
/// Section 7.2: the sequence data holds any UMP message but Property
/// Exchange. Property Exchange is MIDI-CI
/// sub-ID#2 `0x30` to `0x3F` (M2-101 Table 5), so its neighbours are fine.
/// Spec: m2-116/6.4#1, m2-116/7.2#1
#[test]
fn property_exchange_is_refused_everywhere() {
    use tutti_ump::Form::{Complete, Start};
    for sub_id2 in [0x30, 0x34, 0x3F] {
        for status in [Complete, Start] {
            let pe = ci_status_packet(sub_id2, status);
            // In the sequence data...
            let in_sequence = [
                delta_clockstamp(0),
                dctpq(TPQ),
                delta_clockstamp(0),
                start(),
                delta_clockstamp(0),
                pe,
                delta_clockstamp(0),
                end(),
            ];
            assert_eq!(
                clip_error(&in_sequence),
                (4, clip::ParseError::PropertyExchange),
                "{sub_id2:#x}"
            );
            // ...and in the header.
            assert_eq!(
                clip_error(&with_header(&[delta_clockstamp(0), pe])),
                (2, clip::ParseError::PropertyExchange)
            );
            // The writer's gate refuses it too.
            assert_eq!(
                Clip::new(
                    DIVISION,
                    ConfigurationHeader::new(),
                    sequence(vec![(0, pe)])
                ),
                Err(clip::BuildError::Parse(clip::ParseError::PropertyExchange)),
                "{sub_id2:#x}"
            );
        }
    }
    // Profile Configuration (0x2F) and Process Inquiry (0x40) are not it.
    for sub_id2 in [0x22, 0x2F, 0x40] {
        let other = ci_status_packet(sub_id2, Complete);
        let parts = [
            delta_clockstamp(0),
            dctpq(TPQ),
            delta_clockstamp(0),
            start(),
            delta_clockstamp(0),
            other,
            delta_clockstamp(0),
            end(),
        ];
        assert!(read_clip(clip(&parts)).is_ok(), "{sub_id2:#x}");
    }
}

/// Section 6.1: the Delta Clockstamps up to and including the one for the
/// Start of Clip add up to the time allocated to the Clip Configuration
/// Header. The last
/// gap is kept, read and written.
#[test]
fn the_header_keeps_its_duration() {
    // A header message at 4, then 26 more ticks to Start of Clip: it ends at 30.
    let parts = [
        delta_clockstamp(0),
        dctpq(TPQ),
        delta_clockstamp(4),
        program_change(),
        delta_clockstamp(26),
        start(),
        delta_clockstamp(0),
        end(),
    ];
    let file = read_clip(clip(&parts)).unwrap();
    let header = file.configuration_header();
    assert_eq!(header.messages().len(), 1);
    assert_eq!(header.messages()[0].0, Tick::new(4));
    assert_eq!(header.start_of_clip(), Tick::new(30));
    // Written back with the same Delta Clockstamp before Start of Clip.
    let bytes = encoded_clip(&file);
    let written = packets_of(&bytes);
    let at = written.iter().position(|&u| u == start()).unwrap();
    assert_eq!(written[at - 1], delta_clockstamp(26));
    assert_eq!(read_clip(&bytes).unwrap(), file);
    // A header with no message has its duration too.
    let empty = [
        delta_clockstamp(0),
        dctpq(TPQ),
        delta_clockstamp(12),
        start(),
        delta_clockstamp(0),
        end(),
    ];
    let file = read_clip(clip(&empty)).unwrap();
    assert_eq!(file.configuration_header().start_of_clip(), Tick::new(12));
    assert_eq!(read_clip(encoded_clip(&file)).unwrap(), file);
    // None, as in `valid`, is zero.
    let file = read_clip(clip(&valid_clip_packets())).unwrap();
    assert_eq!(file.configuration_header().start_of_clip(), Tick::new(0));
}

fn text_packets(kind: flex::Status, text: &str) -> Vec<(Tick, Ump)> {
    use tutti_ump::unicode::BoundedText;

    use tutti_ump::flex::{
        Lyric, MetadataText, PerformanceText, Syllable, SyllableBody, SyllableEnd,
    };
    let (group, address) = (Group::MIN, flex::Address::Group);
    let lyric = |message: fn(Lyric) -> PerformanceText| {
        let syllable = Syllable {
            body: text.parse::<SyllableBody>().unwrap(),
            end: SyllableEnd::None,
        };
        message(Lyric::Syllable(syllable))
            .packets(group, address)
            .collect::<Vec<_>>()
    };
    let plain = |message: fn(BoundedText<0, { flex::TEXT_MAX_LEN }>) -> MetadataText| {
        let text = text
            .parse::<BoundedText<0, { flex::TEXT_MAX_LEN }>>()
            .unwrap();
        message(text).packets(group, address).collect::<Vec<_>>()
    };
    let umps = match kind {
        flex::Status::Performance(flex::PerformanceStatus::Lyrics) => {
            lyric(PerformanceText::Lyrics)
        }
        flex::Status::Performance(flex::PerformanceStatus::Ruby) => lyric(PerformanceText::Ruby),
        flex::Status::Metadata(flex::MetadataStatus::ComposerName) => {
            plain(MetadataText::ComposerName)
        }
        flex::Status::Metadata(flex::MetadataStatus::ArrangerName) => {
            plain(MetadataText::ArrangerName)
        }
        other => panic!("{other:?}"),
    };
    umps.into_iter().map(|ump| (Tick::new(10), ump)).collect()
}

/// M2-104 sections 7.5.10 and 7.5.12: in a Clip File all parts of a Lyric
/// Data Message are placed at the same time, sharing one Delta Clockstamp, and
/// M2-116 section 3.2.2: a Delta Clockstamp sets the time of the messages that
/// follow it until the next one. The parts of a Lyric or Ruby message are written behind one DCS;
/// the parts of any other message, and separate messages, keep their own.
/// Spec: m2-116/3.2.2#1, m2-104/7.5.10#5, m2-104/7.5.12#5
#[test]
fn the_parts_of_a_lyric_or_ruby_message_share_one_delta_clockstamp() {
    use tutti_ump::flex::{MetadataStatus, PerformanceStatus, Status};
    let (composer, lyrics, ruby) = (
        Status::Metadata(MetadataStatus::ComposerName),
        Status::Performance(PerformanceStatus::Lyrics),
        Status::Performance(PerformanceStatus::Ruby),
    );
    // 20 bytes: a Start and an End packet (12 bytes each).
    let syllable = "abcdefghijklmnopqrst";
    for (kind, shared) in [(lyrics, true), (ruby, true), (composer, false)] {
        let events = text_packets(kind, syllable);
        assert_eq!(events.len(), 2);
        let bytes = Clip::new(
            DIVISION,
            ConfigurationHeader::new(),
            events.iter().copied().collect::<clip::SequenceData>(),
        )
        .unwrap();
        let bytes = encoded_clip(&bytes);
        let written = packets_of(&bytes);
        let first = written.iter().position(|&u| u == events[0].1).unwrap();
        assert_eq!(
            is_dcs(written[first + 1]),
            !shared,
            "{kind:?}: a DCS between the parts"
        );
        assert!(
            is_dcs(written[first - 1]),
            "{kind:?}: a DCS before the first"
        );
        // Either way it reads back as the same events at the same ticks.
        let back = read_clip(&bytes).unwrap();
        assert_eq!(back.sequence_data().events(), events, "{kind:?}");
    }
    // Two separate Lyric messages at one tick are two messages: each its own DCS.
    let mut two = text_packets(lyrics, "one");
    two.extend(text_packets(lyrics, "two"));
    let bytes = Clip::new(
        DIVISION,
        ConfigurationHeader::new(),
        two.iter().copied().collect::<clip::SequenceData>(),
    )
    .unwrap();
    let bytes = encoded_clip(&bytes);
    let written = packets_of(&bytes);
    let first = written.iter().position(|&u| u == two[0].1).unwrap();
    assert!(is_dcs(written[first + 1]));
    assert_eq!(read_clip(&bytes).unwrap().sequence_data().events(), two);
}

/// A Set Profile On message is complete before the DCTPQ: a Start with no End,
/// then the DCS of the DCTPQ, is a Delta Clockstamp inside the message.
#[test]
fn an_unfinished_set_profile_on_is_refused() {
    let start_only = sysex7(tutti_ump::Form::Start, &[0x7E, 0x7F, 0x0D, 0x22, 1, 2]);
    let mut parts = vec![start_only];
    parts.extend(with_header(&[]));
    assert_eq!(
        clip_error(&parts),
        (0, clip::ParseError::SetProfileOnDeltaClockstamp)
    );
}

/// Section 7.3: nothing follows End of Clip, not even half a packet.
/// Spec: m2-116/7.3#2
#[test]
fn half_a_packet_after_end_of_clip_is_trailing_data() {
    let mut bytes = clip(&valid_clip_packets());
    // The first word of a 64-bit Note On.
    bytes.extend_from_slice(&clip_note_on(60, 1).words()[0].to_be_bytes());
    assert!(matches!(
        read_clip(&bytes),
        // The first word of the Note On, after the clip's words.
        Err(clip::ReadError::Parse {
            word,
            error: clip::ParseError::DataAfterEndOfClip,
        }) if word == (clip(&valid_clip_packets()).len() - 8) / 4
    ));
}

/// Every message of a written clip but a Set Profile On has a Delta Clockstamp
/// right before it (M2-116 sections 3.2.2, 6 and 7), Start of Clip and End of
/// Clip (M2-104 sections 7.1.10 and 7.1.11) among them, and the header ends at
/// the Delta Clockstamp of Start of Clip: the header messages are before it and
/// no sequence event is.
/// Spec: m2-116/6#2, m2-116/6#8, m2-116/6#9, m2-116/7#1, m2-116/7#2, m2-104/7.1.10#1, m2-104/7.1.11#1
#[test]
fn a_written_clip_stamps_every_message_and_ends_the_header_at_start_of_clip() {
    let sysex = sysex7(tutti_ump::Form::Complete, &[0x7D, 1, 2, 3]);
    let file = read_clip(clip(&with_header(&[
        delta_clockstamp(0),
        program_change(),
        delta_clockstamp(10),
        sysex,
    ])))
    .unwrap();
    let packets = packets_of(&encoded_clip(&file));
    let position = |want: Ump| packets.iter().position(|p| *p == want).unwrap();
    let (s, e) = (position(start()), position(end()));
    assert!(is_dcs(packets[s - 1]), "Start of Clip has a DCS before it");
    assert!(is_dcs(packets[e - 1]), "End of Clip has a DCS before it");
    assert_eq!(e, packets.len() - 1, "End of Clip is the last message");
    for (i, p) in packets.iter().enumerate().skip(1) {
        assert!(
            is_dcs(*p) || is_dcs(packets[i - 1]),
            "message {i} of {packets:08x?} has no DCS before it"
        );
    }
    let header = &packets[..s - 1];
    assert!(header.contains(&program_change()) && header.contains(&sysex));
    assert!(header.iter().all(|p| !is_note(p)));
    assert!(packets[s..].iter().any(is_note));
}

/// Whether a packet is a Note On or a Note Off, in either protocol.
fn is_note(packet: &Ump) -> bool {
    matches!(
        packet.decode(),
        Ok(Message::Midi1ChannelVoice(
            _,
            tutti_midi1::channel_voice::Message::NoteOn { .. }
                | tutti_midi1::channel_voice::Message::NoteOff { .. }
        ) | Message::Midi2ChannelVoice(
            _,
            midi2::ChannelVoice::NoteOn { .. } | midi2::ChannelVoice::NoteOff { .. }
        ))
    )
}

/// Events that follow one Delta Clockstamp are at one tick and keep the order
/// they were stored in, which the file written back keeps too.
/// Spec: m2-116/3.2.2#2, m2-116/3.2.2#3, m2-104/7.2.3.2#1, m2-104/7.2.3.2#2
#[test]
fn simultaneous_events_share_a_delta_clockstamp_in_presentation_order() {
    let at_zero = [
        clip_note_on(60, 1),
        clip_note_on(64, 2),
        clip_note_off(60),
        clip_note_on(67, 3),
    ];
    let mut parts = vec![
        delta_clockstamp(0),
        dctpq(TPQ),
        delta_clockstamp(0),
        start(),
        delta_clockstamp(0),
    ];
    parts.extend(at_zero);
    parts.extend([
        delta_clockstamp(u32::from(TPQ)),
        clip_note_off(64),
        delta_clockstamp(0),
        end(),
    ]);
    let file = read_clip(clip(&parts)).unwrap();
    let events = &file.sequence_data().events();
    assert_eq!(events.len(), 5);
    let ticks: Vec<Tick> = events.iter().map(|e| e.0).collect();
    assert_eq!(
        ticks,
        [
            Tick::new(0),
            Tick::new(0),
            Tick::new(0),
            Tick::new(0),
            Tick::new(96)
        ]
    );
    for (event, want) in events.iter().zip(at_zero) {
        assert_eq!(event.1, want);
    }
    let back = read_clip(encoded_clip(&file)).unwrap();
    assert_eq!(back.sequence_data().events(), *events);
}

/// M2-104 section 7.5.2: within a Group, between the Start and the End of a
/// Flex Data message a sender puts only Continue packets of that message and
/// System Real Time messages, so a clip with anything else of that Group
/// there, a Continue or End with no Start, or a message with no End, is
/// refused when it is built, at the tick of the offending message; a message
/// of another Group, and a System Real Time message of any, is no
/// interruption.
/// Spec: m2-104/7.5.2#2, m2-104/7.5.2#3
#[test]
fn a_flex_message_is_not_interrupted_in_a_clip() {
    use tutti_midi1::system::{self, Common, RealTime};
    use tutti_ump::flex::{MetadataStatus, Status};
    let (arranger, composer) = (
        Status::Metadata(MetadataStatus::ArrangerName),
        Status::Metadata(MetadataStatus::ComposerName),
    );
    // 25 bytes: a Start, a Continue and an End, at ticks 10, 20 and 30.
    let text = "0123456789ab0123456789abX";
    let at_tick = |tick: u64, (_, event): (Tick, Ump)| (Tick::new(tick), event);
    let parts = |kind| -> Vec<(Tick, Ump)> {
        text_packets(kind, text)
            .into_iter()
            .zip([10, 20, 30])
            .map(|(e, tick)| at_tick(tick, e))
            .collect()
    };
    let build = |events: Vec<(Tick, Ump)>| {
        Clip::new(
            DIVISION,
            ConfigurationHeader::new(),
            events
                .into_iter()
                .collect::<clip::SequenceData>()
                .end_of_clip_at_least(Tick::new(100)),
        )
    };
    let interrupted = |events| match build(events) {
        Err(clip::BuildError::TextInterrupted {
            part: clip::Part::SequenceData,
            tick: at,
        }) => Some(at),
        Ok(_) => None,
        Err(other) => panic!("{other:?}"),
    };
    let composer = parts(composer);
    let note = (Tick::new(15), clip_note_on(60, 1));
    let real_time = |system, tick| {
        (
            Tick::new(tick),
            Ump::from(Message::System(Group::MIN, system)),
        )
    };
    let with = |extra: (Tick, Ump)| {
        let mut events = composer.clone();
        events.insert(1, extra);
        events
    };

    assert_eq!(interrupted(composer.clone()), None);
    // A note of the Group, between Start and Continue or Continue and End.
    assert_eq!(interrupted(with(note)), Some(Tick::new(15)));
    let mut between_continue_and_end = composer.clone();
    between_continue_and_end.insert(2, (Tick::new(25), note.1));
    assert_eq!(interrupted(between_continue_and_end), Some(Tick::new(25)));
    // Every System Real Time message is allowed, of any Group.
    for system in [
        system::Message::RealTime(RealTime::TimingClock),
        system::Message::RealTime(RealTime::Start),
        system::Message::RealTime(RealTime::Continue),
        system::Message::RealTime(RealTime::Stop),
        system::Message::RealTime(RealTime::ActiveSensing),
        system::Message::RealTime(RealTime::Reset),
    ] {
        assert_eq!(interrupted(with(real_time(system, 15))), None, "{system:?}");
    }
    let mut other_group_clock = real_time(system::Message::RealTime(RealTime::TimingClock), 15);
    other_group_clock.1 = Message::System(
        Group::new(9).unwrap(),
        system::Message::RealTime(RealTime::TimingClock),
    )
    .into();
    assert_eq!(interrupted(with(other_group_clock)), None);
    // A System Common message is not real time.
    assert_eq!(
        interrupted(with(real_time(
            system::Message::Common(Common::TuneRequest),
            15
        ))),
        Some(Tick::new(15))
    );
    // A note of another Group, and a message of another Group, are not in
    // the way.
    let mut other_note = note;
    other_note.1 = Message::Midi1ChannelVoice(
        Address {
            group: Group::new(4).unwrap(),
            channel: MidiChannel::new(0).unwrap(),
        },
        tutti_midi1::channel_voice::Message::NoteOn {
            note: NoteNumber::new(60).unwrap(),
            velocity: U7::new(1).unwrap(),
        },
    )
    .into();
    assert_eq!(interrupted(with(other_note)), None);
    let mut elsewhere = with(note);
    elsewhere[1].1 = Message::FlexData(
        Group::new(1).unwrap(),
        Data::from(flex::Packet {
            address: flex::Address::Group,
            status: arranger,
            form: tutti_ump::Form::Complete,
            bytes: *b"other group!",
        }),
    )
    .into();
    assert_eq!(interrupted(elsewhere), None);
    // A Complete message of the Group, or a Start of another text, interrupts.
    let mut complete = with((Tick::new(15), composer[2].1));
    complete[1].1 = Message::FlexData(
        Group::MIN,
        Data::from(flex::Packet {
            address: flex::Address::Group,
            status: arranger,
            form: tutti_ump::Form::Complete,
            bytes: *b"interrupting",
        }),
    )
    .into();
    assert_eq!(interrupted(complete), Some(Tick::new(15)));
    // A message that never ends is reported at the last event; a Continue or
    // End with no Start, or of another text, at its own tick.
    assert_eq!(interrupted(composer[..2].to_vec()), Some(Tick::new(20)));
    assert_eq!(interrupted(composer[1..].to_vec()), Some(Tick::new(20)));
    assert_eq!(interrupted(composer[2..].to_vec()), Some(Tick::new(30)));
    let mut other_kind = composer.clone();
    other_kind[1] = at_tick(20, parts(arranger).remove(1));
    assert_eq!(interrupted(other_kind), Some(Tick::new(20)));
}
