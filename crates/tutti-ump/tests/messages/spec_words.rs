//! Every message against words derived by hand from M2-104 Appendix F and §7.
//!
//! Each case writes the packet's fields into the figure's bit positions in a
//! comment, then the words. Nothing here calls the codec to produce an
//! expected value.

use core::num::NonZeroU8;
use core::num::NonZeroU16;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{device_inquiry::IdentityReply, device_inquiry::SoftwareRevisionLevel};
use tutti_ump::discovery::Protocols;
use tutti_ump::flex;
use tutti_ump::flex::{
    Alteration, AlterationType, BarAccents, ChordBass, ChordPitch, ChordType, Data, KeySharpsFlats,
    Note, SetChordName, SetKeySignature, SetMetronome, SetTempo, SetTimeSignature, Setup,
    SharpsFlats,
};
use tutti_ump::function_block;
use tutti_ump::function_block::{GroupsSpanned, Midi1Bandwidth, UserInterfaceHint};
use tutti_ump::midi2;
use tutti_ump::mixed_data_set::{Header, MfrId, Packet, Payload, ValidBytes};
use tutti_ump::stream;
use tutti_ump::stream::{EndpointDiscovery, FunctionBlockDiscovery, FunctionBlockNamePacket};
use tutti_ump::sysex7;
use tutti_ump::sysex8;
use tutti_ump::{
    stream::BlockFilter, stream::BlockSelect, stream::DiscoveryFilter, stream::EndpointInfo,
    stream::Stream, stream::UmpVersion,
};

use tutti_midi1::data_types::U4;
use tutti_midi1::system::{self, Common, QuarterFrame, RealTime};
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_midi1::{
    channel_voice::NoteNumber, control_change::ControllerNumber, parameter_number::Nrpn,
    parameter_number::Rpn,
};
use tutti_ump::Form;
use tutti_ump::Unknown;
use tutti_ump::function_block::MidiCiVersion;
use tutti_ump::midi2::{Attribute, PerNoteManagement, Pitch, RegisteredPerNoteController};
use tutti_ump::midi2::{BendValue, ControlValue};
use tutti_ump::stream::Protocol;
use tutti_ump::utility::TicksPerQuarterNote;
use tutti_ump::utility::{DeltaClockstamp, Jr, Ticks, Timestamp, Utility};
use tutti_ump::{Address, Group, Message, Ump};
use tutti_ump::{midi2::Bank, midi2::Velocity};

fn numbered_group(n: u8) -> Group {
    Group::new(n).unwrap()
}
fn addr(group: u8, channel: u8) -> Address {
    Address {
        group: numbered_group(group),
        channel: MidiChannel::new(channel).unwrap(),
    }
}
fn alteration(kind: AlterationType, degree: u8) -> Alteration {
    Alteration {
        alteration_type: kind.into(),
        degree: U4::new(degree).unwrap(),
    }
}
fn no_alteration() -> Alteration {
    alteration(AlterationType::None, 0)
}

/// Decode gives the message, and encode gives the words back.
fn pin(words: [u32; 4], message: Message) {
    assert_eq!(
        Ump::masked(words).decode(),
        Ok(message),
        "decode {words:08x?}"
    );
    assert_eq!(Ump::from(message), Ump::masked(words), "encode {message:?}");
}

// F.1.1, Table 26. Bits 31-28 MT, 27-24 reserved, 23-20 status, then data.
/// Spec: m2-104/msg/0/0, m2-104/msg/0/1, m2-104/msg/0/2, m2-104/msg/0/3, m2-104/msg/0/4
#[test]
fn utility_messages_have_the_spec_words() {
    pin([0x0000_0000, 0, 0, 0], Message::Utility(Utility::Noop));
    // JR Clock: status 1, time in bits 15-0.
    pin(
        [0x0010_1234, 0, 0, 0],
        Message::Utility(Utility::Jr(Jr::Clock(Timestamp::new(0x1234)))),
    );
    // JR Timestamp: status 2.
    pin(
        [0x0020_ABCD, 0, 0, 0],
        Message::Utility(Utility::Jr(Jr::Timestamp(Timestamp::new(0xABCD)))),
    );
    // Delta Clockstamp Ticks Per Quarter Note: status 3, 480 = 0x01E0.
    pin(
        [0x0030_01E0, 0, 0, 0],
        Message::Utility(Utility::DeltaClockstamp(
            DeltaClockstamp::TicksPerQuarterNote(TicksPerQuarterNote::new(480).unwrap()),
        )),
    );
    // Delta Clockstamp: status 4, 20 bits in 19-0.
    pin(
        [0x0041_2345, 0, 0, 0],
        Message::Utility(Utility::DeltaClockstamp(DeltaClockstamp::Ticks(
            Ticks::new(0x1_2345).unwrap(),
        ))),
    );
    pin(
        [0x004F_FFFF, 0, 0, 0],
        Message::Utility(Utility::DeltaClockstamp(DeltaClockstamp::Ticks(
            Ticks::new(0xF_FFFF).unwrap(),
        ))),
    );
}

