//! The MIDI 1.0 data format against the specification's tables: the bytes of every message, the reader
//! of a byte stream with its running status, and the bytes of a System Exclusive message.

use tutti_midi1::data_format::{Bytes, Parser, parse_exact};
use tutti_midi1::sysex::Byte;
use tutti_midi1::system::{self, Common, QuarterFrame, RealTime};
use tutti_midi1::{Message, MidiChannel, U7, U14};
use tutti_midi1::{
    channel_voice::{self, NoteNumber},
    control_change::ControllerNumber,
};

fn parse(bytes: &[u8]) -> Vec<Message> {
    Parser::new().push_all(bytes).collect()
}

fn note_on(ch: u8, note: u8, velocity: u8) -> Message {
    Message::ChannelVoice(
        MidiChannel::new(ch).unwrap(),
        channel_voice::Message::note_on(NoteNumber::new(note).unwrap(), U7::new(velocity).unwrap()),
    )
}

/// The bytes of a whole System Exclusive message, as the reader yields them.
fn sysex(data: &[u8]) -> Vec<Message> {
    let mut out = vec![Message::SysEx(Byte::Start)];
    out.extend(
        data.iter()
            .map(|&b| Message::SysEx(Byte::Data(U7::new(b).unwrap()))),
    );
    out.push(Message::SysEx(Byte::End));
    out
}

fn data(b: u8) -> Message {
    Message::SysEx(Byte::Data(U7::new(b).unwrap()))
}

fn system(s: system::Message) -> Message {
    Message::System(s)
}

/// Each message with the bytes MIDI 1.0 (detailed specification, tables of
/// messages) gives it, written out by hand: the status nibble, the channel in
/// the low nibble, and the 14-bit values least significant byte first. The
/// encoder and the parser are both bound to this one table.
/// Spec: m1/p.4#2, m1/p.6#5, m1/p.10#7, m1/p.11#2, m1/p.18#2, m1/p.19#3, m1/p.t1#1, m1/p.t2#1,
/// m1/p.27#1, m1/p.30#1
#[test]
fn the_wire_bytes_are_the_spec_tables() {
    let control_change = |c, v| channel_voice::Message::ControlChange {
        controller: ControllerNumber::new(c).unwrap(),
        value: U7::new(v).unwrap(),
    };
    let note = |n| NoteNumber::new(n).unwrap();
    let voices: [(&[u8], u8, channel_voice::Message); 7] = [
        (
            &[0x83, 0x3C, 0x40],
            3,
            channel_voice::Message::NoteOff {
                note: note(60),
                velocity: U7::new(0x40).unwrap(),
            },
        ),
        (
            &[0x92, 0x3C, 0x64],
            2,
            channel_voice::Message::NoteOn {
                note: note(60),
                velocity: U7::new(100).unwrap(),
            },
        ),
        (
            &[0xA4, 0x30, 0x20],
            4,
            channel_voice::Message::PolyphonicKeyPressure {
                note: note(0x30),
                pressure: U7::new(0x20).unwrap(),
            },
        ),
        (&[0xB1, 0x07, 0x7F], 1, control_change(7, 0x7F)),
        (
            &[0xC5, 0x0A],
            5,
            channel_voice::Message::ProgramChange(U7::new(10).unwrap()),
        ),
        (
            &[0xDF, 0x40],
            15,
            channel_voice::Message::ChannelPressure(U7::new(0x40).unwrap()),
        ),
        // 0x2000 is the centre; the data bytes are 0x00 (low 7) and 0x40 (high 7).
        (
            &[0xE0, 0x00, 0x40],
            0,
            channel_voice::Message::PitchBend(U14::new(0x2000).unwrap()),
        ),
    ];
    for (wire, channel, voice) in voices {
        let channel = MidiChannel::new(channel).unwrap();
        assert_eq!(voice.to_bytes(channel).as_slice(), wire, "{voice:?}");
        let message = Message::ChannelVoice(channel, voice);
        assert_eq!(parse(wire), [message], "{wire:02X?}");
    }

    let systems: [(&[u8], system::Message); 10] = [
        (
            &[0xF1, 0x35],
            system::Message::Common(Common::QuarterFrame(QuarterFrame::from_data(
                U7::new(0x35).unwrap(),
            ))),
        ),
        // Song position 0x0101 = 257: low 7 bits 0x01, high 7 bits 0x02.
        (
            &[0xF2, 0x01, 0x02],
            system::Message::Common(Common::SongPositionPointer(U14::new(0x101).unwrap())),
        ),
        (
            &[0xF3, 0x03],
            system::Message::Common(Common::SongSelect(U7::new(3).unwrap())),
        ),
        (&[0xF6], system::Message::Common(Common::TuneRequest)),
        (&[0xF8], system::Message::RealTime(RealTime::TimingClock)),
        (&[0xFA], system::Message::RealTime(RealTime::Start)),
        (&[0xFB], system::Message::RealTime(RealTime::Continue)),
        (&[0xFC], system::Message::RealTime(RealTime::Stop)),
        (&[0xFE], system::Message::RealTime(RealTime::ActiveSensing)),
        (&[0xFF], system::Message::RealTime(RealTime::Reset)),
    ];
    for (wire, s) in systems {
        assert_eq!(s.to_bytes().as_slice(), wire, "{s:?}");
        assert_eq!(parse(wire), [system(s)], "{wire:02X?}");
    }
}

