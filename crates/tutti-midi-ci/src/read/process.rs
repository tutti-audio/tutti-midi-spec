//! The bodies of the Process Inquiry messages.

use winnow::Parser;

use tutti_midi_sysex::read::{Res, u7};

use crate::{CiDeviceId, DataControl, ProcessFeatures, ReportScope};

/// The Supported Features bitmap of a Reply to Process Inquiry Capabilities
/// (Table 42), a reserved bit dropped.
pub(crate) fn features_body(mut body: &[u8]) -> Option<ProcessFeatures> {
    u7.map(|bits| ProcessFeatures::from_bits_truncate(bits.get()))
        .parse_next(&mut body)
        .ok()
}

/// The three bitmaps, with the reserved byte after the first (Tables 43 and 45),
/// as the scope at `address`: `None` when a byte has its top bit set or System
/// Messages are set away from the Function Block.
fn scope(address: CiDeviceId, input: &mut &[u8]) -> Res<ReportScope> {
    (u7, u7, u7, u7)
        .verify_map(|(system, _reserved, controllers, notes)| {
            ReportScope::from_wire(address, system.get(), controllers.get(), notes.get())
        })
        .parse_next(input)
}

/// The Message Data Control and the scope of an Inquiry: MIDI Message Report
/// (Table 43): `None` for a reserved control.
pub(crate) fn report_inquiry_body(
    address: CiDeviceId,
    mut body: &[u8],
) -> Option<(DataControl, ReportScope)> {
    (
        u7.verify_map(|raw| DataControl::new(raw.get())),
        |i: &mut &[u8]| scope(address, i),
    )
        .parse_next(&mut body)
        .ok()
}

/// The scope of a Reply to MIDI Message Report (Table 45).
pub(crate) fn report_reply_body(address: CiDeviceId, mut body: &[u8]) -> Option<ReportScope> {
    scope(address, &mut body).ok()
}
