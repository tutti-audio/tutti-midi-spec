use super::*;
use tutti_ump::flex;
use tutti_ump::midi2;

/// The header of a clip made of `leading`, the DCTPQ and nothing else, read.
fn read_with_leading(leading: &[Ump]) -> Result<Clip, clip::ReadError> {
    let mut parts = leading.to_vec();
    parts.extend(with_header(&[]));
    read_clip(clip(&parts))
}

/// Section 6.2: the header's Set Profile On names the Profile the sequence
/// data is meant for; a file read gives it typed, in order, with the address it
/// is for.
/// Spec: m2-116/6.2#2
#[test]
fn the_headers_profile_is_read_typed() {
    let file = read_with_leading(&concat(&[
        &set_profile_on(),
        &profile_payload(0x02, 2, MPE, &[0x0F, 0x00]),
        &profile_payload(0x7F, 1, GM2, &[]),
    ]))
    .unwrap();
    assert_eq!(
        file.configuration_header().profiles().collect::<Vec<_>>(),
        vec![
            SetProfileOn {
                destination: ci_profile::Destination::Group,
                profile: gm2_function_block_profile()
            },
            SetProfileOn {
                destination: ci_profile::Destination::Channel {
                    channel: MidiChannel::new(2).unwrap(),
                    channels: ci_profile::NumberOfChannels::new(15).unwrap()
                },
                profile: mpe_profile()
            },
            SetProfileOn {
                destination: ci_profile::Destination::FunctionBlock,
                profile: gm2_function_block_profile()
            },
        ]
    );
    // The write keeps them.
    let back = read_clip(encoded_clip(&file)).unwrap();
    assert_eq!(
        back.configuration_header().profiles().collect::<Vec<_>>(),
        file.configuration_header().profiles().collect::<Vec<_>>()
    );
}

/// A header whose Set Profile On is Message Format Version 1, which has no
/// Number of Channels field, loads and asks for 0 Channels.
/// Spec: m2-116/6.2#2
#[test]
fn a_version_1_set_profile_on_loads_with_no_channels() {
    let file = read_with_leading(&profile_payload(0x03, 1, MPE, &[])).unwrap();
    assert_eq!(
        file.configuration_header().profiles().collect::<Vec<_>>(),
        vec![SetProfileOn {
            destination: ci_profile::Destination::Channel {
                channel: MidiChannel::new(3).unwrap(),
                channels: ci_profile::NumberOfChannels::new(0).unwrap()
            },
            profile: mpe_profile()
        }]
    );
}

/// A header with no Set Profile On has no Profile.
/// Spec: m2-116/6.2#2
#[test]
fn a_header_without_a_set_profile_on_has_no_profile() {
    let file = read_with_leading(&[]).unwrap();
    assert!(file.configuration_header().profiles().next().is_none());
}

/// A Set Profile On that is not one is refused when the file is read, and the
/// refusal is the codec's own error: here a Group address asking for Channels.
/// Spec: m2-116/6.2#2
#[test]
fn a_malformed_set_profile_on_is_refused_by_its_fault() {
    let bad = profile_payload(0x7E, 2, MPE, &[3, 0]);
    assert!(matches!(
        read_with_leading(&bad),
        Err(clip::ReadError::Build(clip::BuildError::Parse(
            clip::ParseError::SetProfileOn(clip_file::Error::ChannelsForBlock(3))
        )))
    ));
}

/// Section 6.2: data meant for a Profile is tagged with a Set Profile On, with
/// that Profile Id, at the beginning of the header, and section 6 puts it before
/// the DCTPQ with no Delta Clockstamp. The message is the Table 24 layout, which
/// the codec's tests pin; here it is the packets, before everything else in the
/// header.
/// Spec: m2-116/6.2#3, m2-116/6#3
#[test]
fn a_profile_is_written_at_the_start_of_the_header() {
    let on = SetProfileOn {
        destination: ci_profile::Destination::Group,
        profile: mpe_profile(),
    };
    let with_program =
        read_clip(clip(&with_header(&[delta_clockstamp(0), program_change()]))).unwrap();
    let header = with_program
        .configuration_header()
        .clone()
        .set_profile_on(on);
    assert_eq!(header.profiles().collect::<Vec<_>>(), vec![on]);
    assert_eq!(header.messages().len(), set_profile_on_for(MPE).len() + 1);
    let file = Clip::new(DIVISION, header, with_program.sequence_data().clone()).unwrap();
    let bytes = encoded_clip(&file);
    let want = clip(&concat(&[
        &set_profile_on_for(MPE),
        &[delta_clockstamp(0), dctpq(TPQ), delta_clockstamp(0)],
    ]));
    assert!(bytes.starts_with(&want));
    assert_eq!(read_clip(&bytes).unwrap(), file);
    // A second Profile goes after the first and before the other messages.
    let second = SetProfileOn {
        destination: ci_profile::Destination::FunctionBlock,
        profile: gm2_function_block_profile(),
    };
    let both = file.configuration_header().clone().set_profile_on(second);
    assert_eq!(both.profiles().collect::<Vec<_>>(), vec![on, second]);
    assert_eq!(both.messages().last().unwrap().1, program_change());
}

