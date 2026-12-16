//! The bodies of Discovery, its reply, Inquiry: Endpoint, ACK, NAK and Invalidate MUID.

use tutti_ump::function_block;
use winnow::Parser;
use winnow::combinator::{alt, cut_err, eof, seq};
use winnow::token::{any, literal, take};

use tutti_midi1::data_types::U28;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{U7, U14};

use super::field::{Res, u7, u14};
use tutti_midi1::{device_inquiry::IdentityReply, device_inquiry::SoftwareRevisionLevel};

use super::{u7_or_default, u7_or_none, wire4};
use crate::discovery::{
    Categories, DiscoveryData, ReceivableMaximumSysExMessageSize, ReplyData, ReplyVersion2,
};
use crate::header::Muid;
use crate::management::MessageText;

/// The wire value of no Function Block, `0x7F` (M2-101 §5.6.2: used when the
/// device is not associated with a Function Block, for example on a MIDI 1.0
/// byte stream). [`ReplyVersion2::function_block`] is `None` for it.
pub(crate) const NO_FUNCTION_BLOCK_WIRE: u8 = 0x7F;

/// The three-byte manufacturer id.
fn manufacturer(input: &mut &[u8]) -> Res<ManufacturerId> {
    (u7, u7, u7)
        .verify_map(|(a, b, c)| ManufacturerId::try_from([a, b, c]).ok())
        .parse_next(input)
}

fn identity(input: &mut &[u8]) -> Res<IdentityReply> {
    seq!(IdentityReply {
        manufacturer: manufacturer,
        family_code: (u7, u7).map(|(lsb, msb)| U14::from_msb_lsb(msb, lsb)),
        family_member_code: (u7, u7).map(|(lsb, msb)| U14::from_msb_lsb(msb, lsb)),
        software_revision_level: (u7, u7, u7, u7)
            .map(|(a, b, c, d)| SoftwareRevisionLevel::from([a, b, c, d])),
    })
    .parse_next(input)
}

/// The Receivable Maximum SysEx Message Size: four 7-bit bytes, least
/// significant first (§5.5.3).
fn receivable_maximum_sysex_message_size(
    input: &mut &[u8],
) -> Res<ReceivableMaximumSysExMessageSize> {
    (u7, u7, u7, u7)
        .verify_map(|(a, b, c, d)| {
            let size = U28::from_le_bytes([a, b, c, d].map(U7::get))?;
            ReceivableMaximumSysExMessageSize::new(size.get())
        })
        .parse_next(input)
}

/// A reply's Function Block: `7F` is `None`; 0 to 31 a block; anything else malformed (§5.6.2).
fn function_block(input: &mut &[u8]) -> Res<Option<function_block::Number>> {
    alt((
        literal(NO_FUNCTION_BLOCK_WIRE).value(None),
        any.verify_map(function_block::Number::new).map(Some),
    ))
    .parse_next(input)
}

fn discovery(input: &mut &[u8]) -> Res<DiscoveryData> {
    seq!(DiscoveryData {
        identity: identity,
        categories: u7.map(|c| Categories::from_bits_truncate(c.get())),
        receivable_maximum_sysex_message_size: receivable_maximum_sysex_message_size,
        output_path_id: u7_or_none,
    })
    .parse_next(input)
}

/// The Version 2 fields of a Reply, or `None` when the message ended before them.
fn reply_v2(input: &mut &[u8]) -> Res<Option<ReplyVersion2>> {
    alt((
        eof.value(None),
        seq!(ReplyVersion2 {
            output_path_id: u7,
            function_block: function_block,
        })
        .map(Some),
    ))
    .parse_next(input)
}

fn reply(input: &mut &[u8]) -> Res<ReplyData> {
    seq!(ReplyData {
        identity: identity,
        categories: u7.map(|c| Categories::from_bits_truncate(c.get())),
        receivable_maximum_sysex_message_size: receivable_maximum_sysex_message_size,
        version_2: reply_v2,
    })
    .parse_next(input)
}

/// The body of a Discovery, or `None` when it is malformed.
pub(crate) fn discovery_body(mut body: &[u8]) -> Option<DiscoveryData> {
    discovery(&mut body).ok()
}

/// The body of a Reply to Discovery, or `None` when it is malformed.
pub(crate) fn reply_body(mut body: &[u8]) -> Option<ReplyData> {
    reply(&mut body).ok()
}

/// A Message Length and that many bytes of text; the length is 14 bits.
fn text(input: &mut &[u8]) -> Res<MessageText> {
    u14.flat_map(|len| take(usize::from(len.get())))
        .map(MessageText::decode)
        .parse_next(input)
}

/// The text of an ACK or NAK: none for a message that stops before it (one
/// byte is too short for the length, which is how a Version 1 body ends).
fn message(input: &mut &[u8]) -> Res<MessageText> {
    alt((
        eof.value(MessageText::default()),
        (any, eof).value(MessageText::default()),
        cut_err(text),
    ))
    .parse_next(input)
}

/// The fields of an ACK or NAK body, in wire order.
pub(crate) struct Status {
    pub(crate) sub_id2: U7,
    pub(crate) status_code: U7,
    pub(crate) status_data: U7,
    pub(crate) details: [U7; 5],
    pub(crate) message: MessageText,
}

fn status(input: &mut &[u8]) -> Res<Status> {
    seq!(Status {
        sub_id2: u7_or_default,
        status_code: u7_or_default,
        status_data: u7_or_default,
        details: (
            u7_or_default,
            u7_or_default,
            u7_or_default,
            u7_or_default,
            u7_or_default
        )
            .map(|(a, b, c, d, e)| [a, b, c, d, e]),
        message: message,
    })
    .parse_next(input)
}

/// The body of an ACK or a NAK, or `None` when it is malformed.
pub(crate) fn status_body(mut body: &[u8]) -> Option<Status> {
    status(&mut body).ok()
}

/// The raw Status byte of an Inquiry: Endpoint (Table 9), which may be a reserved
/// value: `None` when it is missing or has its top bit set.
pub(crate) fn endpoint_inquiry_body(mut body: &[u8]) -> Option<u8> {
    u7.map(U7::get).parse_next(&mut body).ok()
}

/// The Status and Information Data of a Reply to Endpoint (Table 11): the
/// status byte, then a 14-bit length and that many bytes. Bytes after the data are
/// ignored, as after every body.
pub(crate) fn endpoint_reply_body(mut body: &[u8]) -> Option<(u8, &[u8])> {
    (
        u7.map(U7::get),
        u14.flat_map(|len| take(usize::from(len.get()))),
    )
        .parse_next(&mut body)
        .ok()
}

/// A Muid, four 7-bit bytes, or `None` (Invalidate MUID's target).
pub(crate) fn target_body(mut body: &[u8]) -> Option<Muid> {
    wire4
        .verify_map(Muid::from_le_bytes)
        .parse_next(&mut body)
        .ok()
}