// F.1.2, Table 27, group 5: MT 1, group in 27-24, status byte in 23-16.
/// Spec: m2-104/msg/1/f1, m2-104/msg/1/f2, m2-104/msg/1/f3, m2-104/msg/1/f6, m2-104/msg/1/f8,
/// m2-104/msg/1/fa, m2-104/msg/1/fb, m2-104/msg/1/fc, m2-104/msg/1/fe, m2-104/msg/1/ff
#[test]
fn system_messages_have_the_spec_words() {
    let sys = |s| Message::System(numbered_group(5), s);
    // MTC: status F1, 0nnndddd = 0101_1010.
    pin(
        [0x15F1_5A00, 0, 0, 0],
        sys(system::Message::Common(Common::QuarterFrame(
            QuarterFrame::from_data(U7::new(0x5A).unwrap()),
        ))),
    );
    // Song Position: LSB 0x45 then MSB 0x46, so (0x46 << 7) | 0x45 = 0x2345.
    pin(
        [0x15F2_4546, 0, 0, 0],
        sys(system::Message::Common(Common::SongPositionPointer(
            U14::new(0x2345).unwrap(),
        ))),
    );
    pin(
        [0x15F3_0900, 0, 0, 0],
        sys(system::Message::Common(Common::SongSelect(
            U7::new(9).unwrap(),
        ))),
    );
    pin(
        [0x15F6_0000, 0, 0, 0],
        sys(system::Message::Common(Common::TuneRequest)),
    );
    pin(
        [0x15F8_0000, 0, 0, 0],
        sys(system::Message::RealTime(RealTime::TimingClock)),
    );
    pin(
        [0x15FA_0000, 0, 0, 0],
        sys(system::Message::RealTime(RealTime::Start)),
    );
    pin(
        [0x15FB_0000, 0, 0, 0],
        sys(system::Message::RealTime(RealTime::Continue)),
    );
    pin(
        [0x15FC_0000, 0, 0, 0],
        sys(system::Message::RealTime(RealTime::Stop)),
    );
    pin(
        [0x15FE_0000, 0, 0, 0],
        sys(system::Message::RealTime(RealTime::ActiveSensing)),
    );
    pin(
        [0x15FF_0000, 0, 0, 0],
        sys(system::Message::RealTime(RealTime::Reset)),
    );
}

// F.1.3, Table 28, group 3 channel 5: MT 2, group, opcode in 23-20, channel in
// 19-16, byte 3 in 15-8, byte 4 in 7-0.
/// Spec: m2-104/msg/2/8, m2-104/msg/2/9, m2-104/msg/2/a, m2-104/msg/2/b, m2-104/msg/2/c,
/// m2-104/msg/2/d, m2-104/msg/2/e
#[test]
fn midi1_channel_voice_messages_have_the_spec_words() {
    let voice = |v| Message::Midi1ChannelVoice(addr(3, 5), v);
    pin(
        [0x2385_3C40, 0, 0, 0],
        voice(tutti_midi1::channel_voice::Message::NoteOff {
            note: NoteNumber::new(60).unwrap(),
            velocity: U7::new(64).unwrap(),
        }),
    );
    pin(
        [0x2395_3C7F, 0, 0, 0],
        voice(tutti_midi1::channel_voice::Message::NoteOn {
            note: NoteNumber::new(60).unwrap(),
            velocity: U7::new(127).unwrap(),
        }),
    );
    // Velocity 0 is a Note On to the codec; translation reads it as an off.
    pin(
        [0x2395_3C00, 0, 0, 0],
        voice(tutti_midi1::channel_voice::Message::NoteOn {
            note: NoteNumber::new(60).unwrap(),
            velocity: U7::new(0).unwrap(),
        }),
    );
    pin(
        [0x23A5_3C10, 0, 0, 0],
        voice(tutti_midi1::channel_voice::Message::PolyphonicKeyPressure {
            note: NoteNumber::new(60).unwrap(),
            pressure: U7::new(16).unwrap(),
        }),
    );
    // CC 74 = 0x4A, value 0x20.
    pin(
        [0x23B5_4A20, 0, 0, 0],
        voice(tutti_midi1::channel_voice::Message::ControlChange {
            controller: ControllerNumber::new(74).unwrap(),
            value: U7::new(0x20).unwrap(),
        }),
    );
    pin(
        [0x23C5_0900, 0, 0, 0],
        voice(tutti_midi1::channel_voice::Message::ProgramChange(
            U7::new(9).unwrap(),
        )),
    );
    pin(
        [0x23D5_3300, 0, 0, 0],
        voice(tutti_midi1::channel_voice::Message::ChannelPressure(
            U7::new(0x33).unwrap(),
        )),
    );
    // Pitch Bend 0x2345: LSB 0x45 in byte 3, MSB 0x46 in byte 4.
    pin(
        [0x23E5_4546, 0, 0, 0],
        voice(tutti_midi1::channel_voice::Message::PitchBend(
            U14::new(0x2345).unwrap(),
        )),
    );
    pin(
        [0x23E5_0040, 0, 0, 0],
        voice(tutti_midi1::channel_voice::Message::PitchBend(
            U14::new(0x2000).unwrap(),
        )),
    );
}

// F.2.1, Table 29, group 2: MT 3, status in 23-20, # of bytes in 19-16, data
// from byte 3.
/// Spec: m2-104/msg/3/0, m2-104/msg/3/1, m2-104/msg/3/2, m2-104/msg/3/3
#[test]
fn sysex7_packets_have_the_spec_words() {
    let sysex7_packet = |status, data: &[u8]| {
        Message::SysEx7(
            numbered_group(2),
            sysex7::Packet::new(status, data).unwrap(),
        )
    };
    pin(
        [0x3203_7E7F, 0x0900_0000, 0, 0],
        sysex7_packet(Form::Complete, &[0x7E, 0x7F, 0x09]),
    );
    pin([0x3200_0000, 0, 0, 0], sysex7_packet(Form::Complete, &[]));
    pin(
        [0x3216_0102, 0x0304_0506, 0, 0],
        sysex7_packet(Form::Start, &[1, 2, 3, 4, 5, 6]),
    );
    pin(
        [0x3226_0102, 0x0304_0506, 0, 0],
        sysex7_packet(Form::Continue, &[1, 2, 3, 4, 5, 6]),
    );
    pin([0x3231_7F00, 0, 0, 0], sysex7_packet(Form::End, &[0x7F]));
}

