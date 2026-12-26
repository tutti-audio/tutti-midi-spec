//! [`MidiCiVersion`].

/// A version of MIDI-CI, the protocol devices use to negotiate features, from `0x01` to `0x1F`.
///
/// Version 1.1 is `0x01` and 1.2 is `0x02` (M2-101 sections 5.2.1, 5.3 and 5.4, the Message Format
/// Version byte). Bits 7 to 5 are reserved for future major revisions, and a device that sees one
/// set replies with a NAK, a refusal (error code `0x02`), so such a value is not a version. Version
/// `0x00` is deprecated (section 5.4). A Function Block with no MIDI-CI is `None` (M2-104
/// section 7.1.8: `0` is none).
///
/// # Examples
///
/// ```
/// use tutti_ump::function_block::MidiCiVersion;
///
/// assert!(MidiCiVersion::new(2).is_some());
/// assert!(MidiCiVersion::new(0).is_none());
/// assert!(MidiCiVersion::new(0x20).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(
    what = "a MIDI-CI message format version (0x01 to 0x1F)",
    valid = |raw| raw != 0 && raw & 0xE0 == 0
))]
pub struct MidiCiVersion(u8);

use crate::reserved::MaybeReserved;
use tutti_units::Unit;

impl MidiCiVersion {
    /// Reads the byte of a Function Block Info: `None` for `0` (no MIDI-CI), else the version, or
    /// the reserved number as read.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::reserved::MaybeReserved;
    /// use tutti_ump::function_block::MidiCiVersion;
    ///
    /// assert_eq!(MidiCiVersion::from_raw(0), None);
    /// assert_eq!(
    ///     MidiCiVersion::from_raw(2),
    ///     Some(MaybeReserved::Value(MidiCiVersion::new(2).unwrap())),
    /// );
    /// assert!(matches!(MidiCiVersion::from_raw(0x20), Some(MaybeReserved::Reserved(_))));
    /// ```
    #[must_use]
    pub fn from_raw(raw: u8) -> Option<MaybeReserved<Self>> {
        (raw != 0).then(|| MaybeReserved::from_raw(raw))
    }

    /// Returns the Function Block Info byte for `version`, the inverse of
    /// [`from_raw`](Self::from_raw).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::function_block::MidiCiVersion;
    ///
    /// assert_eq!(MidiCiVersion::to_raw(None), 0);
    /// assert_eq!(MidiCiVersion::to_raw(MidiCiVersion::from_raw(2)), 2);
    /// assert_eq!(MidiCiVersion::to_raw(MidiCiVersion::from_raw(0x20)), 0x20);
    /// ```
    #[must_use]
    pub fn to_raw(version: Option<MaybeReserved<Self>>) -> u8 {
        version.map_or(0, |field| field.raw(Self::get))
    }
}