#[test]
fn padded_bytes_are_zero_after_the_message() {
    let program = channel_voice::Message::ProgramChange(U7::new(9).unwrap())
        .to_bytes(MidiChannel::new(2).unwrap());
    assert_eq!(
        (program.padded(), program.as_slice().len()),
        ([0xC2, 9, 0], 2)
    );
    let clock = system::Message::RealTime(RealTime::TimingClock).to_bytes();
    assert_eq!((clock.padded(), clock.as_slice().len()), ([0xF8, 0, 0], 1));
}

#[test]
fn a_u14_splits_into_msb_and_lsb() {
    let v = U14::new(0x2A55).unwrap();
    assert_eq!((v.msb().get(), v.lsb().get()), (0x54, 0x55));
    assert_eq!((U14::MAX.msb().get(), U14::MAX.lsb().get()), (0x7F, 0x7F));
}

/// `from_msb_lsb` is the inverse of `msb` and `lsb` for every 14-bit value.
#[test]
fn u14_from_msb_lsb_inverts_msb_and_lsb() {
    for raw in 0..=U14::MAX.get() {
        let v = U14::new(raw).unwrap();
        assert_eq!(U14::from_msb_lsb(v.msb(), v.lsb()), v);
    }
    assert_eq!(
        U14::from_msb_lsb(U7::new(1).unwrap(), U7::new(2).unwrap()).get(),
        0x82
    );
}

/// Spec: m1/p.5#11, m1/p.5#12
#[test]
fn running_status_repeats_the_status() {
    assert_eq!(
        parse(&[0x93, 60, 100, 61, 90, 62, 80]),
        [note_on(3, 60, 100), note_on(3, 61, 90), note_on(3, 62, 80)]
    );
}

/// Spec: m1/p.5#1, m1/p.5#14, m1/p.5#2
#[test]
fn real_time_bytes_sit_inside_a_message_and_leave_running_status() {
    let clock = system(system::Message::RealTime(RealTime::TimingClock));
    assert_eq!(
        parse(&[0x90, 60, 0xF8, 100, 61, 0xF8, 90]),
        [clock, note_on(0, 60, 100), clock, note_on(0, 61, 90)]
    );
}

