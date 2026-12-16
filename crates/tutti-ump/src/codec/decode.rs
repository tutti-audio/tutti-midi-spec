//! `decode`: UMP words to a [`Message`].
//!
//! The bit positions of every message are in this file and in `encode.rs`,
//! written out per message against M2-104 Appendix F and section 7. (`Ump::words` and
//! `Ump::is_note_off` read the message type, status and velocity bits they
//! need, and a test ties them to this decoder.)
//!
//! Reserved bits (the `r` bits and fields marked reserved) are ignored, so a
//! sender that sets them is read as if it had not (section 2.1.3: a receiver does not
//! depend on reserved bits being zero). A reserved *value* in an
//! enumerated or bounded field (a direction of `0b00`, a protocol of `0x03`, a
//! count past its maximum, an attribute type of 4 and up) is kept raw in the
//! field, so the message stays readable and re-encodes exactly. [`Unknown`] is
//! for what cannot be framed: a reserved message type, an undefined status or
//! opcode, a count that does not fit its packet, and a MIDI 1.0 data byte with
//! its high bit set where the figure draws that bit as `0` (System messages,
//! SysEx 7 data), which is part of the byte being 7-bit, not a reserved bit.

use crate::flex::{self, Setup};
use crate::flex::{
    Alteration, BarAccents, ChordBass, ChordPitch, ChordType, Data, KeySharpsFlats, Note,
    SetChordName, SetKeySignature, SetMetronome, SetTempo, SetTimeSignature, SharpsFlats,
};
use crate::function_block;
use crate::function_block::{Midi1Bandwidth, UserInterfaceHint};
use crate::midi2;
use crate::mixed_data_set::{Header, MfrId, Packet, Payload, ValidBytes};
use crate::stream;
use crate::stream::{EndpointDiscovery, FunctionBlockDiscovery, FunctionBlockNamePacket};
use crate::sysex7;
use crate::sysex8;
use crate::{
    stream::BlockFilter, stream::DiscoveryFilter, stream::EndpointInfo, stream::Stream,
    stream::UmpVersion,
};
use tutti_midi1::{device_inquiry::IdentityReply, device_inquiry::SoftwareRevisionLevel};

use crate::Form;
use crate::discovery::Protocols;
use crate::midi2::{Attribute, OtherAttribute, PerNoteManagement, Pitch};
use crate::reserved::MaybeReserved;
use crate::reserved::Reserved;
use crate::utility::{DeltaClockstamp, Jr, Ticks, TicksPerQuarterNote, Timestamp, Utility};
use crate::{Address, Group, Message, Ump, Unknown};
use crate::{midi2::Bank, midi2::BendValue, midi2::ControlValue, midi2::Velocity};
use core::num::NonZeroU16;
use tutti_midi1::data_types::U4;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::system::{self, Common, QuarterFrame, RealTime};
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_midi1::{
    channel_voice::NoteNumber, control_change::ControllerNumber, parameter_number::Nrpn,
    parameter_number::Rpn,
};

impl TryFrom<Ump> for Message {
    type Error = Unknown;

    /// [`Ump::decode`].
    fn try_from(ump: Ump) -> Result<Self, Unknown> {
        ump.decode()
    }
}

