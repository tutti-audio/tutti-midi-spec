//! [`ManufacturerId`]: the System Exclusive manufacturer id of MIDI 1.0.

use crate::U7;

/// A manufacturer's System Exclusive id (MIDI 1.0 Detailed Specification, Manufacturer SysEx ID
/// Numbers): one byte, or three bytes `00 xx yy`. The one-byte ids include the Special and
/// Universal ids.
///
/// `00` opens a three-byte id, so a one-byte id is never `00`, and `00 00 00` is unusable:
/// [`TryFrom`] of three bytes refuses it. The ids written in a Device Identity carry three bytes,
/// a one-byte id followed by two zeros (M2-104 section 7.1.3).
///
/// With the `serde` feature it is the three bytes, read back through the same check.
///
/// ```
/// use tutti_midi1::sysex::ManufacturerId;
/// use tutti_midi1::U7;
///
/// // A three-byte id, 00 21 09.
/// let id = ManufacturerId::try_from([0x00, 0x21, 0x09].map(|raw| U7::new(raw).unwrap())).unwrap();
/// assert!(id.is_extended());
/// assert_eq!(id.sysex_bytes().map(U7::get), [0x00, 0x21, 0x09]);
/// // A one-byte id, 0x41, writes as `41 00 00` in a Device Identity.
/// let id = ManufacturerId::try_from([0x41, 0, 0].map(|raw| U7::new(raw).unwrap())).unwrap();
/// assert_eq!(id, ManufacturerId::one_byte(U7::new(0x41).unwrap()).unwrap());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "[U7; 3]", into = "[U7; 3]")
)]
pub struct ManufacturerId([U7; 3]);

/// Three System Exclusive id bytes that are no [`ManufacturerId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ManufacturerBytesError {
    /// `00 00 00`, which is no id.
    #[error("00 00 00 is no manufacturer id")]
    AllZero,
    /// A one-byte id followed by a non-zero byte: the code would read it as the
    /// one-byte id alone and so not give back what was read.
    #[error("the one-byte manufacturer id {first:#04x} is followed by non-zero bytes")]
    TrailingBytes {
        /// The first byte, the one-byte id the others follow.
        first: u8,
    },
}

impl ManufacturerId {
    /// Non-Commercial / Research, No Public Release: `7D`. A product that carries it is not
    /// released to the public.
    pub const NON_COMMERCIAL: Self = Self::one(0x7D);

    /// The MIDI 2.0 non-commercial id: `7C` (M2-101 Appendix D).
    ///
    /// Unlike [`NON_COMMERCIAL`](Self::NON_COMMERCIAL) a product released to
    /// the public may carry it, so long as the product earns no money, directly
    /// or indirectly. It is for MIDI-CI Discovery and what that enables
    /// (standard Profiles, standard Property Exchange Resources, Process
    /// Inquiry), the Property Exchange DeviceInfo Resource and UMP Endpoint
    /// Discovery only. It is not for a manufacturer-defined Profile, UMP System
    /// Exclusive 8, a UMP Mixed Data Set or System Exclusive with custom data.
    /// Those limits fall on the application: the id is a value like any other
    /// here.
    pub const MIDI2_NON_COMMERCIAL: Self = Self::one(0x7C);

    /// Universal System Exclusive, Non-Real Time: `7E` (MIDI 1.0 Detailed Specification, "Special
    /// IDs 7E and 7F are the Universal System Exclusive IDs"). The id that opens
    /// the Universal messages of General Information, General MIDI, Sample Dump,
    /// File Dump and MIDI Tuning, and every MIDI-CI message (M2-101 section
    /// 5.2.1).
    pub const UNIVERSAL_NON_REAL_TIME: Self = Self::one(0x7E);

    /// Universal System Exclusive, Real Time: `7F`: the id that opens the Universal messages of
    /// MTC, Show Control, Notation Information, Device Control, MIDI Machine Control and
    /// real-time MIDI Tuning.
    pub const UNIVERSAL_REAL_TIME: Self = Self::one(0x7F);