/// Spec: m1/p.5#13
#[test]
fn system_common_cancels_running_status() {
    assert_eq!(
        parse(&[0x90, 60, 100, 0xF6, 61, 90]),
        [
            note_on(0, 60, 100),
            system(system::Message::Common(Common::TuneRequest))
        ]
    );
    assert_eq!(
        parse(&[0x90, 60, 100, 0xF1, 5, 61, 90]),
        [
            note_on(0, 60, 100),
            system(system::Message::Common(Common::QuarterFrame(
                QuarterFrame::from_data(U7::new(5).unwrap())
            )))
        ]
    );
}

/// A system common message completes once and does not repeat on more data.
#[test]
fn a_system_common_message_is_not_running_status() {
    assert_eq!(
        parse(&[0xF3, 1, 2, 3]),
        [system(system::Message::Common(Common::SongSelect(
            U7::new(1).unwrap()
        )))]
    );
}

#[test]
fn a_lone_eox_produces_nothing_and_cancels_running_status() {
    assert_eq!(parse(&[0x90, 60, 100, 0xF7, 61, 90]), [note_on(0, 60, 100)]);
}

/// Spec: m1/p.6#3, m1/p.6#7
#[test]
fn stray_data_and_undefined_statuses_produce_nothing() {
    assert!(parse(&[1, 2, 3, 0xF4, 4, 0xF5, 0xF9, 0xFD, 5]).is_empty());
    assert!(parse(&[0xF7]).is_empty());
    // Data bytes with no SysEx in flight are not payload, and a late `0xF7`
    // after a note ends nothing.
    assert_eq!(parse(&[0x90, 0x3C, 0x40, 0xF7]), [note_on(0, 0x3C, 0x40)]);
    assert!(parse(&[0xF7, 0x12, 0x34]).is_empty());
}

/// A status byte inside a message drops it and starts the next.
/// Spec: m1/p.5#10
#[test]
fn a_status_byte_cuts_a_message_unfinished() {
    assert_eq!(parse(&[0x90, 60, 0x91, 61, 90]), [note_on(1, 61, 90)]);
}

/// A Note On at velocity 0 is a Note On here.
#[test]
fn note_on_with_velocity_zero_stays_a_note_on() {
    assert_eq!(parse(&[0x90, 60, 0]), [note_on(0, 60, 0)]);
}

/// A message is `Start`, a `Data` per byte and `End`, of any length: the reader keeps no sequence.
/// Spec: m1/p.5#6
#[test]
fn sysex_comes_out_a_byte_at_a_time() {
    let message = |n: u8| {
        let mut v = vec![0xF0];
        v.extend(1..=n);
        v.push(0xF7);
        v
    };
    for n in [0u8, 1, 6, 7, 13, 100] {
        let data: Vec<u8> = (1..=n).collect();
        assert_eq!(parse(&message(n)), sysex(&data));
    }
}

/// Real-time bytes in a SysEx come out and the message goes on; an undefined
/// one is dropped and is not payload.
/// Spec: m1/p.5#4
#[test]
fn real_time_inside_sysex_does_not_cut_it() {
    let mut want = vec![
        Message::SysEx(Byte::Start),
        data(1),
        system(system::Message::RealTime(RealTime::TimingClock)),
    ];
    want.extend([data(2), Message::SysEx(Byte::End)]);
    assert_eq!(parse(&[0xF0, 1, 0xF8, 2, 0xF7]), want);
    assert_eq!(parse(&[0xF0, 1, 0xF9, 0xFD, 2, 0xF7]), sysex(&[1, 2]));
}

