//! `tutti_ump::byte_stream::Reader` on streams: hostile bytes under `assert_no_alloc`, a long
//! SysEx in flight, and generated streams (running status, real-time bytes
//! anywhere, SysEx of every length) read back to the messages that made them.
//!
//! The expected messages of the generated streams come from how the stream was
//! built, not from a second parser.

use assert_no_alloc::assert_no_alloc;
use tutti_ump::byte_stream::{Reader, parse_exact};
use tutti_ump::sysex7;

use proptest::prelude::*;
use tutti_midi_testing::fixed_seed;
use tutti_midi1::channel_voice::{self, NoteNumber};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::system::{self, Common, QuarterFrame, RealTime};
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_ump::Form;
use tutti_ump::{Address, Group, Message};

/// A sink that counts the messages and keeps none, so a read allocates nothing.
struct Count(u64);

#[test]
fn the_state_is_small() {
    assert!(
        size_of::<tutti_midi1::data_format::Parser>() <= 32,
        "{}",
        size_of::<tutti_midi1::data_format::Parser>()
    );
}

/// Every stream of three bytes (16.7 million), each from a fresh parser: no
/// panic and no allocation.
#[test]
fn every_three_byte_stream_is_survived() {
    let mut messages = Count(0);
    assert_no_alloc(|| {
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                for c in 0..=255u8 {
                    let mut parser = Reader::new(Group::MIN);
                    parser.push_all(&[a, b, c], |_| messages.0 += 1);
                }
            }
        }
    });
    assert!(messages.0 > 0);
}

/// 16 MiB of bytes shaped like MIDI (statuses and data in useful proportions): 16 cases of a
/// fixed seed, 1 MiB each, through one parser the way a transport delivers them, then the same
/// through `message` on every three-byte window.
mod shaped {
    use super::*;
    use proptest::test_runner::{RngAlgorithm, TestRng};

    /// A byte with MIDI's shape from two random bytes: `0xF0`, `0xF7`, real-time, system common,
    /// channel statuses and data, in the weights 1, 1, 1, 1, 2 and 4.
    fn shaped_byte(raw: [u8; 2]) -> u8 {
        let b = raw[1];
        match raw[0] % 10 {
            0 => 0xF0,
            1 => 0xF7,
            2 => 0xF8 | (b & 0x07),
            3 => 0xF1 + b % 6,
            4 | 5 => 0x80 + b % 0x70,
            _ => b & 0x7F,
        }
    }

    /// One MiB of shaped bytes from the case's `seed`.
    fn block(seed: [u8; 32]) -> Vec<u8> {
        let mut rng = TestRng::from_seed(RngAlgorithm::ChaCha, &seed);
        let mut raw = vec![0u8; 2 << 20];
        rng.fill_bytes(&mut raw);
        raw.as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| shaped_byte(pair))
            .collect()
    }

    proptest! {
        #![proptest_config(fixed_seed(0x1234_5678_9ABC_DEF1, 16))]

        #[test]
        fn shaped_random_bytes_are_survived(seed in any::<[u8; 32]>()) {
            let block = block(seed);
            let mut parser = Reader::new(Group::MIN);
            let mut messages = Count(0);
            assert_no_alloc(|| {
                parser.push_all(&block, |_| messages.0 += 1);
                parser.end_of_message();
                messages.0 += block
                    .windows(3)
                    .filter(|w| parse_exact(Group::MIN, w).is_some())
                    .count() as u64;
            });
            prop_assert!(messages.0 > 0);
        }
    }
}

/// The stray status and the truncated message that aborted an earlier
/// parser under `assert_no_alloc`.
#[test]
fn a_stray_status_and_a_truncated_message_allocate_nothing() {
    assert_no_alloc(|| {
        let mut parser = Reader::new(Group::MIN);
        let mut messages = Count(0);
        parser.push_all(&[0xF7, 1, 2], |_| messages.0 += 1);
        parser.push_all(&[0x90, 60], |_| messages.0 += 1);
        assert_eq!(messages.0, 0);
        assert!(parse_exact(Group::MIN, &[0xF7, 1, 2]).is_none());
        assert!(parse_exact(Group::MIN, &[0x90, 60]).is_none());
    });
}