    const fn one(byte: u8) -> Self {
        Self([U7::masked(byte), U7::MIN, U7::MIN])
    }

    /// The id of three System Exclusive id bytes, as [`TryFrom`] reads them; `None` for a byte
    /// of 128 or more and for bytes that are no id.
    #[must_use]
    pub const fn new(bytes: [u8; 3]) -> Option<Self> {
        let [Some(first), Some(second), Some(third)] =
            [U7::new(bytes[0]), U7::new(bytes[1]), U7::new(bytes[2])]
        else {
            return None;
        };
        if first.get() == 0 {
            Self::three_byte(second, third)
        } else if second.get() == 0 && third.get() == 0 {
            Some(Self([first, second, third]))
        } else {
            None
        }
    }

    /// The id of three System Exclusive id bytes, for literals.
    ///
    /// # Panics
    ///
    /// For bytes that are no id, as [`new`](Self::new) refuses them.
    #[must_use]
    pub const fn of(bytes: [u8; 3]) -> Self {
        match Self::new(bytes) {
            Some(id) => id,
            None => panic!("the bytes are no manufacturer id"),
        }
    }

    /// The one-byte id `byte`; `None` for `00`, which opens a three-byte id.
    #[must_use]
    pub const fn one_byte(byte: U7) -> Option<Self> {
        if byte.get() == 0 {
            None
        } else {
            Some(Self([byte, U7::MIN, U7::MIN]))
        }
    }

    /// The three-byte id `00 high low`; `None` for `00 00 00`.
    #[must_use]
    pub const fn three_byte(high: U7, low: U7) -> Option<Self> {
        if high.get() == 0 && low.get() == 0 {
            None
        } else {
            Some(Self([U7::MIN, high, low]))
        }
    }

    /// The three System Exclusive id bytes: `xx 00 00` for a one-byte id (what a
    /// Device Identity carries, M2-104 section 7.1.3) and `00 xx yy` for a three-byte one.
    #[inline]
    #[must_use]
    pub const fn sysex_bytes(self) -> [U7; 3] {
        self.0
    }

    /// Whether this is a three-byte id.
    #[inline]
    #[must_use]
    pub const fn is_extended(self) -> bool {
        self.0[0].get() == 0
    }
}

impl From<ManufacturerId> for [U7; 3] {
    fn from(id: ManufacturerId) -> Self {
        id.0
    }
}

/// The id of three System Exclusive id bytes as a Device Inquiry reply or a
/// Device Identity carries them: a first byte of `00` selects the three-byte id of
/// the other two, any other first byte is the one-byte id and the other two are zero (M2-104
/// section 7.1.3: the remaining two bytes are zero).
///
/// [`ManufacturerBytesError::TrailingBytes`] for a one-byte id followed by a
/// non-zero byte, which the code would read as the one-byte id alone and so not
/// give back, and [`ManufacturerBytesError::AllZero`] for `00 00 00`.
impl TryFrom<[U7; 3]> for ManufacturerId {
    type Error = ManufacturerBytesError;

