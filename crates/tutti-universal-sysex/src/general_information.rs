//! Device Inquiry: asking a device what it is (Universal Non-Real Time `06`, M1 p.40).
//!
//! An *Identity Request* asks, and the device answers with an *Identity Reply* that names its maker,
//! model and software version. [`Inquiry`] is the asking side.

mod inquiry;

pub use inquiry::{Action, Inquiry};

use tutti_midi1::device_inquiry::IdentityReply;
use tutti_midi1::sysex::ManufacturerId;

/// The bytes between `F0` and `F7` that ask every device what it is (M1 p.40).
///
/// They are: Universal Non-Real Time, device ID `7F` (every device should answer, whatever its own
/// ID), General Information `06`, Identity Request `01`.
pub const IDENTITY_REQUEST: [u8; 4] = [
    ManufacturerId::UNIVERSAL_NON_REAL_TIME.to_bytes()[0].get(),
    0x7F,
    0x06,
    0x01,
];

/// A question about what a device is, or its answer.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::general_information::{IDENTITY_REQUEST, Message};
/// use tutti_universal_sysex::universal::NonRealTime;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let ask = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::NonRealTime(NonRealTime::GeneralInformation(Message::IdentityRequest)),
/// };
/// let bytes: Vec<u8> = ask.payload().as_slice().iter().map(|byte| byte.get()).collect();
/// assert_eq!(bytes, IDENTITY_REQUEST);
/// ```
///
/// Specification: M1 p.40 and Table VIIa (T-8), sub-ID#1 `06` "General Information".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// "What are you?" (Identity Request, `06 01`, M1 p.40).
    IdentityRequest,
    /// The answer (Identity Reply, `06 02`, M1 p.40).
    IdentityReply(IdentityReply),
}
