//! The bodies of the Process Inquiry messages.

use super::field::u7;

use crate::header::DeviceId;
use crate::process_inquiry::{MessageDataControl, ReportScope, SupportedFeatures};

/// The Supported Features bitmap of a Reply to Process Inquiry Capabilities
/// (Table 42), a reserved bit dropped.
pub(crate) fn features_body(mut body: &[u8]) -> Option<SupportedFeatures> {
    Some(SupportedFeatures::from_bits_truncate(u7(&mut body)?.get()))
}

/// The three bitmaps, with the reserved byte after the first (Tables 43 and 45),
/// as the scope at `address`: `None` when a byte has its top bit set or System
/// Messages are set away from the Function Block.
fn scope(address: DeviceId, input: &mut &[u8]) -> Option<ReportScope> {
    let system = u7(input)?;
    let _reserved = u7(input)?;
    let controllers = u7(input)?;
    let notes = u7(input)?;
    ReportScope::from_wire(address, system.get(), controllers.get(), notes.get())
}

/// The Message Data Control: `None` for a reserved value.
fn control(input: &mut &[u8]) -> Option<MessageDataControl> {
    MessageDataControl::new(u7(input)?.get())
}

/// The Message Data Control and the scope of an Inquiry: MIDI Message Report
/// (Table 43): `None` for a reserved control.
pub(crate) fn report_inquiry_body(
    address: DeviceId,
    mut body: &[u8],
) -> Option<(MessageDataControl, ReportScope)> {
    let input = &mut body;
    Some((control(input)?, scope(address, input)?))
}

/// The scope of a Reply to MIDI Message Report (Table 45).
pub(crate) fn report_reply_body(address: DeviceId, mut body: &[u8]) -> Option<ReportScope> {
    scope(address, &mut body)
}
