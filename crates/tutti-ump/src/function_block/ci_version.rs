//! [`MidiCiVersion`]: the MIDI-CI Message Format Version a message or a Function
//! Block declares.

/// The MIDI-CI message format version a Function Block supports, `0x01` to `0x1F` (the
/// Message Format Version byte of M2-101 sections 5.2.1, 5.3 and 5.4).
///
/// Version 1.1 is 0x01 and version 1.2 is 0x02. Bits 7 to 5 are reserved for
/// future major revisions, and a device that sees one set replies with a NAK
/// (error code 0x02), so a value with one set is not a version a message
/// carries; Message Format Version 0x00 is deprecated (section 5.4). A Function Block
/// that declares no MIDI-CI is `None` where a `MidiCiVersion` is optional
/// (M2-104 section 7.1.8: `0` is none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(
    what = "a MIDI-CI message format version (0x01 to 0x1F)",
    valid = |raw| raw != 0 && raw & 0xE0 == 0
))]
pub struct MidiCiVersion(u8);

use crate::reserved::MaybeReserved;
use tutti_units::Unit;

/// The version a Function Block Info byte reads as: `None` for `0` (no MIDI-CI),
/// the version when it is one, else the reserved raw as read.
///
/// ```
/// use tutti_ump::reserved::MaybeReserved;
/// use tutti_ump::function_block::{MidiCiVersion, ci_version};
///
/// assert_eq!(ci_version::read(0), None);
/// assert_eq!(
///     ci_version::read(2),
///     Some(MaybeReserved::Value(MidiCiVersion::new(2).unwrap())),
/// );
/// assert!(matches!(ci_version::read(0x20), Some(MaybeReserved::Reserved(_))));
/// ```
#[must_use]
pub fn read(raw: u8) -> Option<MaybeReserved<MidiCiVersion>> {
    (raw != 0).then(|| MaybeReserved::from_raw(raw))
}

/// The Function Block Info byte of `version`.
pub(crate) fn raw(version: Option<MaybeReserved<MidiCiVersion>>) -> u8 {
    version.map_or(0, |field| field.raw(MidiCiVersion::get))
}