// F.3.1, Table 31, group 4: MT 5, status in 23-20, `# of bytes` in 19-16 (it
// counts the stream id), stream id in byte 3, data from byte 4. §7.8.
/// Spec: m2-104/msg/5/0, m2-104/msg/5/1, m2-104/msg/5/2, m2-104/msg/5/3
#[test]
fn sysex8_packets_have_the_spec_words() {
    // Decode reads the status, stream id and data, and encode gives the words
    // back.
    let decodes_to = |words: [u32; 4], status, stream, data: &[u8]| {
        let Ok(Message::SysEx8(group, packet)) = Ump::masked(words).decode() else {
            panic!("{words:08x?} is not a SysEx8 packet");
        };
        assert_eq!(group, numbered_group(4), "{words:08x?}");
        assert_eq!(
            (packet.form(), packet.stream_id().get(), packet.bytes()),
            (status, stream, data),
            "{words:08x?}"
        );
        assert_eq!(
            Ump::from(Message::SysEx8(group, packet)),
            Ump::masked(words)
        );
    };
    // Stream 7, data AA BB: `# of bytes` = 3.
    decodes_to(
        [0x5403_07AA, 0xBB00_0000, 0, 0],
        Form::Complete,
        7,
        &[0xAA, 0xBB],
    );
    // The stream id alone: `# of bytes` = 1, which §7.8.1 names for an End.
    decodes_to([0x5431_0700, 0, 0, 0], Form::End, 7, &[]);
    // Thirteen data bytes fill the packet: `# of bytes` = 14.
    let full = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13];
    decodes_to(
        [0x541E_0701, 0x0203_0405, 0x0607_0809, 0x0A0B_0C0D],
        Form::Start,
        7,
        &full,
    );
    decodes_to(
        [0x542E_0701, 0x0203_0405, 0x0607_0809, 0x0A0B_0C0D],
        Form::Continue,
        7,
        &full,
    );
    // §7.8.1: an End with `# of bytes` 0xF aborts the stream.
    pin(
        [0x543F_0700, 0, 0, 0],
        Message::SysEx8(
            numbered_group(4),
            sysex8::Packet::abort(sysex8::StreamId::new(7)),
        ),
    );
}

// §7.9, Figure 86, group 4: MT 5, status 8 and 9, MDS id in 19-16.
/// Spec: m2-104/msg/5/8, m2-104/msg/5/9
#[test]
fn mixed_data_set_packets_have_the_spec_words() {
    pin(
        // word 1: id 5, 0x0020 valid bytes; word 2: 2 chunks, chunk 1;
        // word 3: manufacturer 0x8213, device 0xFFFF; word 4: sub ids.
        [0x5485_0020, 0x0002_0001, 0x8213_FFFF, 0x0102_0304],
        Message::MixedDataSet(
            numbered_group(4),
            Packet::Header(Header {
                mds_id: U4::new(5).unwrap(),
                number_of_valid_bytes: ValidBytes::new(0x20).unwrap(),
                chunks: NonZeroU16::new(2),
                number_of_this_chunk: NonZeroU16::new(1),
                manufacturer_id: MfrId::new(0x8213).unwrap(),
                device_id: 0xFFFF,
                sub_id_1: 0x0102,
                sub_id_2: 0x0304,
            }),
        ),
    );
    pin(
        // id 5, fourteen payload bytes: two in word 1, then three words.
        [0x5495_0102, 0x0304_0506, 0x0708_090A, 0x0B0C_0D0E],
        Message::MixedDataSet(
            numbered_group(4),
            Packet::Payload(Payload {
                mds_id: U4::new(5).unwrap(),
                bytes: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14],
            }),
        ),
    );
}

// F.2.2, Table 30, group 1 channel 2: MT 4, opcode in 23-20, channel in 19-16,
// byte 3 (index) in 15-8, byte 4 in 7-0; word 2 is the data.
/// Spec: m2-104/msg/4/6, m2-104/msg/4/8, m2-104/msg/4/9, m2-104/msg/4/a
#[test]
fn midi2_note_and_pressure_messages_have_the_spec_words() {
    let voice = |v| Message::Midi2ChannelVoice(addr(1, 2), v);
    // Note On, note 60: attribute type 3 (pitch 7.9) in byte 4; word 2 is the
    // velocity in the high half and the attribute data in the low half.
    pin(
        [0x4192_3C03, 0xABCD_1234, 0, 0],
        voice(midi2::ChannelVoice::NoteOn {
            note: NoteNumber::new(60).unwrap(),
            velocity: Velocity::new(0xABCD),
            attribute: Attribute::Pitch7_9(Pitch::from_q7_9(0x1234)),
        }),
    );
    pin(
        [0x4182_3C00, 0x8000_0000, 0, 0],
        voice(midi2::ChannelVoice::NoteOff {
            note: NoteNumber::new(60).unwrap(),
            velocity: Velocity::new(0x8000),
            attribute: Attribute::NoAttributeData,
        }),
    );
    pin(
        [0x4192_3C01, 0x0000_BEEF, 0, 0],
        voice(midi2::ChannelVoice::NoteOn {
            note: NoteNumber::new(60).unwrap(),
            velocity: Velocity::MIN,
            attribute: Attribute::ManufacturerSpecific(0xBEEF),
        }),
    );
    pin(
        [0x4182_3C02, 0x1111_2222, 0, 0],
        voice(midi2::ChannelVoice::NoteOff {
            note: NoteNumber::new(60).unwrap(),
            velocity: Velocity::new(0x1111),
            attribute: Attribute::ProfileSpecific(0x2222),
        }),
    );
    pin(
        [0x41A2_3C00, 0x1122_3344, 0, 0],
        voice(midi2::ChannelVoice::PolyPressure {
            note: NoteNumber::new(60).unwrap(),
            value: ControlValue::new(0x1122_3344),
        }),
    );
    pin(
        [0x4162_3C00, 0x8000_0000, 0, 0],
        voice(midi2::ChannelVoice::PerNotePitchBend {
            note: NoteNumber::new(60).unwrap(),
            value: BendValue::new(0x8000_0000),
        }),
    );
}

