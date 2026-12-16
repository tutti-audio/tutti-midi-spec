//! Device Inquiry (MIDI 1.0 Detailed Specification, Device Inquiry: Identity Request and Identity
//! Reply, Universal System Exclusive, General Information), whose reply a UMP Endpoint, MIDI-CI
//! Discovery and the Universal Identity Reply each carry.

use crate::sysex::ManufacturerId;
use crate::{U7, U14};

/// The Identity Reply (sub-ID#2 `02`) of a Device Inquiry: a device's manufacturer, family,
/// family member and software revision, as it reports them (MIDI 1.0 Detailed Specification,
/// Device Inquiry; M2-104 section 7.1.3). Every wire byte is 7 bits.
///
/// # Features
///
/// With the `serde` feature the fields serialize as they are, and each is checked when read back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct IdentityReply {
    /// The manufacturer's System Exclusive id code (on the wire, three bytes: `xx 00 00` or
    /// `00 xx yy`).
    pub manufacturer: ManufacturerId,
    /// The device family code: 14 bits, sent as two data bytes, least significant first.
    pub family_code: U14,
    /// The device family member code: 14 bits, sent as two data bytes, least significant first.
    pub family_member_code: U14,
    /// The software revision level.
    pub software_revision_level: SoftwareRevisionLevel,
}

/// The software revision level a device reports: four 7-bit bytes, "Format device specific", whose
/// meaning the manufacturer chooses, "typically the version of software or firmware but may also be
/// the version of hardware" (MIDI 1.0 Detailed Specification, Device Inquiry; M2-104 section
/// 7.1.3).
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_midi1::device_inquiry::SoftwareRevisionLevel;
///
/// let bytes = [1, 2, 3, 0].map(|byte| U7::new(byte).unwrap());
/// assert_eq!(SoftwareRevisionLevel::from(bytes).get(), bytes);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "[U7; 4]", into = "[U7; 4]"))]
pub struct SoftwareRevisionLevel([U7; 4]);

impl From<[U7; 4]> for SoftwareRevisionLevel {
    /// The four bytes as the wire carries them: a revision a peer declares in
    /// its own format.
    fn from(bytes: [U7; 4]) -> Self {
        Self(bytes)
    }
}

impl From<SoftwareRevisionLevel> for [U7; 4] {
    fn from(level: SoftwareRevisionLevel) -> Self {
        level.get()
    }
}

impl SoftwareRevisionLevel {
    /// The four bytes.
    #[must_use]
    pub const fn get(self) -> [U7; 4] {
        self.0
    }
}
