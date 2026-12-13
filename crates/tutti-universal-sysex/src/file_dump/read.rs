//! The File Dump grammar: the bytes after the Non-Real Time header `7E <device ID>` as a
//! [`Message`] and the checksum byte of a data packet, built from `winnow` combinators.
//!
//! ```text
//! file_dump := 07 ( 01 ss type le4 name          -- Header
//!                 | 02 u7 count u7{count+1} u7   -- Data Packet, then checksum
//!                 | 03 ss type name )            -- Request
//! ss        := u7(00..=7E)                       -- the source, never the all-call
//! type      := u7{4}
//! name      := ( 20..=7E )*                      -- to the end of the message
//! ```

use winnow::Parser;
use winnow::combinator::fail;
use winnow::token::{any, take_while};

use tutti_midi1::U7;

use super::group;
use super::{
    DataPacket, FILE_NAME_MAX_BYTES, FILE_PACKET_MAX_BYTES, Header, Message, Name, Request, Type,
};
use crate::Checksum;
use crate::DeviceId;
use crate::grammar::{Parsed, family};
use crate::inline_list::InlineList;
use crate::read::{Res, u7, u28};

/// The source device id: any but the all-call.
fn source(input: &mut &[u8]) -> Res<DeviceId> {
    any.verify_map(DeviceId::new).parse_next(input)
}

fn file_type(input: &mut &[u8]) -> Res<Type> {
    (u7, u7, u7, u7)
        .map(|(a, b, c, d)| Type::new([a, b, c, d]))
        .parse_next(input)
}

/// The rest of the message as a name, printable and within the crate's bound.
fn name(input: &mut &[u8]) -> Res<Name> {
    take_while(0..=FILE_NAME_MAX_BYTES, |byte: u8| {
        (0x20..=0x7E).contains(&byte)
    })
    .verify_map(|bytes: &[u8]| Name::from_bytes(bytes).ok())
    .parse_next(input)
}

fn header(input: &mut &[u8]) -> Res<Header> {
    let (source, file_type, length, name) = (source, file_type, u28, name).parse_next(input)?;
    Ok(Header {
        source,
        file_type,
        length,
        name,
    })
}

fn request(input: &mut &[u8]) -> Res<Request> {
    let (source, file_type, name) = (source, file_type, name).parse_next(input)?;
    Ok(Request {
        source,
        file_type,
        name,
    })
}

/// The stored bytes of `encoded`: each group of up to eight is a byte of sign bits (the first
/// file byte's in bit 6) and the low seven bits of up to seven bytes. A group of the sign byte
/// alone holds no byte and is no group.
fn decode(encoded: &[u8]) -> Option<InlineList<u8, FILE_PACKET_MAX_BYTES>> {
    let mut data = InlineList::new();
    for group in encoded.chunks(8) {
        let (&signs, low) = group.split_first()?;
        if low.is_empty() {
            return None;
        }
        let signs = U7::new(signs)?;
        for (place, &byte) in low.iter().enumerate() {
            data.push_within_capacity(group::file_byte(signs, place, U7::new(byte)?))
                .ok()?;
        }
    }
    Some(data)
}

/// `kk cc`, the `cc + 1` encoded bytes, and the checksum that follows them.
fn packet(input: &mut &[u8]) -> Res<(DataPacket, U7)> {
    let (number, count) = (u7, u7).parse_next(input)?;
    let encoded = winnow::token::take(usize::from(count.get()) + 1).parse_next(input)?;
    let Some(data) = decode(encoded) else {
        return fail.parse_next(input);
    };
    let checksum = u7.parse_next(input)?;
    Ok((DataPacket { number, data }, checksum))
}

/// What a File Dump message read, and the checksum byte it carried if it has one to check.
pub(crate) fn parse(input: &mut &[u8]) -> Res<Parsed<Message>> {
    family(0x07, |input, sub| {
        Ok(Some(match sub {
            0x01 => Parsed::unchecked(Message::Header(header.parse_next(input)?)),
            0x02 => {
                let (packet, checksum) = packet.parse_next(input)?;
                Parsed::checked(Message::Packet(packet), Checksum::Xor(checksum))
            }
            0x03 => Parsed::unchecked(Message::Request(request.parse_next(input)?)),
            _ => return Ok(None),
        }))
    })
    .parse_next(input)
}