/// Spec: m2-104/msg/4/0, m2-104/msg/4/1, m2-104/msg/4/2, m2-104/msg/4/3, m2-104/msg/4/4,
/// m2-104/msg/4/5, m2-104/msg/4/b, m2-104/msg/4/d, m2-104/msg/4/e, m2-104/msg/4/f
#[test]
fn midi2_per_note_and_controller_messages_have_the_spec_words() {
    let voice = |v| Message::Midi2ChannelVoice(addr(1, 2), v);
    // Registered Per-Note Controller 3 (pitch 7.25), assignable 0xC8: the
    // controller number is a full byte.
    pin(
        [0x4102_3C03, 0x3C00_0000, 0, 0],
        voice(midi2::ChannelVoice::RegisteredPerNoteController {
            note: NoteNumber::new(60).unwrap(),
            controller: RegisteredPerNoteController::Pitch7_25.into(),
            value: ControlValue::new(0x3C00_0000),
        }),
    );
    pin(
        [0x4112_3CC8, 0x0000_0001, 0, 0],
        voice(midi2::ChannelVoice::AssignablePerNoteController {
            note: NoteNumber::new(60).unwrap(),
            controller: 0xC8,
            value: ControlValue::new(1),
        }),
    );
    // RPN bank 1 index 2; NRPN the same with opcode 3.
    pin(
        [0x4122_0102, 0xDEAD_BEEF, 0, 0],
        voice(midi2::ChannelVoice::RegisteredController {
            controller: Rpn::new(U7::new(1).unwrap(), U7::new(2).unwrap()),
            value: ControlValue::new(0xDEAD_BEEF),
        }),
    );
    pin(
        [0x4132_0102, 0xDEAD_BEEF, 0, 0],
        voice(midi2::ChannelVoice::AssignableController {
            controller: Nrpn::new(U7::new(1).unwrap(), U7::new(2).unwrap()),
            value: ControlValue::new(0xDEAD_BEEF),
        }),
    );
    // Relative controllers carry a two's complement: -1 is all ones.
    pin(
        [0x4142_0102, 0xFFFF_FFFF, 0, 0],
        voice(midi2::ChannelVoice::RelativeRegisteredController {
            controller: Rpn::new(U7::new(1).unwrap(), U7::new(2).unwrap()),
            data: -1,
        }),
    );
    pin(
        [0x4152_0102, 0x0000_0010, 0, 0],
        voice(midi2::ChannelVoice::RelativeAssignableController {
            controller: Nrpn::new(U7::new(1).unwrap(), U7::new(2).unwrap()),
            data: 16,
        }),
    );
    pin(
        [0x41B2_0700, 0x1122_3344, 0, 0],
        voice(midi2::ChannelVoice::ControlChange {
            controller: ControllerNumber::new(7).unwrap(),
            value: ControlValue::new(0x1122_3344),
        }),
    );
    pin(
        [0x41D2_0000, 0xC000_0000, 0, 0],
        voice(midi2::ChannelVoice::ChannelPressure(ControlValue::new(
            0xC000_0000,
        ))),
    );
    pin(
        [0x41E2_0000, 0x8000_0000, 0, 0],
        voice(midi2::ChannelVoice::PitchBend(BendValue::new(0x8000_0000))),
    );
    // Per-Note Management: option flags in byte 4, D is bit 1 and S bit 0.
    pin(
        [0x41F2_3C03, 0, 0, 0],
        voice(midi2::ChannelVoice::PerNoteManagement {
            note: NoteNumber::new(60).unwrap(),
            management: PerNoteManagement::DetachAndReset,
        }),
    );
    pin(
        [0x41F2_3C02, 0, 0, 0],
        voice(midi2::ChannelVoice::PerNoteManagement {
            note: NoteNumber::new(60).unwrap(),
            management: PerNoteManagement::Detach,
        }),
    );
    pin(
        [0x41F2_3C01, 0, 0, 0],
        voice(midi2::ChannelVoice::PerNoteManagement {
            note: NoteNumber::new(60).unwrap(),
            management: PerNoteManagement::Reset,
        }),
    );
}

// M2-104 section 7.4.5: D=0 and S=0 has no defined function, so it is no message.
#[test]
fn a_per_note_management_with_neither_flag_is_not_a_message() {
    let words = Ump::masked([0x41F2_3C00, 0, 0, 0]);
    assert_eq!(words.decode().map_err(Unknown::ump), Err(words));
}

// M2-104 section 7.4.5: the D flag is bit 1 and the S flag bit 0 of the first word's low byte.
#[test]
fn a_per_note_management_is_read_from_its_d_and_s_flags() {
    for (flags, management) in [
        (0b10, PerNoteManagement::Detach),
        (0b01, PerNoteManagement::Reset),
        (0b11, PerNoteManagement::DetachAndReset),
    ] {
        let Ok(Message::Midi2ChannelVoice(
            _,
            midi2::ChannelVoice::PerNoteManagement {
                management: read, ..
            },
        )) = Ump::masked([0x41F2_3C00 | flags, 0, 0, 0]).decode()
        else {
            panic!()
        };
        assert_eq!(read, management);
        assert_eq!(
            (management.detaches(), management.resets()),
            (flags & 0b10 != 0, flags & 0b01 != 0)
        );
    }
}

// M2-104 section 7.4: the messages that address a note (statuses 0x0, 0x1, 0x6,
// 0x8, 0x9, 0xA and 0xF) carry it in byte 3 of the first word, here 60; the
// channel-wide ones (statuses 0x2 to 0x5, 0xB to 0xE) have no note, whatever
// their byte 3 holds.
#[test]
fn a_message_of_one_note_names_that_note() {
    // Status 0xF needs an option flag: D=0 and S=0 is no message.
    let words = |status: u32| {
        let flags = u32::from(status == 0xF);
        [
            0x4100_0000 | status << 20 | 0x2_0000 | 60 << 8 | flags,
            0,
            0,
            0,
        ]
    };
    // Status 0x7 is undefined (Table 30).
    for status in (0x0..=0xF).filter(|&status| status != 0x7) {
        let voice = match Ump::masked(words(status)).decode() {
            Ok(Message::Midi2ChannelVoice(_, voice)) => voice,
            other => panic!("status {status:#x}: {other:?}"),
        };
        let addresses_a_note = matches!(status, 0x0 | 0x1 | 0x6 | 0x8 | 0x9 | 0xA | 0xF);
        assert_eq!(
            voice.note(),
            addresses_a_note.then(|| NoteNumber::new(60).unwrap()),
            "status {status:#x}: {voice:?}"
        );
    }
}

