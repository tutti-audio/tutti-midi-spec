//! The bodies of the Profile Configuration messages.

use winnow::Parser;
use winnow::combinator::{alt, eof};
use winnow::token::take;

use tutti_midi1::U14;
use tutti_midi1::U28;

use super::field::{Res, u7, u14};

use super::wire4;
use crate::{
    CiHeader, InquiryTarget, ProfileChannels, ProfileFormat, ProfileId, ProfileList, ProfileLists,
    SevenBitData,
};

/// A Profile Id: five bytes (Table 19), each 7-bit, a one-byte manufacturer id
/// followed by two zeroes.
fn profile_id(input: &mut &[u8]) -> Res<ProfileId> {
    take(5usize)
        .verify_map(|bytes: &[u8]| ProfileId::from_bytes(bytes.try_into().ok()?))
        .parse_next(input)
}

/// A count of Channels, a 14-bit field.
fn channels(input: &mut &[u8]) -> Res<ProfileChannels> {
    u14.map(ProfileChannels::from).parse_next(input)
}

/// A count of Profile Ids and that many.
fn profile_list(input: &mut &[u8]) -> Res<Vec<ProfileId>> {
    u14.flat_map(|count| take(usize::from(count.get()) * 5))
        .verify_map(|bytes: &[u8]| {
            // `take` gave exactly `count * 5` bytes.
            bytes
                .as_chunks::<5>()
                .0
                .iter()
                .map(|id| ProfileId::from_bytes(*id))
                .collect::<Option<Vec<_>>>()
        })
        .parse_next(input)
}

/// The two lists of a Reply to Profile Inquiry, or `None` when malformed.
pub(crate) fn profile_reply_body(mut body: &[u8]) -> Option<ProfileLists> {
    (profile_list, profile_list)
        .verify_map(|(enabled, disabled)| {
            Some(ProfileLists::new(
                ProfileList::new(enabled)?,
                ProfileList::new(disabled)?,
            ))
        })
        .parse_next(&mut body)
        .ok()
}

/// A Profile Id alone (Added, Removed, and Set Off, whose reserved field is
/// ignored), or `None` when malformed.
pub(crate) fn profile_body(mut body: &[u8]) -> Option<ProfileId> {
    profile_id.parse_next(&mut body).ok()
}

/// A Profile Id and the Channel count after it: 0 where the body ends at the
/// Profile Id, read in full when there. The caller keeps the count only for a
/// version that has the field (§5.3).
pub(crate) fn profile_with_count_body(mut body: &[u8]) -> Option<(ProfileId, ProfileChannels)> {
    (
        profile_id,
        alt((eof.value(ProfileChannels::BY_ADDRESS), channels)),
    )
        .parse_next(&mut body)
        .ok()
}

/// A Profile Id and the format its message has under `header`, or `None` when
/// malformed or when a Group or Function Block address carries a count other
/// than 0 (§7.8, §7.10, §7.11 notes). The body is checked whatever the version
/// is; a Version 1 message keeps no count.
pub(crate) fn format_body(header: CiHeader, body: &[u8]) -> Option<(ProfileFormat, ProfileId)> {
    let (profile, channels) = profile_with_count_body(body)?;
    Some((
        ProfileFormat::from_wire(header.ci_version, header.device_id, channels).ok()?,
        profile,
    ))
}

/// The Profile Id and Inquiry Target of a Profile Details Inquiry.
pub(crate) fn details_inquiry_body(mut body: &[u8]) -> Option<(ProfileId, InquiryTarget)> {
    (profile_id, u7.map(InquiryTarget::new))
        .parse_next(&mut body)
        .ok()
}

/// The Profile Id, target and data of a Reply to Profile Details Inquiry.
pub(crate) fn details_reply_body(
    mut body: &[u8],
) -> Option<(ProfileId, InquiryTarget, SevenBitData<U14>)> {
    (
        profile_id,
        u7.map(InquiryTarget::new),
        u14.flat_map(|len| take(usize::from(len.get())))
            .verify_map(|data: &[u8]| SevenBitData::<U14>::try_from(data.to_vec()).ok()),
    )
        .map(|(profile, target, data)| (profile, target, data))
        .parse_next(&mut body)
        .ok()
}

/// The Profile Id and data of Profile Specific Data: a 28-bit length, four 7-bit
/// bytes, least significant first.
pub(crate) fn specific_data_body(mut body: &[u8]) -> Option<(ProfileId, SevenBitData<U28>)> {
    (
        profile_id,
        wire4
            .verify_map(|b| usize::try_from(U28::from_le7(b)?.get()).ok())
            .flat_map(take)
            .verify_map(|data: &[u8]| SevenBitData::<U28>::try_from(data.to_vec()).ok()),
    )
        .parse_next(&mut body)
        .ok()
}
