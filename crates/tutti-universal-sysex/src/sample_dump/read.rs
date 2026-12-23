//! The Sample Dump grammar: the bytes after the Non-Real Time header `7E <device ID>` as a
//! [`Message`] and the checksum byte of a data packet.
//!
//! ```text
//! sample_dump := 01 u14 fmt le3 le3 le3 le3 loop_type             -- Dump Header
//!              | 02 u7 u7{120} u7                                  -- Data Packet, then checksum
//!              | 03 u14                                            -- Dump Request
//!              | 7B..7F u7                                         -- handshake
//!              | 05 ( 01 u14 target loop_type le3 le3              -- loop point
//!                   | 02 u14 target                                -- loop request
//!                   | 03 u14 u7 u7{tt} u7 u7{nn}                   -- sample name
//!                   | 04 u14                                       -- name request
//!                   | 05 u14 fmt le4 le4 le5 le5 le5 ext_type ch   -- extended header
//!                   | 06 u14 target ext_type le5 le5               -- extended loop point
//!                   | 07 u14 target )                              -- extended loop request
//! target      := u14                                               -- 3FFF is all loops
//! leN         := N * u7, least significant first
//! ```

use tutti_midi1::{U7, data_types::DataBytes};

use super::{
    Channels, DataPacket, ExtendedHeader, ExtendedLoopPointTransmission, ExtendedLoopType,
    ExtendedWordNumber, Format, Handshake, HandshakeFlag, Header, LoopNumber,
    LoopPointTransmission, LoopPointsRequest, LoopTarget, LoopType, Message, Name, PACKET_BYTES,
    Period, Rate, Text, WordNumber,
};
use tutti_ump::reserved::MaybeReserved;

use crate::grammar::Parsed;
use crate::read::{ReadResult, field, u7, u7s, u14, u21, u28};
use crate::universal::{Checksum, MalformedError};

/// `N` data bytes as one value, least significant first (M1 p.37: "LSB first").
fn little_endian<const N: usize>(input: &mut &[u8]) -> ReadResult<u64> {
    // `N` is 1 to 5 at every call, which `DataBytes` carries.
    Ok(DataBytes::from_le_bytes(&u7s::<N>(input)?).map_or(0, DataBytes::get))
}

fn format(input: &mut &[u8]) -> ReadResult<Format> {
    field(input, Format::new)
}

fn index(input: &mut &[u8]) -> ReadResult<WordNumber> {
    WordNumber::new(u21(input)?.get()).ok_or(MalformedError::Field)
}

fn long_index(input: &mut &[u8]) -> ReadResult<ExtendedWordNumber> {
    ExtendedWordNumber::new(little_endian::<5>(input)?).ok_or(MalformedError::Field)
}

fn period(input: &mut &[u8]) -> ReadResult<Period> {
    Period::new(u21(input)?.get()).ok_or(MalformedError::Field)
}

/// A loop type: one the table defines, or the reserved byte, kept as read.
fn loop_type(input: &mut &[u8]) -> ReadResult<MaybeReserved<LoopType>> {
    Ok(MaybeReserved::from_raw(u7(input)?.get()))
}

fn extended_loop_type(input: &mut &[u8]) -> ReadResult<ExtendedLoopType> {
    field(input, ExtendedLoopType::new)
}

/// `bb bb`: a loop number, or `7F 7F` for every loop.
fn target(input: &mut &[u8]) -> ReadResult<LoopTarget> {
    let raw = u14(input)?.get();
    Ok(LoopNumber::new(raw).map_or(LoopTarget::All, LoopTarget::Loop))
}

fn header(input: &mut &[u8]) -> ReadResult<Header> {
    Ok(Header {
        sample: u14(input)?,
        format: format(input)?,
        period: period(input)?,
        length: index(input)?,
        loop_start: index(input)?,
        loop_end: index(input)?,
        loop_type: loop_type(input)?,
    })
}

/// `kk` and 120 bytes, and the checksum that follows them.
fn packet(input: &mut &[u8]) -> ReadResult<(DataPacket, U7)> {
    let mut packet = DataPacket::new(u7(input)?);
    for slot in &mut packet.data {
        *slot = u7(input)?;
    }
    Ok((packet, u7(input)?))
}

fn text(input: &mut &[u8]) -> ReadResult<Text> {
    let length = u7(input)?.get();
    let mut text = Text::empty();
    for _ in 0..length {
        text.0
            .push_within_capacity(u7(input)?)
            .map_err(|_| MalformedError::Field)?;
    }
    Ok(text)
}

fn extended_header(input: &mut &[u8]) -> ReadResult<ExtendedHeader> {
    Ok(ExtendedHeader {
        sample: u14(input)?,
        format: format(input)?,
        rate: Rate {
            integer: u28(input)?,
            fraction: u28(input)?,
        },
        length: long_index(input)?,
        loop_start: long_index(input)?,
        loop_end: long_index(input)?,
        loop_type: extended_loop_type(input)?,
        channels: field(input, Channels::new)?,
    })
}

fn loop_points_request(input: &mut &[u8]) -> ReadResult<LoopPointsRequest> {
    Ok(LoopPointsRequest {
        sample: u14(input)?,
        target: target(input)?,
    })
}

/// After `05` (the extensions): the sub-ID#2 and its message; `None` when it is none of them.
pub(crate) fn parse_extension(input: &mut &[u8]) -> ReadResult<Option<Parsed<Message>>> {
    Ok(Some(Parsed::unchecked(match u7(input)?.get() {
        0x01 => Message::LoopPointTransmission(LoopPointTransmission {
            sample: u14(input)?,
            target: target(input)?,
            loop_type: loop_type(input)?,
            start: index(input)?,
            end: index(input)?,
        }),
        0x02 => Message::LoopPointsRequest(loop_points_request(input)?),
        0x03 => Message::Name(Name {
            sample: u14(input)?,
            language_tag: text(input)?,
            name: text(input)?,
        }),
        0x04 => Message::NameRequest(u14(input)?),
        0x05 => Message::ExtendedHeader(extended_header(input)?),
        0x06 => Message::ExtendedLoopPoint(ExtendedLoopPointTransmission {
            sample: u14(input)?,
            target: target(input)?,
            loop_type: extended_loop_type(input)?,
            start: long_index(input)?,
            end: long_index(input)?,
        }),
        0x07 => Message::ExtendedLoopRequest(loop_points_request(input)?),
        _ => return Ok(None),
    })))
}

/// After the sub-ID#1 `first`, one of `01` to `03` or a handshaking flag `7B` to `7F`: the
/// message it names, and the checksum byte it carried if it has one to check.
pub(crate) fn parse(input: &mut &[u8], first: u8) -> ReadResult<Parsed<Message>> {
    Ok(match first {
        0x01 => Parsed::unchecked(Message::DumpHeader(header(input)?)),
        0x02 => {
            let (packet, checksum) = packet(input)?;
            Parsed::checked(Message::DataPacket(packet), Checksum::Xor(checksum))
        }
        0x03 => Parsed::unchecked(Message::DumpRequest(u14(input)?)),
        _ => Parsed::unchecked(Message::Handshake(Handshake {
            flag: HandshakeFlag::new(first).ok_or(MalformedError::Field)?,
            packet: u7(input)?,
        })),
    })
}

const _: () = assert!(PACKET_BYTES == 120);
