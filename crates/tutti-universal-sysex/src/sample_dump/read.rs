//! The Sample Dump grammar: the bytes after the Non-Real Time header `7E <device ID>` as a
//! [`Message`] and the checksum byte of a data packet, built from `winnow` combinators.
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

use winnow::Parser;
use winnow::combinator::{alt, fail, peek};
use winnow::token::any;

use tutti_midi1::data_types::U28;
use tutti_midi1::{U7, data_types::DataBytes};

use super::{
    Channels, DataPacket, ExtendedHeader, ExtendedLoopPointTransmission, ExtendedLoopType,
    ExtendedWordNumber, Format, Handshake, HandshakeFlag, Header, LoopNumber,
    LoopPointTransmission, LoopPointsRequest, LoopTarget, LoopType, Message, Name, PACKET_BYTES,
    Period, Rate, Text, WordNumber,
};
use tutti_ump::reserved::MaybeReserved;

use crate::grammar::{Parsed, committed, family, unrecognised};
use crate::read::{ReadResult, u7, u14, u21};
use crate::universal::Checksum;

/// `N` data bytes as one value, least significant first (M1 p.37: "LSB first").
fn little_endian<const N: usize>(input: &mut &[u8]) -> ReadResult<u64> {
    let mut bytes = [U7::MIN; N];
    for byte in &mut bytes {
        *byte = u7.parse_next(input)?;
    }
    // `N` is 1 to 5 at every call, which `DataBytes` carries.
    Ok(DataBytes::from_le_bytes(&bytes).map_or(0, DataBytes::get))
}

fn format(input: &mut &[u8]) -> ReadResult<Format> {
    any.verify_map(Format::new).parse_next(input)
}

fn index(input: &mut &[u8]) -> ReadResult<WordNumber> {
    u21.verify_map(|value| WordNumber::new(value.get()))
        .parse_next(input)
}

fn long_index(input: &mut &[u8]) -> ReadResult<ExtendedWordNumber> {
    little_endian::<5>
        .verify_map(ExtendedWordNumber::new)
        .parse_next(input)
}

/// A loop type: one the table defines, or the reserved byte, kept as read.
fn loop_type(input: &mut &[u8]) -> ReadResult<MaybeReserved<LoopType>> {
    u7.map(|byte| MaybeReserved::from_raw(byte.get()))
        .parse_next(input)
}

fn extended_loop_type(input: &mut &[u8]) -> ReadResult<ExtendedLoopType> {
    any.verify_map(ExtendedLoopType::new).parse_next(input)
}

/// `bb bb`: a loop number, or `7F 7F` for every loop.
fn target(input: &mut &[u8]) -> ReadResult<LoopTarget> {
    u14.map(|raw| LoopNumber::new(raw.get()).map_or(LoopTarget::All, LoopTarget::Loop))
        .parse_next(input)
}

fn rate_part(input: &mut &[u8]) -> ReadResult<U28> {
    little_endian::<4>
        .verify_map(|value| U28::new(u32::try_from(value).ok()?))
        .parse_next(input)
}

fn header(input: &mut &[u8]) -> ReadResult<Header> {
    let (sample, format, period) = (
        u14,
        format,
        u21.verify_map(|value| Period::new(value.get())),
    )
        .parse_next(input)?;
    let (length, loop_start, loop_end, loop_type) =
        (index, index, index, loop_type).parse_next(input)?;
    Ok(Header {
        sample,
        format,
        period,
        length,
        loop_start,
        loop_end,
        loop_type,
    })
}

/// `kk` and 120 bytes, and the checksum that follows them.
fn packet(input: &mut &[u8]) -> ReadResult<(DataPacket, U7)> {
    let number = u7.parse_next(input)?;
    let mut packet = DataPacket::new(number);
    for slot in &mut packet.data {
        *slot = u7.parse_next(input)?;
    }
    let checksum = u7.parse_next(input)?;
    Ok((packet, checksum))
}

fn handshake(input: &mut &[u8]) -> ReadResult<Handshake> {
    let flag = any.verify_map(HandshakeFlag::new).parse_next(input)?;
    let packet = u7.parse_next(input)?;
    Ok(Handshake { flag, packet })
}