/// The events at tick 0 of a clip of `header_end`, as the file writes them.
fn written_after_start(events: Vec<Ump>, header_end: u32) -> (Vec<Ump>, Clip) {
    let mut parts = vec![
        delta_clockstamp(0),
        dctpq(TPQ),
        delta_clockstamp(header_end),
        start(),
    ];
    for event in events {
        parts.extend([delta_clockstamp(0), event]);
    }
    parts.extend([delta_clockstamp(0), end()]);
    let file = read_clip(clip(&parts)).unwrap();
    let packets = packets_of(&encoded_clip(&file));
    let s = packets.iter().position(|p| *p == start()).unwrap();
    (packets[s - 1..].to_vec(), file)
}

/// Sections 7.1.1 and 7.1.2: the first Set Tempo and the first Set Time
/// Signature follow Start of Clip at its tick, the first bar's, using the
/// Delta Clockstamp that precedes Start of Clip: a header that asks for 5
/// ticks has a Delta Clockstamp of 5 before Start of Clip and none between it,
/// the Set Tempo and the Set Time Signature, and the sequence still reads
/// them at tick 0, where the first bar starts. What follows has its own.
/// Spec: m2-116/7.1.1#2, m2-116/7.1.1#3, m2-116/7.1.2#2, m2-116/7.1#2, m2-116/3.2.2#1, m2-104/7.1.10#2
#[test]
fn the_first_tempo_and_signature_use_the_delta_clockstamp_before_start_of_clip() {
    let (packets, file) = written_after_start(
        vec![set_tempo(100.0), time_signature(), clip_note_on(60, 1)],
        5,
    );
    assert_eq!(
        packets[..6],
        [
            delta_clockstamp(5),
            start(),
            set_tempo(100.0),
            time_signature(),
            delta_clockstamp(0),
            clip_note_on(60, 1)
        ]
    );
    let events = &file.sequence_data().events();
    assert!(events.iter().all(|(tick, _)| *tick == Tick::new(0)));
    assert_eq!(file.configuration_header().start_of_clip(), Tick::new(5));
    assert_eq!(read_clip(encoded_clip(&file)).unwrap(), file);
}

/// With no Set Tempo the Set Time Signature is the one that follows Start of
/// Clip; one that is not first at tick 0 has its own Delta Clockstamp.
/// Spec: m2-116/7.1.2#2
#[test]
fn a_signature_with_no_tempo_before_it_uses_the_delta_clockstamp_before_start_of_clip() {
    let (packets, _) = written_after_start(vec![time_signature(), clip_note_on(60, 1)], 5);
    assert_eq!(
        packets[..4],
        [
            delta_clockstamp(5),
            start(),
            time_signature(),
            delta_clockstamp(0)
        ]
    );
    let (packets, _) = written_after_start(vec![clip_note_on(60, 1), set_tempo(100.0)], 5);
    assert_eq!(
        packets[..6],
        [
            delta_clockstamp(5),
            start(),
            delta_clockstamp(0),
            clip_note_on(60, 1),
            delta_clockstamp(0),
            set_tempo(100.0)
        ]
    );
}

/// A file whose first Set Tempo has a Delta Clockstamp of 0 of its own, where
/// this crate used to write one, still reads: the tempo is at tick 0, and the
/// header gap is the one before Start of Clip.
/// Spec: m2-116/7.1.1#2
#[test]
fn a_set_tempo_with_its_own_zero_delta_clockstamp_reads_at_tick_zero() {
    let parts = [
        delta_clockstamp(0),
        dctpq(TPQ),
        delta_clockstamp(5),
        start(),
        delta_clockstamp(0),
        set_tempo(100.0),
        delta_clockstamp(0),
        clip_note_on(60, 1),
        delta_clockstamp(0),
        end(),
    ];
    let file = read_clip(clip(&parts)).unwrap();
    let ticks: Vec<_> = file.sequence_data().events().iter().map(|e| e.0).collect();
    assert_eq!(ticks, [Tick::new(0), Tick::new(0)]);
    assert_eq!(file.configuration_header().start_of_clip(), Tick::new(5));
}