impl Ump {
    /// Decodes this packet into the [`Message`] it holds.
    ///
    /// Never panics, whatever the words. The words past the message type's
    /// size are not read.
    ///
    /// # Errors
    ///
    /// Returns [`Unknown`], which holds the packet's words, for a reserved message
    /// type, an undefined status or opcode, a count that does not fit its packet,
    /// a MIDI 1.0 data byte with its high bit set, or a numeric field outside its
    /// bounds that has no reserved form (a Mixed Data Set chunk size or manufacturer
    /// id, a System Exclusive byte count). A reserved value in an enumerated field the
    /// specification defines does not fail: it is kept as
    /// [`reserved::MaybeReserved::Reserved`](crate::reserved::MaybeReserved::Reserved), or as the
    /// reserved variant of its enumeration, and re-encodes unchanged.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::reserved::MaybeReserved;
    /// use tutti_ump::stream::Stream;
    /// use tutti_ump::{Message, Ump};
    ///
    /// // Control Change 7 = 64 on group 0, channel 0.
    /// let packet = Ump::masked([0x20B0_0740, 0, 0, 0]);
    /// assert!(matches!(packet.decode(), Ok(Message::Midi1ChannelVoice(..))));
    ///
    /// // An Endpoint Info message that claims 40 Function Blocks, a count the
    /// // specification reserves (the most is 32): it decodes, keeping the number.
    /// let info = Ump::masked([0xF001_0101, 40 << 24, 0, 0]);
    /// let Ok(Message::Stream(Stream::EndpointInfo(info))) = info.decode() else {
    ///     unreachable!()
    /// };
    /// assert!(matches!(info.number_of_function_blocks, MaybeReserved::Reserved(r) if r.get() == 40));
    ///
    /// // A System Exclusive 7 packet that claims 7 data bytes, one more than a packet
    /// // holds, cannot be framed: the packet comes back in `Unknown`.
    /// let bad = Ump::masked([0x3007_0000, 0, 0, 0]);
    /// assert_eq!(bad.decode().unwrap_err().ump(), bad);
    /// ```
    pub fn decode(self) -> Result<Message, Unknown> {
        let w = self.raw();
        let message = match w[0] >> 28 {
            0x0 => utility(w[0]).map(Message::Utility),
            0x1 => system(w[0]).map(|s| Message::System(group(w[0]), s)),
            0x2 => voice1(w[0]).map(|v| Message::Midi1ChannelVoice(address(w[0]), v)),
            0x3 => sysex7(w).map(|p| Message::SysEx7(group(w[0]), p)),
            0x4 => voice2(w).map(|v| Message::Midi2ChannelVoice(address(w[0]), v)),
            0x5 => data128(w).map(|d| d.into_message(group(w[0]))),
            0xD => flex(w).map(|f| Message::FlexData(group(w[0]), f)),
            0xF => stream(w).map(Message::Stream),
            _ => None,
        };
        message.ok_or(Unknown(self))
    }
}

// The decoder reads the header of a type it already matched, so the Group and
// Channel fields are there: masked, as `Ump::group` and `Ump::address` read them.
fn group(w0: u32) -> Group {
    Group::masked((w0 >> 24) as u8)
}

fn address(w0: u32) -> Address {
    Address {
        group: group(w0),
        channel: MidiChannel::masked((w0 >> 16) as u8),
    }
}

/// Byte `n` of a word, 0 the least significant.
fn byte(w: u32, n: u32) -> u8 {
    (w >> (8 * n)) as u8
}

/// A 7-bit field whose top bit is a reserved `r` bit: ignored.
fn u7(w: u32, n: u32) -> U7 {
    U7::masked(byte(w, n))
}

/// A data byte drawn as `0ddddddd`: refused when the top bit is set.
fn data7(w: u32, n: u32) -> Option<U7> {
    U7::new(byte(w, n))
}

fn note(w: u32, n: u32) -> NoteNumber {
    NoteNumber::masked(byte(w, n))
}

/// The `N` bytes of the packet's sixteen that start at byte `at`, most
/// significant first: the words are big-endian.
fn bytes_at<const N: usize>(w: [u32; 4], at: usize) -> [u8; N] {
    let mut all = [0u8; 16];
    for (chunk, word) in all.as_chunks_mut::<4>().0.iter_mut().zip(w) {
        *chunk = word.to_be_bytes();
    }
    let mut bytes = [0u8; N];
    bytes.copy_from_slice(&all[at..at + N]);
    bytes
}

fn flag(w: u32, bit: u32) -> bool {
    (w >> bit) & 1 == 1
}

/// The Format field at bit `lsb`: 26 in a Stream message, 22 in Flex Data.
fn form(w0: u32, lsb: u32) -> Form {
    Form::from_bits(w0 >> lsb)
}

// ---- Utility ---------------------------------------------------------------

fn utility(w0: u32) -> Option<Utility> {
    let low16 = w0 as u16;
    match (w0 >> 20) & 0xf {
        0x0 => Some(Utility::Noop),
        0x1 => Some(Utility::Jr(Jr::Clock(Timestamp::new(low16)))),
        0x2 => Some(Utility::Jr(Jr::Timestamp(Timestamp::new(low16)))),
        0x3 => Some(match TicksPerQuarterNote::new(low16) {
            Some(ticks) => Utility::DeltaClockstamp(DeltaClockstamp::TicksPerQuarterNote(ticks)),
            None => Utility::DeltaClockstamp(DeltaClockstamp::ReservedTicksPerQuarterNote(
                Reserved::wire(0),
            )),
        }),
        0x4 => Some(Utility::DeltaClockstamp(DeltaClockstamp::Ticks(
            Ticks::masked(w0 & 0xf_ffff),
        ))),
        _ => None,
    }
}