/// A SysEx with no `0xF7` for a megabyte holds no more state, allocates
/// nothing, streams its packets out, and the next message is clean.
#[test]
fn a_sysex_that_never_ends_costs_no_memory_and_the_next_message_is_clean() {
    let mut parser = Reader::new(Group::MIN);
    let mut packets = 0u32;
    let mut out = Vec::with_capacity(4);
    assert_no_alloc(|| {
        parser.push(0xF0, |message| out.push(message));
        assert!(out.is_empty());
        for i in 0..(1 << 20) {
            parser.push((i % 128) as u8, |message| out.push(message));
            if let Some(Message::SysEx7(_, packet)) = out.pop() {
                assert_ne!(packet.form(), Form::End);
                assert_eq!(packet.bytes().len(), 6);
                packets += 1;
            }
        }
        // The Note On cuts the message: the kept bytes go out as its End, then the note.
        parser.push_all(&[0x90, 60, 100], |message| out.push(message));
        assert!(matches!(
            out[..],
            [Message::SysEx7(_, p), Message::Midi1ChannelVoice(..)] if p.form() == Form::End
        ));
        out.clear();
        parser.push_all(&[0xF0, 1, 0xF7], |message| out.push(message));
        assert!(matches!(
            out[..],
            [Message::SysEx7(_, p)] if p.form() == Form::Complete
        ));
    });
    assert_eq!(packets, ((1 << 20) - 1) / 6);
}

// ---- generated streams -------------------------------------------------------------

/// A byte of a stream, and the message that completes on it.
type Tagged = (u8, Option<Message>);

/// What a generated stream holds, in order.
#[derive(Clone, Debug)]
enum Part {
    /// A channel message, and whether it leaves its status out when the one before it has the
    /// same status.
    Voice(MidiChannel, channel_voice::Message, bool),
    Common(system::Message),
    SysEx(Vec<u8>),
}

fn u7() -> impl Strategy<Value = U7> {
    (0u8..128).prop_map(|b| U7::new(b).unwrap())
}

fn u14() -> impl Strategy<Value = U14> {
    (0u16..1 << 14).prop_map(|b| U14::new(b).unwrap())
}

fn voice() -> impl Strategy<Value = (MidiChannel, channel_voice::Message, bool)> {
    let note = (0u8..128).prop_map(|b| NoteNumber::new(b).unwrap());
    let controller = (0u8..128).prop_map(|b| ControllerNumber::new(b).unwrap());
    let voice = prop_oneof![
        (note.clone(), u7())
            .prop_map(|(note, velocity)| channel_voice::Message::NoteOff { note, velocity }),
        (note.clone(), u7())
            .prop_map(|(note, velocity)| channel_voice::Message::NoteOn { note, velocity }),
        (note, u7()).prop_map(
            |(note, pressure)| channel_voice::Message::PolyphonicKeyPressure { note, pressure }
        ),
        (controller, u7()).prop_map(
            |(controller, value)| channel_voice::Message::ControlChange { controller, value }
        ),
        u7().prop_map(channel_voice::Message::ProgramChange),
        u7().prop_map(channel_voice::Message::ChannelPressure),
        u14().prop_map(channel_voice::Message::PitchBend),
    ];
    (
        (0u8..16).prop_map(|c| MidiChannel::new(c).unwrap()),
        voice,
        any::<bool>(),
    )
}

fn part() -> impl Strategy<Value = Part> {
    prop_oneof![
        3 => voice().prop_map(|(channel, voice, repeat)| Part::Voice(channel, voice, repeat)),
        1 => prop_oneof![
            u7().prop_map(|d| system::Message::Common(Common::QuarterFrame(QuarterFrame::from_data(d)))),
            u14().prop_map(|p| system::Message::Common(Common::SongPositionPointer(p))),
            u7().prop_map(|s| system::Message::Common(Common::SongSelect(s))),
        ]
        .prop_map(Part::Common),
        1 => prop::collection::vec(0u8..128, 0..=40).prop_map(Part::SysEx),
    ]
}

/// The bytes of `parts`, each tagged with the message that completes on it; a channel message
/// leaves its status out when it asks to and the message before it had the same one.
fn stream_of(parts: &[Part]) -> Vec<Tagged> {
    let mut out = Vec::new();
    let mut running = None;
    for part in parts {
        match part {
            Part::Voice(channel, voice, repeat) => {
                let address = Address {
                    group: Group::MIN,
                    channel: *channel,
                };
                let wire = voice.to_bytes(*channel);
                let wire = wire.as_slice();
                let data = if *repeat && running == Some(wire[0]) {
                    &wire[1..]
                } else {
                    wire
                };
                running = Some(wire[0]);
                push_tagged(&mut out, data, Message::Midi1ChannelVoice(address, *voice));
            }
            Part::Common(system) => {
                running = None;
                push_tagged(
                    &mut out,
                    system.to_bytes().as_slice(),
                    Message::System(Group::MIN, *system),
                );
            }
            Part::SysEx(payload) => {
                running = None;
                sysex_message(payload, &mut out);
            }
        }
    }
    out
}

fn push_tagged(out: &mut Vec<Tagged>, bytes: &[u8], message: Message) {
    let (last, rest) = bytes.split_last().unwrap();
    out.extend(rest.iter().map(|&b| (b, None)));
    out.push((*last, Some(message)));
}