/// A packet no definition covers has no message to play: the timeline lists it
/// apart from the packets, and drops nothing.
/// Spec: m2-116/7#3
#[test]
fn a_packet_no_definition_covers_is_listed_not_played() {
    // Message type 0x6 is reserved: nothing decodes it.
    let reserved = Ump::masked([0x6001_2345, 0, 0, 0]);
    let known: Ump = Message::Midi2ChannelVoice(
        MidiChannel::MIN.into(),
        midi2::ChannelVoice::ChannelPressure(ControlValue::MIN),
    )
    .into();
    let clip = Clip::new(
        DIVISION,
        ConfigurationHeader::new(),
        clip::SequenceData::new()
            .push(Tick::new(0), reserved)
            .unwrap()
            .push(Tick::new(96), known)
            .unwrap(),
    )
    .unwrap();
    let timeline = read_clip(encoded_clip(&clip)).unwrap().timeline();
    assert_eq!(timeline.packets, [(Beat::new(1.0), known)]);
    assert_eq!(
        timeline.unknown,
        [(Beat::ZERO, reserved.decode().unwrap_err())]
    );
}

/// A Clip File's packets are the timeline as they are stored (a MIDI 2.0 note
/// stays MIDI 2.0), and its configuration header is not on it.
/// Spec: m2-116/6#3
#[test]
fn a_clip_files_timeline_is_its_packets_as_stored_without_the_header() {
    let note: Ump = Message::Midi2ChannelVoice(
        MidiChannel::MIN.into(),
        midi2::ChannelVoice::note_on(NoteNumber::new(60).unwrap(), Velocity::MAX),
    )
    .into();
    let header = ConfigurationHeader::new().set_profile_on(SetProfileOn {
        destination: ci_profile::Destination::Group,
        profile: mpe_profile(),
    });
    assert!(!header.messages().is_empty());
    let sequence = clip::SequenceData::new().push(Tick::new(48), note).unwrap();
    let file = Clip::new(DIVISION, header, sequence).unwrap();
    assert_eq!(file.timeline().packets, [(Beat::new(0.5), note)]);
}

/// A header message is used when the tempo map or the meter is built from it: a
/// Set Tempo with a tempo, and a Set Time Signature (kept, or refused and listed
/// by the clip). Any other message, and a Set Tempo of 0 (M2-104 section 7.5.3:
/// no tempo), configures the receiver, except the leading Set Profile On
/// messages, which are the header's profiles.
#[test]
fn a_headers_setup_messages_are_all_but_the_profiles_the_tempo_and_the_meter() {
    let zero_tempo: Ump =
        Message::FlexData(Group::MIN, Data::Setup(Setup::SetTempo(SetTempo::new(0)))).into();
    let metronome: Ump = Message::FlexData(
        Group::MIN,
        Data::Setup(Setup::SetMetronome(flex::SetMetronome {
            clocks_per_click: 24,
            accents: flex::BarAccents::Undivided(std::num::NonZeroU8::new(3).unwrap()),
            subdivision_clicks_1: 0,
            subdivision_clicks_2: 0,
        })),
    )
    .into();
    let messages = [
        set_tempo(100.0),
        zero_tempo,
        time_signature(),
        // A denominator field of 0 is refused by the meter.
        signature(3, 0),
        program_change(),
        metronome,
    ];
    let profile = SetProfileOn {
        destination: ci_profile::Destination::Group,
        profile: mpe_profile(),
    };
    let header = messages.into_iter().fold(
        ConfigurationHeader::new().set_profile_on(profile),
        |h, m| h.push(Tick::new(0), m).unwrap(),
    );
    // The Set Profile On packets lead; the six pushed messages follow them.
    assert_eq!(header.profiles().collect::<Vec<_>>(), [profile]);
    assert!(!header.set_profile_on_messages().is_empty());
    assert_eq!(
        header.set_profile_on_messages().len() + 6,
        header.messages().len()
    );
    assert_eq!(
        header.other_messages().collect::<Vec<_>>(),
        [
            (Tick::new(0), zero_tempo),
            (Tick::new(0), program_change()),
            (Tick::new(0), metronome)
        ]
    );
}