// Figure 64: word 1 option flags in 7-0 with the Bank Valid bit B at bit 0;
// word 2 is program (30-24), bank MSB (14-8), bank LSB (6-0).
/// Spec: m2-104/msg/4/c
#[test]
fn midi2_program_change_has_the_spec_words() {
    let voice = |v| Message::Midi2ChannelVoice(addr(1, 2), v);
    pin(
        [0x41C2_0001, 0x0900_3424, 0, 0],
        voice(midi2::ChannelVoice::ProgramChange {
            program: U7::new(9).unwrap(),
            bank: Some(Bank {
                msb: U7::new(0x34).unwrap(),
                lsb: U7::new(0x24).unwrap(),
            }),
        }),
    );
    pin(
        [0x41C2_0000, 0x0900_0000, 0, 0],
        voice(midi2::ChannelVoice::ProgramChange {
            program: U7::new(9).unwrap(),
            bank: None,
        }),
    );
}

// §7.5, Figures 69 to 75, group 6: word 1 is MT D, group, form (23-22),
// address (21-20), channel (19-16), status bank (15-8), status (7-0).
/// Spec: m2-104/msg/d/00.00, m2-104/msg/d/00.01, m2-104/msg/d/00.02
#[test]
fn flex_setup_messages_have_the_spec_words() {
    let flex = |f| Message::FlexData(numbered_group(6), f);
    // Set Tempo, 120 bpm: 0.5 s per quarter = 50,000,000 units of 10 ns.
    pin(
        [0xD610_0000, 0x02FA_F080, 0, 0],
        flex(Data::Setup(Setup::SetTempo(SetTempo::new(50_000_000)))),
    );
    // 3/4: numerator 3, denominator 2 (a quarter), 8 thirty-seconds in 24
    // clocks.
    pin(
        [0xD610_0001, 0x0302_0800, 0, 0],
        flex(Data::Setup(Setup::SetTimeSignature(SetTimeSignature {
            numerator: 3,
            denominator: 2,
            number_of_32nd_notes: 8,
        }))),
    );
    // Figure 73, 5/4 as 3+2 with eighth-note subdivisions.
    pin(
        [0xD610_0002, 0x1803_0200, 0x0200_0000, 0],
        flex(Data::Setup(Setup::SetMetronome(SetMetronome {
            clocks_per_click: 24,
            accents: BarAccents::Two(NonZeroU8::new(3).unwrap(), NonZeroU8::new(2).unwrap()),
            subdivision_clicks_1: 2,
            subdivision_clicks_2: 0,
        }))),
    );
}

/// Spec: m2-104/msg/d/00.05, m2-104/msg/d/00.06
#[test]
fn flex_key_and_chord_messages_have_the_spec_words() {
    let flex = |f| Message::FlexData(numbered_group(6), f);
    let key = |sf: i8, tonic| SetKeySignature {
        sharps_flats: KeySharpsFlats::new(sf),
        tonic,
    };
    // Five sharps, tonic D (4): D sharp. Nibbles 5 and 4 lead word 2.
    pin(
        [0xD610_0005, 0x5400_0000, 0, 0],
        flex(Data::Setup(Setup::SetKeySignature(
            flex::Address::Group,
            key(5, Some(Note::D.into())),
        ))),
    );
    // Four flats is 0xC. Addressed to channel 3: address 0, channel nibble 3.
    pin(
        [0xD603_0005, 0xC400_0000, 0, 0],
        flex(Data::Setup(Setup::SetKeySignature(
            flex::Address::Channel(MidiChannel::new(3).unwrap()),
            key(-4, Some(Note::D.into())),
        ))),
    );
    // -8 and tonic 0: unknown.
    pin(
        [0xD610_0005, 0x8000_0000, 0, 0],
        flex(Data::Setup(Setup::SetKeySignature(
            flex::Address::Group,
            key(-8, None),
        ))),
    );

    // C major add 9, bass is the tonic. Word 2: sharps/flats 0, tonic 3,
    // type 0x01, alteration 1 = add (1) degree 9, alteration 2 none. Word 4:
    // bass sharps/flats -8, bass note 0.
    pin(
        [0xD610_0006, 0x0301_1900, 0x0000_0000, 0x8000_0000],
        flex(Data::Setup(Setup::SetChordName(
            flex::Address::Group,
            SetChordName {
                tonic_sharps_flats: SharpsFlats::Natural.into(),
                chord_tonic_note: Some(Note::C.into()),
                chord_type: ChordType::new(0x01).unwrap().into(),
                alterations: [
                    alteration(AlterationType::Add, 9),
                    no_alteration(),
                    no_alteration(),
                    no_alteration(),
                ],
                bass: ChordBass {
                    pitch: None,
                    chord_type: ChordType::new(0).unwrap().into(),
                    alterations: [no_alteration(), no_alteration()],
                },
            },
        ))),
    );
    // E flat minor 7th (0x09), raise 5 and lower 7, over B flat major with the
    // third subtracted. Flat is 0xF; alteration 3 and 4 fill word 3.
    pin(
        [0xD610_0006, 0xF509_0000, 0x3547_0000, 0xF201_2300],
        flex(Data::Setup(Setup::SetChordName(
            flex::Address::Group,
            SetChordName {
                tonic_sharps_flats: SharpsFlats::Flat.into(),
                chord_tonic_note: Some(Note::E.into()),
                chord_type: ChordType::new(0x09).unwrap().into(),
                alterations: [
                    no_alteration(),
                    no_alteration(),
                    alteration(AlterationType::Raise, 5),
                    alteration(AlterationType::Lower, 7),
                ],
                bass: ChordBass {
                    pitch: Some(ChordPitch {
                        sharps_flats: SharpsFlats::Flat.into(),
                        note: Note::B.into(),
                    }),
                    chord_type: ChordType::new(0x01).unwrap().into(),
                    alterations: [alteration(AlterationType::Subtract, 3), no_alteration()],
                },
            },
        ))),
    );
}

