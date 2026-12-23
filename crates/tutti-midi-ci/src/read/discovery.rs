//! The bodies of Discovery, its reply, Inquiry: Endpoint, ACK, NAK and Invalidate MUID.

use tutti_ump::function_block;

use tutti_midi1::U7;
use tutti_midi1::data_types::U28;

use super::field::{array, byte, counted, u7};
use tutti_midi1::device_inquiry::IdentityReply;

use super::{u7_or_default, u7_or_none};
use crate::discovery::{
    Categories, DiscoveryData, ReceivableMaximumSysExMessageSize, ReplyData, ReplyVersion2,
};
use crate::header::Muid;
use crate::management::MessageText;

/// The wire value of no Function Block, `0x7F` (M2-101 §5.6.2: used when the
/// device is not associated with a Function Block, for example on a MIDI 1.0
/// byte stream). [`ReplyVersion2::function_block`] is `None` for it.
pub(crate) const NO_FUNCTION_BLOCK_WIRE: u8 = 0x7F;

fn identity(input: &mut &[u8]) -> Option<IdentityReply> {
    IdentityReply::from_bytes(array(input)?)
}

fn categories(input: &mut &[u8]) -> Option<Categories> {
    Some(Categories::from_bits_truncate(u7(input)?.get()))
}

/// The Receivable Maximum SysEx Message Size: four 7-bit bytes, least
/// significant first (§5.5.3).
fn receivable_maximum_sysex_message_size(
    input: &mut &[u8],
) -> Option<ReceivableMaximumSysExMessageSize> {
    let size = U28::from_le_bytes(array(input)?)?;
    ReceivableMaximumSysExMessageSize::new(size.get())
}

/// A reply's Function Block: `7F` is `None`; 0 to 31 a block; anything else malformed (§5.6.2).
fn function_block(input: &mut &[u8]) -> Option<Option<function_block::Number>> {
    match byte(input)? {
        NO_FUNCTION_BLOCK_WIRE => Some(None),
        number => function_block::Number::new(number).map(Some),
    }
}

fn discovery(input: &mut &[u8]) -> Option<DiscoveryData> {
    Some(DiscoveryData {
        identity: identity(input)?,
        categories: categories(input)?,
        receivable_maximum_sysex_message_size: receivable_maximum_sysex_message_size(input)?,
        output_path_id: u7_or_none(input)?,
    })
}

/// The Version 2 fields of a Reply, or `None` inside when the message ended before them.
fn reply_v2(input: &mut &[u8]) -> Option<Option<ReplyVersion2>> {
    if input.is_empty() {
        return Some(None);
    }
    Some(Some(ReplyVersion2 {
        output_path_id: u7(input)?,
        function_block: function_block(input)?,
    }))
}

fn reply(input: &mut &[u8]) -> Option<ReplyData> {
    Some(ReplyData {
        identity: identity(input)?,
        categories: categories(input)?,
        receivable_maximum_sysex_message_size: receivable_maximum_sysex_message_size(input)?,
        version_2: reply_v2(input)?,
    })
}

/// The body of a Discovery, or `None` when it is malformed.
pub(crate) fn discovery_body(mut body: &[u8]) -> Option<DiscoveryData> {
    discovery(&mut body)
}

/// The body of a Reply to Discovery, or `None` when it is malformed.
pub(crate) fn reply_body(mut body: &[u8]) -> Option<ReplyData> {
    reply(&mut body)
}

/// The text of an ACK or NAK: none for a message that stops before it (one
/// byte is too short for the length, which is how a Version 1 body ends).
fn message(input: &mut &[u8]) -> Option<MessageText> {
    if input.len() <= 1 {
        *input = &[];
        return Some(MessageText::default());
    }
    counted(input).map(MessageText::decode)
}

/// The fields of an ACK or NAK body, in wire order.
pub(crate) struct Status {
    pub(crate) sub_id2: U7,
    pub(crate) status_code: U7,
    pub(crate) status_data: U7,
    pub(crate) details: [U7; 5],
    pub(crate) message: MessageText,
}

/// The five bytes of Status Details.
fn details(input: &mut &[u8]) -> Option<[U7; 5]> {
    Some([
        u7_or_default(input)?,
        u7_or_default(input)?,
        u7_or_default(input)?,
        u7_or_default(input)?,
        u7_or_default(input)?,
    ])
}

fn status(input: &mut &[u8]) -> Option<Status> {
    Some(Status {
        sub_id2: u7_or_default(input)?,
        status_code: u7_or_default(input)?,
        status_data: u7_or_default(input)?,
        details: details(input)?,
        message: message(input)?,
    })
}

/// The body of an ACK or a NAK, or `None` when it is malformed.
pub(crate) fn status_body(mut body: &[u8]) -> Option<Status> {
    status(&mut body)
}

/// The raw Status byte of an Inquiry: Endpoint (Table 9), which may be a reserved
/// value: `None` when it is missing or has its top bit set.
pub(crate) fn endpoint_inquiry_body(mut body: &[u8]) -> Option<u8> {
    u7(&mut body).map(U7::get)
}

/// The Status and Information Data of a Reply to Endpoint (Table 11): the
/// status byte, then a 14-bit length and that many bytes. Bytes after the data are
/// ignored, as after every body.
pub(crate) fn endpoint_reply_body(mut body: &[u8]) -> Option<(u8, &[u8])> {
    let input = &mut body;
    Some((u7(input)?.get(), counted(input)?))
}

/// A Muid, four 7-bit bytes, or `None` (Invalidate MUID's target).
pub(crate) fn target_body(mut body: &[u8]) -> Option<Muid> {
    Muid::from_le_bytes(array(&mut body)?)
}
