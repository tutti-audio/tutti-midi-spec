//! The File Dump grammar: the bytes after the Non-Real Time header `7E <device ID>` as a
//! [`Message`] and the checksum byte of a data packet.
//!
//! ```text
//! file_dump := 07 ( 01 ss type le4 name          -- Header
//!                 | 02 u7 count u7{count+1} u7   -- Data Packet, then checksum
//!                 | 03 ss type name )            -- Request
//! ss        := u7(00..=7E)                       -- the source, never the all-call
//! type      := u7{4}
//! name      := ( 20..=7E )*                      -- to the end of the message
//! ```

use tutti_midi1::U7;
use tutti_midi1::sysex::eight_bit;

use super::{DataPacket, Header, Message, NAME_MAX_BYTES, Name, PACKET_MAX_BYTES, Request, Type};
use crate::DeviceId;
use crate::grammar::Parsed;
use crate::inline_list::InlineList;
use crate::read::{ReadResult, field, take, u7, u7s, u28};
use crate::universal::{Checksum, MalformedError};

/// The source device id: any but the all-call.
fn source(input: &mut &[u8]) -> ReadResult<DeviceId> {
    field(input, DeviceId::new)
}

fn file_type(input: &mut &[u8]) -> ReadResult<Type> {
    Ok(Type::new(u7s(input)?))
}

/// The rest of the message as a name, printable and within the crate's bound.
fn name(input: &mut &[u8]) -> ReadResult<Name> {
    let len = input
        .iter()
        .take(NAME_MAX_BYTES)
        .take_while(|&&byte| (0x20..=0x7E).contains(&byte))
        .count();
    Name::from_bytes(take(input, len)?).map_err(|_| MalformedError::Field)
}

fn header(input: &mut &[u8]) -> ReadResult<Header> {
    Ok(Header {
        source: source(input)?,
        file_type: file_type(input)?,
        length: u28(input)?,
        name: name(input)?,
    })
}

fn request(input: &mut &[u8]) -> ReadResult<Request> {
    Ok(Request {
        source: source(input)?,
        file_type: file_type(input)?,
        name: name(input)?,
    })
}

/// The stored bytes of `encoded`.
fn decode(encoded: &[u8]) -> Option<InlineList<u8, PACKET_MAX_BYTES>> {
    let mut data = InlineList::new();
    for byte in eight_bit::decode(encoded)? {
        data.push_within_capacity(byte).ok()?;
    }
    Some(data)
}

/// `kk cc`, the `cc + 1` encoded bytes, and the checksum that follows them.
fn packet(input: &mut &[u8]) -> ReadResult<(DataPacket, U7)> {
    let [number, count] = u7s(input)?;
    let encoded = take(input, usize::from(count.get()) + 1)?;
    let data = decode(encoded).ok_or(MalformedError::Field)?;
    Ok((DataPacket { number, data }, u7(input)?))
}

/// After `07`: the sub-ID#2 and its message, and the checksum byte it carried if it has one to
/// check.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Option<Parsed<Message>>> {
    Ok(Some(match u7(input)?.get() {
        0x01 => Parsed::unchecked(Message::Header(header(input)?)),
        0x02 => {
            let (packet, checksum) = packet(input)?;
            Parsed::checked(Message::DataPacket(packet), Checksum::Xor(checksum))
        }
        0x03 => Parsed::unchecked(Message::Request(request(input)?)),
        _ => return Ok(None),
    }))
}