fn text(input: &mut &[u8]) -> ReadResult<Text> {
    let length = u7.parse_next(input)?.get();
    let mut text = Text::empty();
    for _ in 0..length {
        let byte = u7.parse_next(input)?;
        if text.0.push_within_capacity(byte).is_err() {
            return fail.parse_next(input);
        }
    }
    Ok(text)
}

fn extended_header(input: &mut &[u8]) -> ReadResult<ExtendedHeader> {
    let (sample, format, integer, fraction) =
        (u14, format, rate_part, rate_part).parse_next(input)?;
    let (length, loop_start, loop_end) = (long_index, long_index, long_index).parse_next(input)?;
    let (loop_type, channels) =
        (extended_loop_type, any.verify_map(Channels::new)).parse_next(input)?;
    Ok(ExtendedHeader {
        sample,
        format,
        rate: Rate { integer, fraction },
        length,
        loop_start,
        loop_end,
        loop_type,
        channels,
    })
}

/// The body of an extension, `05` and its sub-ID#2 `sub`; `None` when it is none of the extensions.
fn extension(input: &mut &[u8], sub: u8) -> ReadResult<Option<Message>> {
    Ok(Some(match sub {
        0x01 => {
            let (sample, target, loop_type, start, end) =
                (u14, target, loop_type, index, index).parse_next(input)?;
            Message::LoopPointTransmission(LoopPointTransmission {
                sample,
                target,
                loop_type,
                start,
                end,
            })
        }
        0x02 => {
            let (sample, target) = (u14, target).parse_next(input)?;
            Message::LoopPointsRequest(LoopPointsRequest { sample, target })
        }
        0x03 => {
            let sample = u14.parse_next(input)?;
            let (tag, name) = (text, text).parse_next(input)?;
            Message::Name(Name {
                sample,
                language_tag: tag,
                name,
            })
        }
        0x04 => Message::NameRequest(u14.parse_next(input)?),
        0x05 => Message::ExtendedHeader(extended_header.parse_next(input)?),
        0x06 => {
            let (sample, target, loop_type, start, end) =
                (u14, target, extended_loop_type, long_index, long_index).parse_next(input)?;
            Message::ExtendedLoopPoint(ExtendedLoopPointTransmission {
                sample,
                target,
                loop_type,
                start,
                end,
            })
        }
        0x07 => {
            let (sample, target) = (u14, target).parse_next(input)?;
            Message::ExtendedLoopRequest(LoopPointsRequest { sample, target })
        }
        _ => return Ok(None),
    }))
}

/// The messages of sub-ID#1 `01` to `03` and the handshaking flags `7B` to `7F`.
fn plain(input: &mut &[u8]) -> ReadResult<Parsed<Message>> {
    let first = peek(any).parse_next(input)?;
    if !matches!(first, 0x01..=0x03 | 0x7B..=0x7F) {
        return unrecognised();
    }
    committed(plain_body(input, first))
}

fn plain_body(input: &mut &[u8], first: u8) -> ReadResult<Parsed<Message>> {
    if let 0x01..=0x03 = first {
        any.parse_next(input)?;
    }
    Ok(match first {
        0x01 => Parsed::unchecked(Message::DumpHeader(header.parse_next(input)?)),
        0x02 => {
            let (packet, checksum) = packet.parse_next(input)?;
            Parsed::checked(Message::DataPacket(packet), Checksum::Xor(checksum))
        }
        0x03 => Parsed::unchecked(Message::DumpRequest(u14.parse_next(input)?)),
        _ => Parsed::unchecked(Message::Handshake(handshake.parse_next(input)?)),
    })
}

/// What a Sample Dump message read, and the checksum byte it carried if it has one to check.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Parsed<Message>> {
    alt((
        plain,
        family(0x05, |input, sub| {
            Ok(extension(input, sub)?.map(Parsed::unchecked))
        }),
    ))
    .parse_next(input)
}

const _: () = assert!(PACKET_BYTES == 120);