/// A SysEx in flight survives the parser being fed in pieces, down to a byte
/// at a time, and two messages in one piece both come out.
/// Spec: m1/p.6#6
#[test]
fn a_sysex_carries_across_calls_and_two_share_a_call() {
    let mut p = Parser::new();
    let mut out: Vec<Message> = p.push_all(&[0xF0, 1, 2]).collect();
    out.extend(p.push_all(&[3, 0xF7, 0x90, 60]));
    out.extend(p.push_all(&[100]));
    let mut want = sysex(&[1, 2, 3]);
    want.push(note_on(0, 60, 100));
    assert_eq!(out, want);
    // A real-time byte that is a call of its own does not end the message.
    let mut p = Parser::new();
    let mut out: Vec<Message> = p.push_all(&[0xF0, 1]).collect();
    out.extend(p.push_all(&[0xFA]));
    out.extend(p.push_all(&[2, 0xF7]));
    assert_eq!(
        out,
        [
            Message::SysEx(Byte::Start),
            data(1),
            system(system::Message::RealTime(RealTime::Start)),
            data(2),
            Message::SysEx(Byte::End)
        ]
    );
    let mut two = sysex(&[1, 2]);
    two.extend(sysex(&[3, 4]));
    assert_eq!(parse(&[0xF0, 1, 2, 0xF7, 0xF0, 3, 4, 0xF7]), two);
}

/// `end_of_message` ends a short message and running status, not a SysEx.
/// Spec: m1/p.5#13
#[test]
fn end_of_message_keeps_a_sysex_open() {
    let mut p = Parser::new();
    let mut out: Vec<Message> = p.push_all(&[0x90, 60, 0xF0, 1]).collect();
    p.end_of_message();
    out.extend(p.push_all(&[2, 0xF7, 61, 90]));
    assert_eq!(out, sysex(&[1, 2]));

    let mut p = Parser::new();
    let mut out: Vec<Message> = p.push_all(&[0x90, 60, 100]).collect();
    p.end_of_message();
    out.extend(p.push_all(&[61, 90]));
    assert_eq!(
        out,
        [note_on(0, 60, 100)],
        "running status ends at the delimiter"
    );
}

/// A new `0xF0` while one is open is another `Start`: the consumer drops what it kept.
#[test]
fn a_second_f0_is_another_start() {
    let mut want = vec![Message::SysEx(Byte::Start), data(1), data(2)];
    want.extend(sysex(&[3]));
    assert_eq!(parse(&[0xF0, 1, 2, 0xF0, 3, 0xF7]), want);
}

/// A channel or common status inside a SysEx ends it with no `End` byte
/// (M2-104 section 7.7.1), the late `0xF7` is a lone one, and the next sequence is
/// clean.
/// Spec: m1/p.5#3
#[test]
fn a_status_byte_ends_a_sysex_without_an_end_byte() {
    assert_eq!(
        parse(&[0xF0, 1, 0x90, 60, 100]),
        [Message::SysEx(Byte::Start), data(1), note_on(0, 60, 100)]
    );
    let mut want = vec![
        Message::SysEx(Byte::Start),
        data(1),
        data(2),
        note_on(0, 60, 100),
    ];
    want.extend(sysex(&[5]));
    assert_eq!(
        parse(&[0xF0, 1, 2, 0x90, 60, 100, 0xF7, 0xF0, 5, 0xF7]),
        want
    );
    assert_eq!(
        parse(&[0xF0, 1, 0xF1, 0x20, 0xF7]),
        [
            Message::SysEx(Byte::Start),
            data(1),
            system(system::Message::Common(Common::QuarterFrame(
                QuarterFrame::from_data(U7::new(0x20).unwrap())
            )))
        ]
    );
}

/// A padded field is one message: the status says how many bytes count.
#[test]
fn message_reads_one_message_and_ignores_the_padding() {
    let program = |p| {
        Message::ChannelVoice(
            MidiChannel::new(0).unwrap(),
            channel_voice::Message::ProgramChange(U7::new(p).unwrap()),
        )
    };
    let read = |bytes: &[u8]| parse_exact(bytes);
    assert_eq!(read(&[0xC0, 5, 0]), Some(program(5)));
    assert_eq!(read(&[0xC0, 5, 9]), Some(program(5)));
    assert_eq!(read(&[0xC0, 5]), Some(program(5)));
    assert_eq!(read(&[0x90, 60, 100, 7]), Some(note_on(0, 60, 100)));
    assert_eq!(
        read(&[0xF8, 1, 2]),
        Some(system(system::Message::RealTime(RealTime::TimingClock)))
    );
    assert_eq!(
        read(&[0xF6, 0x90, 0]),
        Some(system(system::Message::Common(Common::TuneRequest)))
    );
}