/// `0xF0`, the payload, `0xF7`; each packet is tagged on the byte that pushes it out: a seventh
/// byte pushes the `Start`, then one more every six.
fn sysex_message(payload: &[u8], out: &mut Vec<Tagged>) {
    let packet = |status, bytes: &[u8]| {
        Message::SysEx7(Group::MIN, sysex7::Packet::new(status, bytes).unwrap())
    };
    out.push((0xF0, None));
    let mut sent = 0;
    for (i, &byte) in payload.iter().enumerate() {
        let tag = (i > 0 && i % 6 == 0).then(|| {
            let status = if sent == 0 {
                Form::Start
            } else {
                Form::Continue
            };
            sent += 1;
            packet(status, &payload[i - 6..i])
        });
        out.push((byte, tag));
    }
    let (status, tail) = match sent {
        0 => (Form::Complete, payload),
        _ => (Form::End, &payload[6 * sent..]),
    };
    out.push((0xF7, Some(packet(status, tail))));
}

/// Real-time bytes dropped before the byte at each index, as `inserts` says (indices into the six
/// real-time statuses), each coming out where it stands. A System Reset clears running status
/// (M1 p.33), so no channel or System Common message completes after one until the next status
/// byte; a SysEx goes on.
fn with_real_time(inserts: &[Vec<usize>], stream: Vec<Tagged>) -> Vec<Tagged> {
    const REAL_TIME: [(u8, system::Message); 6] = [
        (0xF8, system::Message::RealTime(RealTime::TimingClock)),
        (0xFA, system::Message::RealTime(RealTime::Start)),
        (0xFB, system::Message::RealTime(RealTime::Continue)),
        (0xFC, system::Message::RealTime(RealTime::Stop)),
        (0xFE, system::Message::RealTime(RealTime::ActiveSensing)),
        (0xFF, system::Message::RealTime(RealTime::Reset)),
    ];
    let mut out = Vec::new();
    let (mut in_sysex, mut cleared) = (false, false);
    for (i, (byte, message)) in stream.into_iter().enumerate() {
        for &which in inserts.get(i).into_iter().flatten() {
            let (real_time, system) = REAL_TIME[which];
            cleared |= real_time == 0xFF && !in_sysex;
            out.push((real_time, Some(Message::System(Group::MIN, system))));
        }
        if byte >= 0x80 {
            in_sysex = byte == 0xF0;
            cleared = false;
        }
        out.push((byte, message.filter(|_| !cleared)));
    }
    out
}

proptest! {
    #![proptest_config(fixed_seed(0x2545_F491_4F6C_DD1D, 4000))]

    /// Streams of channel messages with and without running status, system common messages,
    /// SysEx of every length from 0 to 40, and real-time bytes anywhere (inside a message's data
    /// and inside a SysEx) read back as exactly the messages that made them, in order. A SysEx
    /// of 6 bytes or fewer is one `Complete`; longer, a `Start`, `Continue`s of six and an `End`.
    /// The same stream cut into pieces reads the same.
    /// Spec: m2-104/3.2#1
    #[test]
    fn generated_streams_read_back_to_their_messages(
        parts in prop::collection::vec(part(), 1..=8),
        inserts in prop::collection::vec(prop::collection::vec(0usize..6, 0..=2), 0..64),
        cuts in prop::collection::vec(1usize..=16, 1..32),
    ) {
        let stream = with_real_time(&inserts, stream_of(&parts));
        let bytes: Vec<u8> = stream.iter().map(|&(b, _)| b).collect();
        let want: Vec<Message> = stream.iter().filter_map(|&(_, m)| m).collect();

        let mut got: Vec<Message> = Vec::new();
        Reader::new(Group::MIN).push_all(&bytes, |message| got.push(message));
        prop_assert_eq!(&got, &want, "{:02X?}", bytes);

        let mut parser = Reader::new(Group::MIN);
        let mut pieces = Vec::new();
        let mut rest = &bytes[..];
        for cut in cuts.iter().cycle() {
            if rest.is_empty() {
                break;
            }
            let (head, tail) = rest.split_at((*cut).min(rest.len()));
            parser.push_all(head, |message| pieces.push(message));
            rest = tail;
        }
        prop_assert_eq!(&pieces, &want, "{:02X?}", bytes);
    }
}

/// `tutti_midi1::channel_voice::Message::data_len` is the MIDI 1.0 table: Program Change and Channel
/// Pressure take one data byte, the other channel voice statuses two, and
/// nothing else has a count.
#[test]
fn a_channel_status_says_how_many_data_bytes_follow() {
    for status in 0..=255u8 {
        let expected = match status {
            0x80..=0xBF | 0xE0..=0xEF => Some(2),
            0xC0..=0xDF => Some(1),
            _ => None,
        };
        assert_eq!(
            tutti_midi1::channel_voice::Message::data_len(status),
            expected,
            "status {status:#04x}"
        );
    }
}
