//! The bodies of the Profile Configuration messages.

use alloc::vec::Vec;

use tutti_midi1::U14;
use tutti_midi1::data_types::U28;

use super::field::{array, counted, take, u7, u14};

use crate::header::Header;
use crate::profile_configuration::details::InquiryTarget;
use crate::profile_configuration::id;
use crate::profile_configuration::{self, Lists};
use crate::seven_bit::SevenBitData;

/// A Profile Id: five bytes (Table 19), each 7-bit, a one-byte manufacturer id
/// followed by two zeroes.
fn profile_id(input: &mut &[u8]) -> Option<id::Id> {
    id::Id::from_bytes(array(input)?)
}

/// A count of Channels, a 14-bit field.
fn channels(input: &mut &[u8]) -> Option<profile_configuration::NumberOfChannels> {
    u14(input).map(profile_configuration::NumberOfChannels::from)
}

/// A count of Profile Ids and that many.
fn profile_list(input: &mut &[u8]) -> Option<Vec<id::Id>> {
    let count = u14(input)?;
    let bytes = take(input, usize::from(count.get()).checked_mul(5)?)?;
    // `take` gave exactly `count * 5` bytes, so there is no remainder.
    bytes
        .as_chunks::<5>()
        .0
        .iter()
        .map(|id| id::Id::from_bytes(*id))
        .collect()
}

/// The two lists of a Reply to Profile Inquiry, or `None` when malformed.
pub(crate) fn profile_reply_body(mut body: &[u8]) -> Option<Lists> {
    let input = &mut body;
    let enabled = profile_list(input)?;
    let disabled = profile_list(input)?;
    Some(Lists::new(
        profile_configuration::List::new(enabled)?,
        profile_configuration::List::new(disabled)?,
    ))
}

/// A Profile Id alone (Added, Removed, and Set Off, whose reserved field is
/// ignored), or `None` when malformed.
pub(crate) fn profile_body(mut body: &[u8]) -> Option<id::Id> {
    profile_id(&mut body)
}

/// A Profile Id and the Channel count after it: 0 where the body ends at the
/// Profile Id, read in full when there. The caller keeps the count only for a
/// version that has the field (§5.3).
pub(crate) fn profile_with_count_body(
    mut body: &[u8],
) -> Option<(id::Id, profile_configuration::NumberOfChannels)> {
    let input = &mut body;
    let profile = profile_id(input)?;
    let count = if input.is_empty() {
        profile_configuration::NumberOfChannels::BY_ADDRESS
    } else {
        channels(input)?
    };
    Some((profile, count))
}

/// A Profile Id and its Number of Channels as `header`'s version has it, or `None`
/// when malformed or when a Group or Function Block address carries a count other
/// than 0 (§7.8, §7.10, §7.11 notes). The body is checked whatever the version
/// is; a Version 1 message keeps no count.
pub(crate) fn counted_body(
    header: Header,
    body: &[u8],
) -> Option<(Option<profile_configuration::NumberOfChannels>, id::Id)> {
    let (profile, channels) = profile_with_count_body(body)?;
    let target = profile_configuration::Destination::from_wire(header.device_id, channels).ok()?;
    Some((
        profile_configuration::has_channels(header.message_format_version)
            .then(|| target.channels()),
        profile,
    ))
}

/// The Profile Id and Inquiry Target of a Profile Details Inquiry.
pub(crate) fn details_inquiry_body(mut body: &[u8]) -> Option<(id::Id, InquiryTarget)> {
    let input = &mut body;
    Some((profile_id(input)?, InquiryTarget::new(u7(input)?)))
}

/// The Profile Id, target and data of a Reply to Profile Details Inquiry.
pub(crate) fn details_reply_body(
    mut body: &[u8],
) -> Option<(id::Id, InquiryTarget, SevenBitData<U14>)> {
    let input = &mut body;
    let profile = profile_id(input)?;
    let target = InquiryTarget::new(u7(input)?);
    let data = SevenBitData::<U14>::try_from(counted(input)?.to_vec()).ok()?;
    Some((profile, target, data))
}

/// The Profile Id and data of Profile Specific Data: a 28-bit length, four 7-bit
/// bytes, least significant first.
pub(crate) fn specific_data_body(mut body: &[u8]) -> Option<(id::Id, SevenBitData<U28>)> {
    let input = &mut body;
    let profile = profile_id(input)?;
    let len = usize::try_from(U28::from_le_bytes(array(input)?)?.get()).ok()?;
    let data = SevenBitData::<U28>::try_from(take(input, len)?.to_vec()).ok()?;
    Some((profile, data))
}