/// A system common message is as long as its status says: `0xF1` and `0xF3`
/// take one data byte, `0xF2` two.
#[test]
fn message_takes_the_length_the_status_gives() {
    let read = |bytes: &[u8]| parse_exact(bytes);
    assert_eq!(
        read(&[0xF3, 4]),
        Some(system(system::Message::Common(Common::SongSelect(
            U7::new(4).unwrap()
        ))))
    );
    assert_eq!(
        read(&[0xF3, 4, 9]),
        Some(system(system::Message::Common(Common::SongSelect(
            U7::new(4).unwrap()
        ))))
    );
    assert_eq!(
        read(&[0xF1, 0x35]),
        Some(system(system::Message::Common(Common::QuarterFrame(
            QuarterFrame::from_data(U7::new(0x35).unwrap())
        ))))
    );
    assert_eq!(
        read(&[0xF2, 1, 2]),
        Some(system(system::Message::Common(
            Common::SongPositionPointer(U14::new(0x101).unwrap())
        )))
    );
    assert_eq!(read(&[0xF2, 1]), None);
    assert_eq!(read(&[0xF3]), None);
}

#[test]
fn message_refuses_what_is_not_one() {
    let read = |bytes: &[u8]| parse_exact(bytes);
    assert_eq!(read(&[]), None);
    assert_eq!(read(&[60, 100, 0]), None, "data byte first");
    assert_eq!(read(&[0x90, 60]), None, "cut short");
    assert_eq!(read(&[0x90]), None);
    assert_eq!(
        read(&[0x90, 0x80, 1]),
        None,
        "data byte with its top bit set"
    );
    assert_eq!(read(&[0xC0, 0xF8]), None, "a status where data belongs");
    for status in [0xF0, 0xF4, 0xF5, 0xF7, 0xF9, 0xFD] {
        assert_eq!(read(&[status, 1, 2]), None, "{status:#X}");
    }
}

/// `bytes` and `feed` are inverses on every message `bytes` makes: every
/// channel, every data value of every status (1,560,576 channel messages) and
/// every system message.
/// Spec: m1/p.12#5, m1/p.6#2
#[test]
fn bytes_round_trip_through_the_parser_for_every_value() {
    fn check(parser: &mut Parser, message: Message, bytes: Bytes) {
        assert_eq!(
            parser.push_all(bytes.as_slice()).collect::<Vec<_>>(),
            [message],
            "{bytes:?}"
        );
    }
    let mut parser = Parser::new();
    let mut checked = 0u32;
    for c in 0..16 {
        let channel = MidiChannel::new(c).unwrap();
        let address = channel;
        let mut voice = |v: channel_voice::Message| {
            check(
                &mut parser,
                Message::ChannelVoice(address, v),
                v.to_bytes(channel),
            );
            checked += 1;
        };
        for d1 in 0..128u8 {
            let note = NoteNumber::new(d1).unwrap();
            voice(channel_voice::Message::ProgramChange(U7::new(d1).unwrap()));
            voice(channel_voice::Message::ChannelPressure(
                U7::new(d1).unwrap(),
            ));
            for d2 in 0..128u8 {
                let v = U7::new(d2).unwrap();
                voice(channel_voice::Message::NoteOff { note, velocity: v });
                voice(channel_voice::Message::NoteOn { note, velocity: v });
                voice(channel_voice::Message::PolyphonicKeyPressure { note, pressure: v });
                voice(channel_voice::Message::ControlChange {
                    controller: ControllerNumber::new(d1).unwrap(),
                    value: v,
                });
                voice(channel_voice::Message::PitchBend(
                    U14::new(u16::from(d1) << 7 | u16::from(d2)).unwrap(),
                ));
            }
        }
    }
    assert_eq!(checked, 16 * 128 * (2 + 128 * 5));
    for d1 in 0..128u8 {
        for s in [
            system::Message::Common(Common::QuarterFrame(QuarterFrame::from_data(
                U7::new(d1).unwrap(),
            ))),
            system::Message::Common(Common::SongSelect(U7::new(d1).unwrap())),
        ] {
            check(&mut parser, system(s), s.to_bytes());
        }
    }
    for v in 0..=U14::MAX.get() {
        let s = system::Message::Common(Common::SongPositionPointer(U14::new(v).unwrap()));
        check(&mut parser, system(s), s.to_bytes());
    }
    for s in [
        system::Message::Common(Common::TuneRequest),
        system::Message::RealTime(RealTime::TimingClock),
        system::Message::RealTime(RealTime::Start),
        system::Message::RealTime(RealTime::Continue),
        system::Message::RealTime(RealTime::Stop),
        system::Message::RealTime(RealTime::ActiveSensing),
        system::Message::RealTime(RealTime::Reset),
    ] {
        check(&mut parser, system(s), s.to_bytes());
    }
}