    #[inline]
    fn try_from(bytes: [U7; 3]) -> Result<Self, ManufacturerBytesError> {
        let [first, second, third] = bytes;
        if first.get() == 0 {
            Self::three_byte(second, third).ok_or(ManufacturerBytesError::AllZero)
        } else if second.get() == 0 && third.get() == 0 {
            Ok(Self(bytes))
        } else {
            Err(ManufacturerBytesError::TrailingBytes { first: first.get() })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(b: [u8; 3]) -> [U7; 3] {
        b.map(|raw| U7::new(raw).unwrap())
    }

    /// A one-byte id is the byte, then two zeros in a Device Identity.
    #[test]
    fn a_one_byte_id_is_the_byte_then_two_zeros() {
        for byte in [0x41, 0x7C, 0x7D, 0x7E, 0x7F] {
            let id = ManufacturerId::try_from(bytes([byte, 0, 0])).unwrap();
            assert_eq!(Some(id), ManufacturerId::one_byte(U7::new(byte).unwrap()));
            assert!(!id.is_extended());
            assert_eq!(id.sysex_bytes(), bytes([byte, 0, 0]));
        }
        assert_eq!(
            ManufacturerId::MIDI2_NON_COMMERCIAL.sysex_bytes(),
            bytes([0x7C, 0, 0])
        );
        assert_eq!(
            ManufacturerId::NON_COMMERCIAL.sysex_bytes(),
            bytes([0x7D, 0, 0])
        );
    }

    /// A three-byte id is `00 xx yy`.
    #[test]
    fn a_three_byte_id_keeps_its_last_two_bytes() {
        let id = ManufacturerId::try_from(bytes([0x00, 0x21, 0x09])).unwrap();
        assert!(id.is_extended());
        assert_eq!(id.sysex_bytes(), bytes([0x00, 0x21, 0x09]));
        let top = ManufacturerId::try_from(bytes([0x00, 0x7F, 0x7F])).unwrap();
        assert_eq!(top.sysex_bytes(), bytes([0, 0x7F, 0x7F]));
        assert_eq!(
            ManufacturerId::three_byte(U7::new(0x21).unwrap(), U7::new(9).unwrap()),
            Some(id)
        );
    }

    /// Section 7.1.3: a one-byte id is followed by zeroes, so a nonzero byte
    /// after one is no id (reading it as the one-byte id would drop it).
    #[test]
    fn a_nonzero_first_byte_with_anything_after_it_is_refused() {
        assert_eq!(
            ManufacturerId::try_from(bytes([0x41, 0x12, 0x34])),
            Err(ManufacturerBytesError::TrailingBytes { first: 0x41 })
        );
        assert_eq!(
            ManufacturerId::try_from(bytes([0x41, 0x00, 0x01])),
            Err(ManufacturerBytesError::TrailingBytes { first: 0x41 })
        );
        assert_eq!(
            ManufacturerId::try_from(bytes([0x41, 0x01, 0x00])),
            Err(ManufacturerBytesError::TrailingBytes { first: 0x41 })
        );
    }

    /// "System Exclusive ID numbers 7E (Non-Real Time) and 7F (Real Time) are Universal
    /// Exclusive IDs".
    #[test]
    fn the_universal_ids_are_seven_e_and_seven_f() {
        assert_eq!(
            ManufacturerId::UNIVERSAL_NON_REAL_TIME.sysex_bytes(),
            bytes([0x7E, 0, 0])
        );
        assert_eq!(
            ManufacturerId::UNIVERSAL_REAL_TIME.sysex_bytes(),
            bytes([0x7F, 0, 0])
        );
        for id in [
            ManufacturerId::UNIVERSAL_NON_REAL_TIME,
            ManufacturerId::UNIVERSAL_REAL_TIME,
        ] {
            assert!(!id.is_extended());
        }
    }

    /// MIDI 1.0: `00` and `00 00 00` are unusable; Table 20 lists `0x0000` as
    /// Reserved.
    #[test]
    fn the_zero_ids_are_refused() {
        assert_eq!(
            ManufacturerId::try_from(bytes([0, 0, 0])),
            Err(ManufacturerBytesError::AllZero)
        );
        assert!(ManufacturerId::try_from(bytes([0, 0, 1])).is_ok());
    }

    /// Every id survives the three-byte form, and `00` is no one-byte id.
    #[test]
    fn every_id_survives_the_three_byte_form() {
        assert_eq!(ManufacturerId::one_byte(U7::MIN), None);
        for byte in 1..=127u8 {
            let id = ManufacturerId::one_byte(U7::new(byte).unwrap()).unwrap();
            assert_eq!(ManufacturerId::try_from(id.sysex_bytes()), Ok(id));
        }
        for high in 0..=127u8 {
            for low in 0..=127u8 {
                let id = ManufacturerId::three_byte(U7::new(high).unwrap(), U7::new(low).unwrap());
                let back = id.map(|id| ManufacturerId::try_from(id.sysex_bytes()).unwrap());
                assert_eq!(back, id, "{high:#x} {low:#x}");
            }
        }
    }
}