/// Spec: m2-104/msg/d/01.01, m2-104/msg/d/01.04, m2-104/msg/d/01.0c, m2-104/msg/d/02.01,
/// m2-104/msg/d/02.03, m2-104/msg/d/02.04
#[test]
fn flex_text_messages_have_the_spec_words() {
    let text = |address, kind, form, bytes| {
        Message::FlexData(
            numbered_group(6),
            Data::from(flex::Packet {
                address,
                status: kind,
                form,
                bytes,
            }),
        )
    };
    // Project Name (bank 1, status 1), Complete, group address: "Hi".
    pin(
        [0xD610_0101, 0x4869_0000, 0, 0],
        text(
            flex::Address::Group,
            flex::Status::Metadata(flex::MetadataStatus::ProjectName),
            Form::Complete,
            *b"Hi\0\0\0\0\0\0\0\0\0\0",
        ),
    );
    // Copyright (bank 1, status 4), Start (form 1, bit 22), channel 2.
    pin(
        [0xD642_0104, 0x436F_7079, 0x7269_6768, 0x7420_3230],
        text(
            flex::Address::Channel(MidiChannel::new(2).unwrap()),
            flex::Status::Metadata(flex::MetadataStatus::CopyrightNotice),
            Form::Start,
            *b"Copyright 20",
        ),
    );
    // Lyrics (bank 2, status 1), End (form 3), group address.
    pin(
        [0xD6D0_0201, 0x6C61_0000, 0, 0],
        text(
            flex::Address::Group,
            flex::Status::Performance(flex::PerformanceStatus::Lyrics),
            Form::End,
            *b"la\0\0\0\0\0\0\0\0\0\0",
        ),
    );
    // Continue is form 2.
    pin(
        [0xD690_0203, 0x6162_6364, 0x6566_6768, 0x696A_6B6C],
        text(
            flex::Address::Group,
            flex::Status::Performance(flex::PerformanceStatus::Ruby),
            Form::Continue,
            *b"abcdefghijkl",
        ),
    );
    // The last status of each text bank.
    pin(
        [0xD610_010C, 0, 0, 0],
        text(
            flex::Address::Group,
            flex::Status::Metadata(flex::MetadataStatus::RecordingConcertLocation),
            Form::Complete,
            [0; 12],
        ),
    );
    pin(
        [0xD610_0204, 0, 0, 0],
        text(
            flex::Address::Group,
            flex::Status::Performance(flex::PerformanceStatus::RubyLanguage),
            Form::Complete,
            [0; 12],
        ),
    );
}

// §7.1, Figures 10 to 25: MT F, form in 27-26, status in 25-16.
/// Spec: m2-104/msg/f/0, m2-104/msg/f/20, m2-104/msg/f/21
#[test]
fn stream_endpoint_messages_have_the_spec_words() {
    let s = Message::Stream;
    let v11 = UmpVersion { major: 1, minor: 1 };
    // Discovery, version 1.1, all five filter bits (word 2, bits 4-0).
    pin(
        [0xF000_0101, 0x0000_001F, 0, 0],
        s(Stream::EndpointDiscovery(EndpointDiscovery {
            version: v11,
            filter: DiscoveryFilter {
                endpoint_info: true,
                device_identity: true,
                endpoint_name: true,
                product_instance_id: true,
                stream_configuration: true,
            },
        })),
    );
    // Only `n` (bit 2) and `s` (bit 4).
    pin(
        [0xF000_0101, 0x0000_0014, 0, 0],
        s(Stream::EndpointDiscovery(EndpointDiscovery {
            version: v11,
            filter: DiscoveryFilter {
                endpoint_info: false,
                device_identity: false,
                endpoint_name: true,
                product_instance_id: false,
                stream_configuration: true,
            },
        })),
    );
    pin([0xF020_0000, 0, 0, 0], s(Stream::StartOfClip));
    pin([0xF021_0000, 0, 0, 0], s(Stream::EndOfClip));
}

/// The named all-bits and MIDI 1.0 values are the spec's words.
/// Spec: m2-104/msg/f/0, m2-104/msg/f/5, m2-104/msg/f/10
#[test]
fn stream_named_values_are_the_specs_words() {
    let s = Message::Stream;
    // Endpoint Discovery: the five filter bits `e d n i s` are word 2 bits 4-0.
    pin(
        [0xF000_0101, 0x0000_001F, 0, 0],
        s(Stream::EndpointDiscovery(EndpointDiscovery {
            version: UmpVersion::V1_1,
            filter: DiscoveryFilter::ALL,
        })),
    );
    // Function Block Discovery of every block: `i` bit 0, `n` bit 1.
    pin(
        [0xF010_FF03, 0, 0, 0],
        s(Stream::FunctionBlockDiscovery(FunctionBlockDiscovery {
            block: BlockSelect::All.into(),
            filter: BlockFilter::ALL,
        })),
    );
    // Stream Configuration: protocol 0x01 in bits 15-8, RXJR and TXJR clear.
    pin(
        [0xF005_0100, 0, 0, 0],
        s(Stream::ConfigurationRequest(stream::Configuration::MIDI1)),
    );
}

/// Spec: m2-104/msg/f/1
#[test]
fn stream_endpoint_info_has_the_spec_words() {
    // Word 2: S in bit 31, function blocks in 30-24, M2 bit 9, M1 bit 8, RXJR
    // bit 1, TXJR bit 0. Static, 3 blocks, M2, M1, rx, tx.
    pin(
        [0xF001_0101, 0x8300_0303, 0, 0],
        Message::Stream(Stream::EndpointInfo(EndpointInfo {
            version: UmpVersion { major: 1, minor: 1 },
            static_function_blocks: true,
            number_of_function_blocks: function_block::Count::new(3).unwrap().into(),
            protocols: Some(Protocols::Both),
            rx_jr: true,
            tx_jr: true,
        })),
    );
    // M2 only, no JR: bit 9 alone.
    pin(
        [0xF001_0101, 0x2000_0200, 0, 0],
        Message::Stream(Stream::EndpointInfo(EndpointInfo {
            version: UmpVersion { major: 1, minor: 1 },
            static_function_blocks: false,
            number_of_function_blocks: function_block::Count::new(32).unwrap().into(),
            protocols: Some(Protocols::Midi2),
            rx_jr: false,
            tx_jr: false,
        })),
    );
}