// ---- System ----------------------------------------------------------------

fn system(w0: u32) -> Option<system::Message> {
    match byte(w0, 2) {
        0xF1 => Some(system::Message::Common(Common::QuarterFrame(
            QuarterFrame::from_data(data7(w0, 1)?),
        ))),
        0xF2 => Some(system::Message::Common(Common::SongPositionPointer(
            U14::from_msb_lsb(data7(w0, 0)?, data7(w0, 1)?),
        ))),
        0xF3 => Some(system::Message::Common(Common::SongSelect(data7(w0, 1)?))),
        0xF6 => Some(system::Message::Common(Common::TuneRequest)),
        0xF8 => Some(system::Message::RealTime(RealTime::TimingClock)),
        0xFA => Some(system::Message::RealTime(RealTime::Start)),
        0xFB => Some(system::Message::RealTime(RealTime::Continue)),
        0xFC => Some(system::Message::RealTime(RealTime::Stop)),
        0xFE => Some(system::Message::RealTime(RealTime::ActiveSensing)),
        0xFF => Some(system::Message::RealTime(RealTime::Reset)),
        _ => None,
    }
}

// ---- MIDI 1.0 channel voice ------------------------------------------------

fn voice1(w0: u32) -> Option<tutti_midi1::channel_voice::Message> {
    let d1 = u7(w0, 1);
    let d2 = u7(w0, 0);
    match (w0 >> 20) & 0xf {
        0x8 => Some(tutti_midi1::channel_voice::Message::NoteOff {
            note: note(w0, 1),
            velocity: d2,
        }),
        0x9 => Some(tutti_midi1::channel_voice::Message::NoteOn {
            note: note(w0, 1),
            velocity: d2,
        }),
        0xA => Some(tutti_midi1::channel_voice::Message::PolyphonicKeyPressure {
            note: note(w0, 1),
            pressure: d2,
        }),
        0xB => Some(tutti_midi1::channel_voice::Message::ControlChange {
            controller: ControllerNumber::masked(d1.get()),
            value: d2,
        }),
        0xC => Some(tutti_midi1::channel_voice::Message::ProgramChange(d1)),
        0xD => Some(tutti_midi1::channel_voice::Message::ChannelPressure(d1)),
        0xE => Some(tutti_midi1::channel_voice::Message::PitchBend(
            U14::from_msb_lsb(d2, d1),
        )),
        _ => None,
    }
}

// ---- System Exclusive 7 ----------------------------------------------------

/// The status nibble of a System Exclusive packet: the Format values `0..=3`.
fn sysex_status(nibble: u32) -> Option<Form> {
    (nibble <= 0x3).then(|| form(nibble, 0))
}

fn sysex7(w: [u32; 4]) -> Option<sysex7::Packet> {
    let status = sysex_status((w[0] >> 20) & 0xf)?;
    let len = ((w[0] >> 16) & 0xf) as u8;
    if len > 6 {
        return None;
    }
    let bytes = bytes_at::<6>(w, 2);
    // Bytes past `# of bytes` are reserved; those within it are data.
    sysex7::Packet::new(status, &bytes[..usize::from(len)]).ok()
}

// ---- Data 128 --------------------------------------------------------------

// Message type 0x5 holds two messages, System Exclusive 8 and Mixed Data Set;
// this is the decoder's pick between them, not a public layer.
enum Data128 {
    SysEx8(sysex8::Packet),
    Mds(Packet),
}

impl Data128 {
    fn into_message(self, group: Group) -> Message {
        match self {
            Self::SysEx8(p) => Message::SysEx8(group, p),
            Self::Mds(p) => Message::MixedDataSet(group, p),
        }
    }
}

