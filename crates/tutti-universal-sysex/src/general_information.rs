//! General Information (Universal Non-Real Time System Exclusive sub-ID#1 `06`, M1 p.40): the
//! Device Inquiry. [`Message`] is the Identity Request and Reply; [`Inquiry`] is the side that
//! asks.

mod inquiry;

pub use inquiry::{Action, Inquiry};

use tutti_midi1::device_inquiry::IdentityReply;
use tutti_midi1::sysex::ManufacturerId;

/// The payload of an Identity Request to every device, between `F0` and `F7`
/// (M1 p.40): Universal Non-Real Time, device id `7F` (every device should
/// answer, whatever its own device id), General Information `06`, Identity
/// Request `01`.
pub const IDENTITY_REQUEST: [u8; 4] = [
    ManufacturerId::UNIVERSAL_NON_REAL_TIME.to_bytes()[0].get(),
    0x7F,
    0x06,
    0x01,
];

/// A General Information message.
///
/// Specification: M1 p.40 and Table VIIa (T-8), sub-ID#1 `06` "General Information".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// Identity Request (`06 01`, M1 p.40).
    IdentityRequest,
    /// Identity Reply (`06 02`, M1 p.40).
    IdentityReply(IdentityReply),
}