/// The Software Revision Level is "typically the version of software or
/// firmware" (§7.1.3, Figure 14, word 4: four 7-bit bytes), one to a byte of the word.
/// Spec: m2-104/7.1.3#2
#[test]
fn a_revision_is_its_four_bytes_in_the_fourth_word() {
    let identity = |bytes: [u8; 4]| IdentityReply {
        manufacturer: ManufacturerId::try_from([0x00, 0x20, 0x6B].map(|b| U7::new(b).unwrap()))
            .unwrap(),
        family_code: U14::from_le_bytes([1, 2]).unwrap(),
        family_member_code: U14::from_le_bytes([3, 4]).unwrap(),
        software_revision_level: SoftwareRevisionLevel::from(
            bytes.map(|byte| U7::new(byte).unwrap()),
        ),
    };
    for (bytes, word) in [
        ([1, 2, 3, 0], 0x0102_0300),
        ([0, 1, 0, 0], 0x0001_0000),
        ([127, 127, 0, 0], 0x7F7F_0000),
        ([1, 2, 3, 4], 0x0102_0304),
    ] {
        let ump = Ump::from(Message::Stream(Stream::DeviceIdentity(identity(bytes))));
        assert_eq!(ump.words()[3], word, "{bytes:?}");
        let Ok(Message::Stream(Stream::DeviceIdentity(read))) = ump.decode() else {
            panic!("{ump} is not a Device Identity");
        };
        assert_eq!(
            read.software_revision_level,
            identity(bytes).software_revision_level
        );
    }
}

/// Spec: m2-104/msg/f/2, m2-104/msg/f/3, m2-104/msg/f/4
#[test]
fn stream_identity_and_name_messages_have_the_spec_words() {
    let seven_bit = |v: [u8; 4]| v.map(|raw| U7::new(raw).unwrap());
    // Figure 14: each id byte is 7 bits in a byte of its own. Manufacturer in
    // word 2 bytes 2-0, family and model in word 3, revision in word 4.
    pin(
        [0xF002_0000, 0x0000_206B, 0x0102_0304, 0x0506_0708],
        Message::Stream(Stream::DeviceIdentity(IdentityReply {
            manufacturer: ManufacturerId::try_from([0x00, 0x20, 0x6B].map(|b| U7::new(b).unwrap()))
                .unwrap(),
            family_code: U14::from_le_bytes([1, 2]).unwrap(),
            family_member_code: U14::from_le_bytes([3, 4]).unwrap(),
            software_revision_level: SoftwareRevisionLevel::from(seven_bit([5, 6, 7, 8])),
        })),
    );
    // Endpoint Name: two bytes in word 1 (15-8, 7-0), then twelve.
    let name = |form: Form, bytes: &[u8; 14]| {
        Message::Stream(Stream::EndpointName(tutti_ump::stream::Packet {
            form,
            bytes: *bytes,
        }))
    };
    pin(
        [0xF003_5475, 0x7474_6900, 0, 0],
        name(Form::Complete, b"Tutti\0\0\0\0\0\0\0\0\0"),
    );
    pin(
        [0xF403_5475, 0x7474_6900, 0, 0],
        name(Form::Start, b"Tutti\0\0\0\0\0\0\0\0\0"),
    );
    pin(
        [0xF803_5475, 0x7474_6900, 0, 0],
        name(Form::Continue, b"Tutti\0\0\0\0\0\0\0\0\0"),
    );
    pin(
        [0xFC03_5475, 0x7474_6900, 0, 0],
        name(Form::End, b"Tutti\0\0\0\0\0\0\0\0\0"),
    );
    pin(
        [0xF004_3132, 0x3334_3536, 0x3738_3930, 0x4142_4344],
        Message::Stream(Stream::ProductInstanceId(tutti_ump::stream::Packet {
            form: Form::Complete,
            bytes: *b"1234567890ABCD",
        })),
    );
}

/// Spec: m2-104/msg/f/5, m2-104/msg/f/6
#[test]
fn stream_configuration_messages_have_the_spec_words() {
    // Figures 18 and 19: protocol in bits 15-8, RXJR bit 1, TXJR bit 0.
    pin(
        [0xF005_0203, 0, 0, 0],
        Message::Stream(Stream::ConfigurationRequest(stream::Configuration {
            protocol: Protocol::Midi2.into(),
            rx_jr: true,
            tx_jr: true,
        })),
    );
    pin(
        [0xF006_0100, 0, 0, 0],
        Message::Stream(Stream::ConfigurationNotification(stream::Configuration {
            protocol: Protocol::Midi1.into(),
            rx_jr: false,
            tx_jr: false,
        })),
    );
    pin(
        [0xF005_0201, 0, 0, 0],
        Message::Stream(Stream::ConfigurationRequest(stream::Configuration {
            protocol: Protocol::Midi2.into(),
            rx_jr: false,
            tx_jr: true,
        })),
    );
}