fn data128(w: [u32; 4]) -> Option<Data128> {
    let low = ((w[0] >> 16) & 0xf) as u8;
    match (w[0] >> 20) & 0xf {
        status @ 0x0..=0x3 => {
            let stream_id = sysex8::StreamId::new(byte(w[0], 1));
            // section 7.8.1 says an End with `# of bytes` 0xF aborts and has all data
            // bytes zero, and is silent on the stream id. Keeping the id (byte 3)
            // is an inference: a sender that zeroes it aborts stream 0.
            if status == 0x3 && low == 0xF {
                return Some(Data128::SysEx8(sysex8::Packet::abort(stream_id)));
            }
            // `# of bytes` counts the stream id: 1 to 14.
            if !(1..=14).contains(&low) {
                return None;
            }
            let bytes = bytes_at::<13>(w, 3);
            let p = sysex8::Packet::new(
                sysex_status(status)?,
                stream_id,
                &bytes[..usize::from(low) - 1],
            )
            .ok()?;
            Some(Data128::SysEx8(p))
        }
        0x8 => Some(Data128::Mds(Packet::Header(Header {
            mds_id: U4::masked(low),
            number_of_valid_bytes: ValidBytes::new(w[0] as u16)?,
            chunks: NonZeroU16::new((w[1] >> 16) as u16),
            number_of_this_chunk: NonZeroU16::new(w[1] as u16),
            manufacturer_id: MfrId::new((w[2] >> 16) as u16)?,
            device_id: w[2] as u16,
            sub_id_1: (w[3] >> 16) as u16,
            sub_id_2: w[3] as u16,
        }))),
        0x9 => Some(Data128::Mds(Packet::Payload(Payload {
            mds_id: U4::masked(low),
            bytes: bytes_at(w, 2),
        }))),
        _ => None,
    }
}

// ---- MIDI 2.0 channel voice ------------------------------------------------

fn attribute(kind: u8, data: u16) -> Attribute {
    match kind {
        // Type 0 carries no data, and the receiver ignores the field (section 7.4.14).
        0x00 => Attribute::NoAttributeData,
        0x01 => Attribute::ManufacturerSpecific(data),
        0x02 => Attribute::ProfileSpecific(data),
        0x03 => Attribute::Pitch7_9(Pitch::from_q7_9(data)),
        _ => Attribute::Other(OtherAttribute::wire(kind, data)),
    }
}

fn voice2(w: [u32; 4]) -> Option<midi2::ChannelVoice> {
    let (w0, data) = (w[0], w[1]);
    let index = byte(w0, 0);
    match (w0 >> 20) & 0xf {
        0x0 => Some(midi2::ChannelVoice::RegisteredPerNoteController {
            note: note(w0, 1),
            controller: MaybeReserved::from_raw(index),
            value: ControlValue::new(data),
        }),
        0x1 => Some(midi2::ChannelVoice::AssignablePerNoteController {
            note: note(w0, 1),
            controller: index,
            value: ControlValue::new(data),
        }),
        0x2 => Some(midi2::ChannelVoice::RegisteredController {
            controller: Rpn::new(u7(w0, 1), u7(w0, 0)),
            value: ControlValue::new(data),
        }),
        0x3 => Some(midi2::ChannelVoice::AssignableController {
            controller: Nrpn::new(u7(w0, 1), u7(w0, 0)),
            value: ControlValue::new(data),
        }),
        0x4 => Some(midi2::ChannelVoice::RelativeRegisteredController {
            controller: Rpn::new(u7(w0, 1), u7(w0, 0)),
            data: data as i32,
        }),
        0x5 => Some(midi2::ChannelVoice::RelativeAssignableController {
            controller: Nrpn::new(u7(w0, 1), u7(w0, 0)),
            data: data as i32,
        }),
        0x6 => Some(midi2::ChannelVoice::PerNotePitchBend {
            note: note(w0, 1),
            value: BendValue::new(data),
        }),
        0x8 => Some(midi2::ChannelVoice::NoteOff {
            note: note(w0, 1),
            velocity: Velocity::new((data >> 16) as u16),
            attribute: attribute(index, data as u16),
        }),
        0x9 => Some(midi2::ChannelVoice::NoteOn {
            note: note(w0, 1),
            velocity: Velocity::new((data >> 16) as u16),
            attribute: attribute(index, data as u16),
        }),
        0xA => Some(midi2::ChannelVoice::PolyPressure {
            note: note(w0, 1),
            value: ControlValue::new(data),
        }),
        0xB => Some(midi2::ChannelVoice::ControlChange {
            controller: ControllerNumber::masked(byte(w0, 1)),
            value: ControlValue::new(data),
        }),
        0xC => Some(midi2::ChannelVoice::ProgramChange {
            program: u7(data, 3),
            bank: flag(w0, 0).then(|| Bank {
                msb: u7(data, 1),
                lsb: u7(data, 0),
            }),
        }),
        0xD => Some(midi2::ChannelVoice::ChannelPressure(ControlValue::new(
            data,
        ))),
        0xE => Some(midi2::ChannelVoice::PitchBend(BendValue::new(data))),
        // D=0 and S=0 has no defined function: it is not a message.
        0xF => PerNoteManagement::from_flags(flag(w0, 1), flag(w0, 0)).map(|management| {
            midi2::ChannelVoice::PerNoteManagement {
                note: note(w0, 1),
                management,
            }
        }),
        _ => None,
    }
}

