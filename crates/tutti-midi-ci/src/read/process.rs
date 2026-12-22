//! The bodies of the Process Inquiry messages.

use winnow::Parser;

use super::field::{ReadResult, u7};

use crate::header::DeviceId;
use crate::process_inquiry::{MessageDataControl, ReportScope, SupportedFeatures};

/// The Supported Features bitmap of a Reply to Process Inquiry Capabilities
/// (Table 42), a reserved bit dropped.
pub(crate) fn features_body(mut body: &[u8]) -> Option<SupportedFeatures> {
    u7.map(|bits| SupportedFeatures::from_bits_truncate(bits.get()))
        .parse_next(&mut body)
        .ok()
}

/// The three bitmaps, with the reserved byte after the first (Tables 43 and 45),
/// as the scope at `address`: `None` when a byte has its top bit set or System
/// Messages are set away from the Function Block.
fn scope(address: DeviceId, input: &mut &[u8]) -> ReadResult<ReportScope> {
    (u7, u7, u7, u7)
        .verify_map(|(system, _reserved, controllers, notes)| {
            ReportScope::from_wire(address, system.get(), controllers.get(), notes.get())
        })
        .parse_next(input)
}

/// The Message Data Control and the scope of an Inquiry: MIDI Message Report
/// (Table 43): `None` for a reserved control.
pub(crate) fn report_inquiry_body(
    address: DeviceId,
    mut body: &[u8],
) -> Option<(MessageDataControl, ReportScope)> {
    (
        u7.verify_map(|raw| MessageDataControl::new(raw.get())),
        |i: &mut &[u8]| scope(address, i),
    )
        .parse_next(&mut body)
        .ok()
}

/// The scope of a Reply to MIDI Message Report (Table 45).
pub(crate) fn report_reply_body(address: DeviceId, mut body: &[u8]) -> Option<ReportScope> {
    scope(address, &mut body).ok()
}