/// A Quarter Frame's data byte is `0nnn dddd` (MIDI Time Code): the piece is the three bits
/// above the nibble, so every seven-bit value is one Quarter Frame and reads back as its own byte.
#[test]
fn a_quarter_frame_is_the_piece_over_the_nibble_of_its_data_byte() {
    use tutti_midi1::system::QuarterFrame;
    for byte in 0..=0x7F {
        let frame = QuarterFrame::from_data(U7::new(byte).unwrap());
        assert_eq!(frame.message_type().get(), byte >> 4, "{byte:#04x}");
        assert_eq!(frame.nibble().get(), byte & 0x0F, "{byte:#04x}");
        assert_eq!(frame.data(), U7::new(byte).unwrap());
        assert_eq!(
            QuarterFrame::new(frame.message_type(), frame.nibble()),
            frame
        );
    }
    assert_eq!(tutti_midi1::data_types::U4::new(16), None);
}

/// The index of the first byte with its top bit set, or `None` when every byte is a
/// 7-bit data byte.
#[test]
fn the_first_byte_with_its_top_bit_set_is_found() {
    assert_eq!(
        tutti_midi1::data_format::first_non_seven_bit(&[0, 0x7F, 0x80, 0xFF]),
        Some(2)
    );
    assert_eq!(
        tutti_midi1::data_format::first_non_seven_bit(&[0, 0x7F]),
        None
    );
    assert_eq!(tutti_midi1::data_format::first_non_seven_bit(&[]), None);
}

/// The parser and the predicate agree on what drops an open System Exclusive message: a data byte
/// after it is data only where the message is still open.
#[test]
fn a_byte_cuts_system_exclusive_exactly_when_the_parser_drops_the_message() {
    use tutti_midi1::sysex::Byte;
    for byte in 0..=0xFF_u8 {
        let mut parser = Parser::new();
        assert_eq!(parser.push_all(&[0xF0, 1]).count(), 2);
        let _ = parser.push(byte);
        // A new System Exclusive message is open after `0xF0`, and the old one was cut.
        let open = byte != 0xF0
            && parser.push(0x01) == Some(Message::SysEx(Byte::Data(U7::new(1).unwrap())));
        let ended = byte == 0xF7;
        assert_eq!(
            tutti_midi1::data_format::cuts_system_exclusive(byte),
            !open && !ended,
            "{byte:#04x}"
        );
    }
}