// ---- Flex Data -------------------------------------------------------------

/// A note letter field: `None` for 0, the letter for 1 to 7, and the raw value
/// for 8 to 15, which are reserved.
fn note_field(nibble: u32) -> Option<MaybeReserved<Note>> {
    match nibble & 0xf {
        0 => None,
        n => Some(MaybeReserved::from_raw(n as u8)),
    }
}

fn sharps_flats_field(nibble: u32) -> MaybeReserved<SharpsFlats> {
    MaybeReserved::from_raw((nibble & 0xf) as u8)
}

fn alteration(nibbles: u32) -> Alteration {
    Alteration {
        alteration_type: MaybeReserved::from_raw(((nibbles >> 4) & 0xf) as u8),
        degree: U4::masked((nibbles & 0xf) as u8),
    }
}

fn flex(w: [u32; 4]) -> Option<Data> {
    let w0 = w[0];
    let (bank, status) = (byte(w0, 1), byte(w0, 0));
    let address = match (w0 >> 20) & 0x3 {
        0 => flex::Address::Channel(MidiChannel::masked(((w0 >> 16) & 0xf) as u8)),
        1 => flex::Address::Group,
        n => flex::Address::Reserved(Reserved::wire(n as u8)),
    };
    // The setup messages are Complete, and the first three Group messages.
    let complete = form(w0, 22) == Form::Complete;
    match (bank, status) {
        (0x00, 0x00) if complete && address == flex::Address::Group => {
            Some(Data::Setup(Setup::SetTempo(SetTempo::new(w[1]))))
        }
        (0x00, 0x01) if complete && address == flex::Address::Group => {
            Some(Data::Setup(Setup::SetTimeSignature(SetTimeSignature {
                numerator: byte(w[1], 3),
                denominator: byte(w[1], 2),
                number_of_32nd_notes: byte(w[1], 1),
            })))
        }
        (0x00, 0x02) if complete && address == flex::Address::Group => {
            let accents = BarAccents::wire([byte(w[1], 2), byte(w[1], 1), byte(w[1], 0)]);
            Some(Data::Setup(Setup::SetMetronome(SetMetronome {
                clocks_per_click: byte(w[1], 3),
                accents,
                subdivision_clicks_1: byte(w[2], 3),
                subdivision_clicks_2: byte(w[2], 2),
            })))
        }
        (0x00, 0x05) if complete => {
            // A signed nibble: `-8` is unknown or non-standard.
            let sharps_flats = ((w[1] >> 28) as i8) << 4 >> 4;
            Some(Data::Setup(Setup::SetKeySignature(
                address,
                SetKeySignature {
                    sharps_flats: KeySharpsFlats::new(sharps_flats),
                    tonic: note_field(w[1] >> 24),
                },
            )))
        }
        (0x00, 0x06) if complete => Some(Data::Setup(Setup::SetChordName(address, chord_name(w)))),
        (0x01, _) => Some(Data::MetadataText(flex::Packet {
            address,
            status: flex::MetadataStatus::from_code(status)?,
            form: form(w0, 22),
            bytes: bytes_at(w, 4),
        })),
        (0x02, _) => Some(Data::PerformanceText(flex::Packet {
            address,
            status: flex::PerformanceStatus::from_code(status)?,
            form: form(w0, 22),
            bytes: bytes_at(w, 4),
        })),
        _ => None,
    }
}

fn chord_name(w: [u32; 4]) -> SetChordName {
    // Bass note `0` is the chord's own tonic (Table 15 asks for sharps/flats
    // `-8` with it, and the accidental is not read).
    let bass_pitch = note_field(w[3] >> 24).map(|letter| ChordPitch {
        sharps_flats: sharps_flats_field(w[3] >> 28),
        note: letter,
    });
    SetChordName {
        tonic_sharps_flats: sharps_flats_field(w[1] >> 28),
        chord_tonic_note: note_field(w[1] >> 24),
        chord_type: MaybeReserved::read(ChordType::new(byte(w[1], 2)), byte(w[1], 2)),
        alterations: [
            alteration(w[1] >> 8),
            alteration(w[1]),
            alteration(w[2] >> 24),
            alteration(w[2] >> 16),
        ],
        bass: ChordBass {
            pitch: bass_pitch,
            chord_type: MaybeReserved::read(ChordType::new(byte(w[3], 2)), byte(w[3], 2)),
            alterations: [alteration(w[3] >> 8), alteration(w[3])],
        },
    }
}

