//! The MIDI-CI grammar: the preamble of a message (M2-101 §3.3, Table 1) and the bodies of
//! Discovery, its reply, Inquiry: Endpoint and its reply, ACK and NAK (§5.5 to §5.8, §5.10, §5.11)
//! and the Process Inquiry messages (§9). Each field and rule is a function over `&mut &[u8]` that
//! reads it from the front and answers `Option`; a body is read through [`discovery_body`],
//! [`status_body`] and their siblings.
//!
//! ```text
//! preamble  := 7E device_id 0D sub_id2 version muid muid          -- source, destination
//! muid      := b b b b                                            -- four bytes; checked after
//! discovery := manufacturer family model revision categories      -- Table 6 and 8
//!              max_size [ path_id [ function_block ] ]            -- a Version 1 peer stops early
//! manufacturer := 00 xx yy                                        -- three bytes (M2-104 §7.1.3)
//! family, model := u7 u7
//! revision  := u7 u7 u7 u7
//! max_size  := u7 u7 u7 u7                                        -- 28 bits, 128 or more
//! function_block := 7F | 00..=1F
//! profile_id := b{5}                                              -- Table 19; checked after
//! profile_inquiry := (empty)                                      -- Table 17
//! profile_reply := count profile_id{count} count profile_id{count} -- Table 18; counts are u14
//! set_profile_on, enabled, disabled := profile_id [ u14 ]                 -- Tables 24, 26, 27; Version 2 adds the u14
//! set_profile_off := profile_id [ u14 ]                                   -- Table 25; the u14 is reserved
//! added, removed := profile_id                                    -- Tables 20 and 21
//! details_inquiry := profile_id u7                                -- Table 22
//! details_reply := profile_id u7 u14 data{len}                    -- Table 23
//! specific_data := profile_id u28 data{len}                       -- Table 28; u28 is four bytes
//! endpoint_inquiry := status                                     -- Table 9
//! endpoint_reply   := status len u14 data{len}                    -- Table 11
//! features  := u7                                                 -- Table 42; reserved bits dropped
//! report_inquiry := control bitmaps                               -- Table 43; control is 00, 01 or 7F
//! report_reply   := bitmaps                                       -- Table 45
//! bitmaps   := system reserved controllers notes                  -- four u7; system is 0 off the Function Block
//! status    := sub_id2? code? data? details{5} [ len u14 text{len} ]
//!                                                                 -- ACK and NAK, Tables 13 and 15
//! ```
//!
//! A field a Version 1 peer does not send (`?`, `[ .. ]`) reads as its default,
//! §5.3's rule to read the fields of the received version, and a field that is
//! there is read in full: a byte with its top bit set, or a text that runs past
//! the message, is malformed. Bytes after the last field are ignored.

use tutti_ump::sysex7;

use tutti_midi1::U7;

use field::{array, byte, u7};

use crate::header::{Destination, Muid};
use crate::message::{SUB_ID_1, class_of, is_universal_non_real_time};

/// The fixed fields of a message as the wire gives them, before any is checked:
/// what an [`NotUnderstood`](crate::message::NotUnderstood) keeps.
pub(super) struct Preamble {
    pub(super) device_id: u8,
    pub(super) sub_id2: U7,
    pub(super) version: u8,
    pub(super) source: Option<Muid>,
    pub(super) destination: Option<Destination>,
}

/// A [`U7`], or `None` when the message ended before it.
pub(super) fn u7_or_none(input: &mut &[u8]) -> Option<Option<U7>> {
    if input.is_empty() {
        return Some(None);
    }
    u7(input).map(Some)
}

/// A [`U7`], or its default when the message ended before it.
pub(super) fn u7_or_default(input: &mut &[u8]) -> Option<U7> {
    Some(u7_or_none(input)?.unwrap_or(U7::MIN))
}

/// `7E device_id 0D sub_id2 version source destination`: `None` for a message
/// that is not MIDI-CI, or too short to hold the preamble.
pub(super) fn preamble(payload: sysex7::Payload<'_>) -> Option<(Preamble, &[u8])> {
    let mut input = payload.bytes();
    let preamble = preamble_fields(&mut input)?;
    Some((preamble, input))
}

fn preamble_fields(input: &mut &[u8]) -> Option<Preamble> {
    class_of(byte(input)?).filter(|&class| is_universal_non_real_time(class))?;
    let device_id = byte(input)?;
    if byte(input)? != SUB_ID_1.get() {
        return None;
    }
    Some(Preamble {
        device_id,
        sub_id2: u7(input)?,
        version: byte(input)?,
        source: Muid::from_le_bytes(array(input)?),
        destination: Destination::from_le_bytes(array(input)?),
    })
}

mod discovery;
mod field;
mod process;
mod profile;

pub(crate) use discovery::NO_FUNCTION_BLOCK_WIRE;
pub(crate) use discovery::{
    discovery_body, endpoint_inquiry_body, endpoint_reply_body, reply_body, status_body,
    target_body,
};
pub(crate) use process::{features_body, report_inquiry_body, report_reply_body};
pub(crate) use profile::{
    counted_body, details_inquiry_body, details_reply_body, profile_body, profile_reply_body,
    profile_with_count_body, specific_data_body,
};