/// MIDI 1.0 Hardware: ten bits a byte at 31.25 kbaud is 320 microseconds; its Running Status
/// section times a three byte Note On at 960.
#[test]
fn a_byte_takes_320_microseconds_on_a_din_port() {
    use core::time::Duration;
    use tutti_midi1::data_format::wire_duration;

    assert_eq!(wire_duration(0), Duration::ZERO);
    assert_eq!(wire_duration(1), Duration::from_micros(320));
    assert_eq!(wire_duration(3), Duration::from_micros(960));
    // 31250 bits of ten a byte: 3125 bytes a second.
    assert_eq!(wire_duration(3125), Duration::from_secs(1));
}

/// A Mode message keeps its status byte as the running status on any channel: a reader has no
/// Basic Channel to hold it against.
/// Spec: m1/p.A1#1
#[test]
fn a_mode_message_on_any_channel_sets_running_status() {
    let change = |channel, controller, value| {
        Message::ChannelVoice(
            MidiChannel::new(channel).unwrap(),
            channel_voice::Message::control_change(
                ControllerNumber::new(controller).unwrap(),
                U7::new(value).unwrap(),
            ),
        )
    };
    for channel in [0, 3, 15] {
        let status = 0xB0 | channel;
        assert_eq!(
            parse(&[status, 126, 1, 7, 100]),
            [change(channel, 126, 1), change(channel, 7, 100)]
        );
    }
}

/// `F4` and `F5` are undefined System Common statuses: ignored, and the running status is gone.
/// Spec: m1/p.A2#1
#[test]
fn an_undefined_system_common_status_clears_running_status() {
    for undefined in [0xF4, 0xF5] {
        assert_eq!(
            parse(&[0x90, 0x3C, 0x40, undefined, 0x3D, 0x40, 0x3E, 0x40]),
            [note_on(0, 0x3C, 0x40)],
            "{undefined:#04x}"
        );
    }
}

/// `F9` and `FD` are undefined Real-Time statuses: ignored, even between the bytes of a message,
/// and the running status stays.
/// Spec: m1/p.A2#2
#[test]
fn an_undefined_real_time_status_leaves_running_status() {
    for undefined in [0xF9, 0xFD] {
        assert_eq!(
            parse(&[0x90, 0x3C, 0x40, undefined, 0x3D, undefined, 0x41]),
            [note_on(0, 0x3C, 0x40), note_on(0, 0x3D, 0x41)],
            "{undefined:#04x}"
        );
    }
}

/// The two data bytes `00 00` are the lowest bend there is and `7F 7F` the highest, around the
/// centre `00 40`.
/// Spec: m1/p.19#4
#[test]
fn pitch_bend_runs_from_all_zeros_to_all_ones() {
    let bend = |value| {
        Message::ChannelVoice(
            MidiChannel::new(0).unwrap(),
            channel_voice::Message::PitchBend(value),
        )
    };
    let table = [
        ([0xE0, 0x00, 0x00], U14::MIN),
        ([0xE0, 0x00, 0x40], U14::CENTER),
        ([0xE0, 0x7F, 0x7F], U14::MAX),
    ];
    for (bytes, value) in table {
        assert_eq!(parse(&bytes), [bend(value)]);
    }
    assert_eq!(
        (U14::MIN.get(), U14::CENTER.get(), U14::MAX.get()),
        (0, 0x2000, 0x3FFF)
    );
}

/// M1 p.33, System Reset: it clears running status, so data bytes after it are not read under
/// the status before it, and a message it cuts in two is dropped. Another real-time byte does
/// neither.
///
/// Spec: m1/rx/system-reset-running-status
#[test]
fn a_system_reset_ends_running_status() {
    let read = |bytes: &[u8]| Parser::new().push_all(bytes).count();
    assert_eq!(read(&[0x90, 60, 64, 62, 64]), 2);
    assert_eq!(read(&[0x90, 60, 64, 0xFE, 62, 64]), 3);
    // The note and the reset: the data bytes after it say nothing.
    assert_eq!(read(&[0x90, 60, 64, 0xFF, 62, 64]), 2);
    assert_eq!(read(&[0x90, 60, 0xFF, 64]), 1);
}