// ---- UMP Stream ------------------------------------------------------------

fn stream(w: [u32; 4]) -> Option<Stream> {
    let w0 = w[0];
    let complete = form(w0, 26) == Form::Complete;
    let version = UmpVersion {
        major: byte(w0, 1),
        minor: byte(w0, 0),
    };
    match (w0 >> 16) & 0x3ff {
        0x00 if complete => Some(Stream::EndpointDiscovery(EndpointDiscovery {
            version,
            filter: DiscoveryFilter {
                endpoint_info: flag(w[1], 0),
                device_identity: flag(w[1], 1),
                endpoint_name: flag(w[1], 2),
                product_instance_id: flag(w[1], 3),
                stream_configuration: flag(w[1], 4),
            },
        })),
        0x01 if complete => Some(Stream::EndpointInfo(EndpointInfo {
            version,
            static_function_blocks: flag(w[1], 31),
            number_of_function_blocks: MaybeReserved::from_raw(byte(w[1], 3) & 0x7f),
            protocols: Protocols::from_bits(flag(w[1], 8), flag(w[1], 9)),
            rx_jr: flag(w[1], 1),
            tx_jr: flag(w[1], 0),
        })),
        0x02 if complete => Some(Stream::DeviceIdentity(IdentityReply {
            manufacturer: ManufacturerId::try_from([u7(w[1], 2), u7(w[1], 1), u7(w[1], 0)]).ok()?,
            family_code: U14::from_msb_lsb(u7(w[2], 2), u7(w[2], 3)),
            family_member_code: U14::from_msb_lsb(u7(w[2], 0), u7(w[2], 1)),
            software_revision_level: SoftwareRevisionLevel::from([
                u7(w[3], 3),
                u7(w[3], 2),
                u7(w[3], 1),
                u7(w[3], 0),
            ]),
        })),
        0x03 => Some(Stream::EndpointName(stream::Packet {
            form: form(w0, 26),
            bytes: bytes_at(w, 2),
        })),
        0x04 => Some(Stream::ProductInstanceId(stream::Packet {
            form: form(w0, 26),
            bytes: bytes_at(w, 2),
        })),
        0x05 if complete => Some(Stream::ConfigurationRequest(stream_config(w0))),
        0x06 if complete => Some(Stream::ConfigurationNotification(stream_config(w0))),
        0x10 if complete => Some(Stream::FunctionBlockDiscovery(FunctionBlockDiscovery {
            block: MaybeReserved::from_raw(byte(w0, 1)),
            filter: BlockFilter {
                info: flag(w0, 0),
                name: flag(w0, 1),
            },
        })),
        0x11 if complete => Some(Stream::FunctionBlockInfo(function_block_info(w0, w[1]))),
        0x12 => Some(Stream::FunctionBlockName(FunctionBlockNamePacket {
            block: MaybeReserved::read(function_block::Number::new(byte(w0, 1)), byte(w0, 1)),
            form: form(w0, 26),
            bytes: bytes_at(w, 3),
        })),
        0x20 if complete => Some(Stream::StartOfClip),
        0x21 if complete => Some(Stream::EndOfClip),
        _ => None,
    }
}

/// The Function Block Info Notification words `w0` and `w1` carry.
pub(crate) fn function_block_info(w0: u32, w1: u32) -> function_block::Info {
    function_block::Info {
        active: flag(w0, 15),
        number: MaybeReserved::from_raw(byte(w0, 1) & 0x7f),
        direction: MaybeReserved::from_raw((w0 & 0x3) as u8),
        user_interface_hint: UserInterfaceHint::masked(w0 >> 4),
        midi1: Midi1Bandwidth::read(((w0 >> 2) & 0x3) as u8),
        first_group: MaybeReserved::from_raw(byte(w1, 3)),
        groups_spanned: MaybeReserved::from_raw(byte(w1, 2)),
        midi_ci_version: crate::function_block::MidiCiVersion::read(byte(w1, 1)),
        max_sysex8_streams: sysex8::MaxStreams::new(byte(w1, 0)),
    }
}

pub(crate) fn stream_config(w0: u32) -> stream::Configuration {
    stream::Configuration {
        protocol: MaybeReserved::from_raw(byte(w0, 1)),
        rx_jr: flag(w0, 1),
        tx_jr: flag(w0, 0),
    }
}