/// Spec: m2-104/msg/f/10, m2-104/msg/f/11, m2-104/msg/f/12
#[test]
fn stream_function_block_messages_have_the_spec_words() {
    // Figure 20: block number in 15-8, filter in 7-0 (`i` bit 0, `n` bit 1).
    pin(
        [0xF010_FF03, 0, 0, 0],
        Message::Stream(Stream::FunctionBlockDiscovery(FunctionBlockDiscovery {
            block: BlockSelect::All.into(),
            filter: BlockFilter {
                info: true,
                name: true,
            },
        })),
    );
    pin(
        [0xF010_0501, 0, 0, 0],
        Message::Stream(Stream::FunctionBlockDiscovery(FunctionBlockDiscovery {
            block: BlockSelect::One(function_block::Number::new(5).unwrap()).into(),
            filter: BlockFilter {
                info: true,
                name: false,
            },
        })),
    );
    // Figure 22: active bit 15, block 14-8, UI hint 5-4, MIDI 1.0 3-2,
    // direction 1-0; word 2: first group, groups spanned, MIDI-CI version,
    // SysEx 8 streams, a byte each. 0x8000 | 0x0300 | 0x0030 | 0x0008 | 0x0003.
    pin(
        [0xF011_833B, 0x0402_0110, 0, 0],
        Message::Stream(Stream::FunctionBlockInfo(function_block::Info {
            active: true,
            number: function_block::Number::new(3).unwrap().into(),
            direction: function_block::Direction::Bidirectional.into(),
            user_interface_hint: UserInterfaceHint::Both,
            midi1: Some(Midi1Bandwidth::Restricted.into()),
            first_group: Group::new(4).unwrap().into(),
            groups_spanned: GroupsSpanned::new(2).unwrap().into(),
            midi_ci_version: Some(MidiCiVersion::new(1).unwrap().into()),
            max_sysex8_streams: sysex8::MaxStreams::new(16),
        })),
    );
    pin(
        [0xF011_0105, 0x0F10_0000, 0, 0],
        Message::Stream(Stream::FunctionBlockInfo(function_block::Info {
            active: false,
            number: function_block::Number::new(1).unwrap().into(),
            direction: function_block::Direction::Input.into(),
            user_interface_hint: UserInterfaceHint::Unknown,
            midi1: Some(Midi1Bandwidth::Unrestricted.into()),
            first_group: Group::new(15).unwrap().into(),
            groups_spanned: GroupsSpanned::new(16).unwrap().into(),
            midi_ci_version: None,
            max_sysex8_streams: sysex8::MaxStreams::new(0),
        })),
    );
    // Figure 23: block number in 15-8, then thirteen name bytes.
    pin(
        [0xF012_0241, 0x4200_0000, 0, 0],
        Message::Stream(Stream::FunctionBlockName(FunctionBlockNamePacket {
            block: function_block::Number::new(2).unwrap().into(),
            form: Form::Complete,
            bytes: *b"AB\0\0\0\0\0\0\0\0\0\0\0",
        })),
    );
}

// The codec frames a packet and leaves the text to the layer above: Table 14 defines chord type
// 0x1B, a text packet may end inside a multi-byte character, and a Stream text packet keeps the
// bytes it was sent. Each is pinned with words from the figures and tables.
#[test]
fn chord_type_0x1b_is_defined_and_text_packets_keep_their_bytes_whole() {
    let flex = |f| Message::FlexData(numbered_group(6), f);
    // Table 14 defines chord type 0x1B (7 Suspended 4th), as a chord type and
    // as a bass chord type.
    pin(
        [0xD610_0006, 0x031B_0000, 0, 0x7 << 24 | 0x1B << 16],
        flex(Data::Setup(Setup::SetChordName(
            flex::Address::Group,
            SetChordName {
                tonic_sharps_flats: SharpsFlats::Natural.into(),
                chord_tonic_note: Some(Note::C.into()),
                chord_type: ChordType::new(0x1B).unwrap().into(),
                alterations: [
                    no_alteration(),
                    no_alteration(),
                    no_alteration(),
                    no_alteration(),
                ],
                bass: ChordBass {
                    pitch: Some(ChordPitch {
                        sharps_flats: SharpsFlats::Natural.into(),
                        note: Note::G.into(),
                    }),
                    chord_type: ChordType::new(0x1B).unwrap().into(),
                    alterations: [no_alteration(), no_alteration()],
                },
            },
        ))),
    );
    // Text is checked as a whole after reassembly, not per packet: a Start
    // may end inside a character (the euro sign is E2 82 AC) and the Continue
    // begin with its last byte.
    let text = |form, bytes| {
        Message::FlexData(
            numbered_group(6),
            Data::from(flex::Packet {
                address: flex::Address::Group,
                status: flex::Status::Performance(flex::PerformanceStatus::Lyrics),
                form,
                bytes,
            }),
        )
    };
    pin(
        [0xD650_0201, 0x6162_6364, 0x6566_6768, 0x696A_E282],
        text(Form::Start, *b"abcdefghij\xE2\x82"),
    );
    pin(
        [0xD690_0201, 0xAC00_0000, 0, 0],
        text(Form::Continue, *b"\xAC\0\0\0\0\0\0\0\0\0\0\0"),
    );
    // The same for the Stream text messages, whose bytes are kept as sent: a
    // Product Instance Id with a byte outside 32 to 126 is still a packet.
    pin(
        [0xFC04_C3A9, 0x4142_0000, 0, 0],
        Message::Stream(Stream::ProductInstanceId(tutti_ump::stream::Packet {
            form: Form::End,
            bytes: *b"\xC3\xA9AB\0\0\0\0\0\0\0\0\0\0",
        })),
    );
    // A lone End, Start or Continue is a packet of its own, whole messages are
    // for the layer above: the same for SysEx 7 and SysEx 8 (above) and the
    // Stream and Flex text forms (above).
}

// Appendix A, Table 22: every defined Registered Per-Note Controller number,
// as the literal low byte of the first word of a MIDI 2.0 message, group 1,
// channel 2, note 60: 0x4102_3C00 | number.
#[test]
fn registered_per_note_controllers_have_their_appendix_a_numbers() {
    use RegisteredPerNoteController as C;
    let table: [(u32, C); 22] = [
        (1, C::Modulation),
        (2, C::Breath),
        (3, C::Pitch7_25),
        (7, C::Volume),
        (8, C::Balance),
        (10, C::Pan),
        (11, C::Expression),
        (70, C::SoundController1),
        (71, C::SoundController2),
        (72, C::SoundController3),
        (73, C::SoundController4),
        (74, C::SoundController5),
        (75, C::SoundController6),
        (76, C::SoundController7),
        (77, C::SoundController8),
        (78, C::SoundController9),
        (79, C::SoundController10),
        (91, C::Effects1Depth),
        (92, C::Effects2Depth),
        (93, C::Effects3Depth),
        (94, C::Effects4Depth),
        (95, C::Effects5Depth),
    ];
    for (number, controller) in table {
        pin(
            [0x4102_3C00 | number, 5, 0, 0],
            Message::Midi2ChannelVoice(
                addr(1, 2),
                midi2::ChannelVoice::RegisteredPerNoteController {
                    note: NoteNumber::new(60).unwrap(),
                    controller: controller.into(),
                    value: ControlValue::new(5),
                },
            ),
        );
    }
}
