//! The Device Identity of a Device Inquiry reply (MIDI 1.0 Detailed Specification, Universal
//! System Exclusive, General Information: Identity Reply), which a UMP Endpoint, MIDI-CI Discovery
//! and the Universal Identity Reply each carry.

use crate::U7;
use crate::sysex::ManufacturerId;

/// A device's manufacturer, family, model and software revision, as it reports them in a Device
/// Inquiry reply (MIDI 1.0 Detailed Specification, Device Inquiry; M2-104 section 7.1.3). Every
/// byte is 7 bits.
///
/// # Features
///
/// With the `serde` feature the fields serialize as they are, and each is checked when read back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DeviceIdentity {
    /// The manufacturer's SysEx id (on the wire, three bytes: `xx 00 00` or `00 xx yy`).
    pub manufacturer: ManufacturerId,
    /// The family id, LSB first.
    pub family: [U7; 2],
    /// The model id, LSB first.
    pub model: [U7; 2],
    /// The software revision.
    pub revision: SoftwareRevision,
}

/// The software version a device reports: four 7-bit bytes whose meaning the manufacturer
/// chooses, "typically the version of software or firmware but may also be the version of
/// hardware" (MIDI 1.0 Detailed Specification, Device Inquiry; M2-104 section 7.1.3).
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_midi1::identity::SoftwareRevision;
///
/// let bytes = [1, 2, 3, 0].map(|byte| U7::new(byte).unwrap());
/// assert_eq!(SoftwareRevision::from(bytes).get(), bytes);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "[U7; 4]", into = "[U7; 4]"))]
pub struct SoftwareRevision([U7; 4]);

impl From<[U7; 4]> for SoftwareRevision {
    /// The four bytes as the wire carries them: a revision a peer declares in
    /// its own format.
    fn from(bytes: [U7; 4]) -> Self {
        Self(bytes)
    }
}

impl From<SoftwareRevision> for [U7; 4] {
    fn from(revision: SoftwareRevision) -> Self {
        revision.get()
    }
}

impl SoftwareRevision {
    /// The four bytes.
    #[must_use]
    pub const fn get(self) -> [U7; 4] {
        self.0
    }
}
