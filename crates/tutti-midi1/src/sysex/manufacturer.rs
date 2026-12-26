//! [`ManufacturerId`]: the System Exclusive manufacturer id of MIDI 1.0.

use crate::U7;

/// The id that says whose System Exclusive message this is (MIDI 1.0 Distribution of ID Numbers,
/// Table VIIb).
///
/// It is one byte, or three bytes `00 xx yy`. A one-byte id is never `00`, which starts a
/// three-byte id, and `00 00 00` is not an id. The Special and Universal ids are one byte.
///
/// An Identity Reply writes every id as three bytes, a one-byte id followed by two zeros (M2-104
/// section 7.1.3). With `serde` it is the three bytes, checked again when read.
///
/// # Examples
///
/// A one-byte and a three-byte id:
///
/// ```
/// use tutti_midi1::sysex::ManufacturerId;
///
/// // 0x41 is Roland's id.
/// let one = ManufacturerId::new([0x41, 0, 0]).unwrap();
/// let three = ManufacturerId::new([0x00, 0x21, 0x09]).unwrap();
/// assert!(!one.is_extended());
/// assert!(three.is_extended());
///
/// // `00 00 00` and stray bytes after a one-byte id are refused.
/// assert_eq!(ManufacturerId::new([0, 0, 0]), None);
/// assert_eq!(ManufacturerId::new([0x41, 1, 0]), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "[U7; 3]", into = "[U7; 3]")
)]
pub struct ManufacturerId([U7; 3]);

/// Why three bytes are no [`ManufacturerId`] ("00 and 00 00 00 are not to be used", Distribution of
/// ID Numbers).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ManufacturerIdError {
    /// The bytes were `00 00 00`, which is no id.
    #[error("00 00 00 is no manufacturer id")]
    AllZero,
    /// A one-byte id was followed by a byte that is not zero.
    ///
    /// Reading it as the one-byte id would lose those bytes.
    #[error("the one-byte manufacturer id {first:#04x} is followed by non-zero bytes")]
    TrailingBytes {
        /// The one-byte id that the others follow.
        first: u8,
    },
}

impl ManufacturerId {
    /// `7D`, for research and non-commercial use: a product that carries it is not released to the
    /// public.
    pub const NON_COMMERCIAL: Self = Self::universal(0x7D);

    /// `7C`, the MIDI 2.0 non-commercial id (M2-101 Appendix D).
    ///
    /// Unlike [`NON_COMMERCIAL`](Self::NON_COMMERCIAL), a released product may carry it, if it
    /// earns no money, directly or indirectly.
    ///
    /// It is only for MIDI-CI Discovery and what that enables (standard Profiles, standard Property
    /// Exchange Resources, Process Inquiry), the Property Exchange DeviceInfo Resource and UMP
    /// Endpoint Discovery. It is not for a manufacturer's Profile, UMP System Exclusive 8, a UMP
    /// Mixed Data Set or System Exclusive with custom data. Your application keeps to these limits:
    /// the id is a value like any other here.
    pub const MIDI2_NON_COMMERCIAL: Self = Self::universal(0x7C);

    /// `7E`, the Universal System Exclusive id for messages that are not time-critical.
    ///
    /// It opens the General Information, General MIDI, Sample Dump, File Dump and MIDI Tuning
    /// messages, and every MIDI-CI message (M2-101 section 5.2.1). `7E` and `7F` are the Universal
    /// ids.
    pub const UNIVERSAL_NON_REAL_TIME: Self = Self::universal(0x7E);

    /// `7F`, the Universal System Exclusive id for time-critical messages.
    ///
    /// It opens the MIDI Time Code, Show Control, Notation Information, Device Control, Machine
    /// Control and real-time Tuning messages.
    pub const UNIVERSAL_REAL_TIME: Self = Self::universal(0x7F);

    const fn universal(byte: u8) -> Self {
        Self([U7::masked(byte), U7::MIN, U7::MIN])
    }

    /// Returns the id in these three bytes, or `None` if a byte is 128 or more or they are no id.
    ///
    /// A first byte of `00` takes the other two as a three-byte id. Any other first byte is a
    /// one-byte id, and the other two must be zero. To learn why it failed, use `TryFrom`.
    ///
    /// # Examples
    ///
    /// See [`ManufacturerId`](ManufacturerId#examples) for an example.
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

    /// Returns the one-byte id `byte`, or `None` for `00`, which starts a three-byte id.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U7, sysex::ManufacturerId};
    ///
    /// assert!(ManufacturerId::one_byte(U7::new(0x41).unwrap()).is_some());
    /// assert_eq!(ManufacturerId::one_byte(U7::MIN), None);
    /// ```
    #[must_use]
    pub const fn one_byte(byte: U7) -> Option<Self> {
        if byte.get() == 0 {
            None
        } else {
            Some(Self([byte, U7::MIN, U7::MIN]))
        }
    }

    /// Returns the three-byte id `00 high low`, or `None` for `00 00 00`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U7, sysex::ManufacturerId};
    ///
    /// let [high, low] = U7::array([0x21, 0x09]).unwrap();
    /// assert_eq!(ManufacturerId::three_byte(high, low), ManufacturerId::new([0, 0x21, 0x09]));
    /// assert_eq!(ManufacturerId::three_byte(U7::MIN, U7::MIN), None);
    /// ```
    #[must_use]
    pub const fn three_byte(high: U7, low: U7) -> Option<Self> {
        if high.get() == 0 && low.get() == 0 {
            None
        } else {
            Some(Self([U7::MIN, high, low]))
        }
    }

    /// Returns the three id bytes: `xx 00 00` for a one-byte id and `00 xx yy` for a three-byte
    /// one.
    ///
    /// This is what an Identity Reply carries (M2-104 section 7.1.3).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U7, sysex::ManufacturerId};
    ///
    /// let roland = ManufacturerId::new([0x41, 0, 0]).unwrap();
    /// assert_eq!(roland.to_bytes().map(U7::get), [0x41, 0, 0]);
    /// ```
    #[inline]
    #[must_use]
    pub const fn to_bytes(self) -> [U7; 3] {
        self.0
    }

    /// Returns the bytes that start a System Exclusive message of this manufacturer: one, or
    /// `00 xx yy`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_midi1::sysex::ManufacturerId;
    ///
    /// let roland = ManufacturerId::new([0x41, 0, 0]).unwrap();
    /// assert!(roland.wire_bytes().iter().copied().map(U7::get).eq([0x41]));
    /// ```
    #[must_use]
    pub const fn wire_bytes(&self) -> &[U7] {
        if self.is_extended() {
            &self.0
        } else {
            self.0.split_at(1).0
        }
    }

    /// Returns how many bytes the id takes in a message whose first id byte is `first`.
    ///
    /// It is three after a `00`, else one.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::sysex::ManufacturerId;
    ///
    /// assert_eq!(ManufacturerId::wire_len(0x00), 3);
    /// assert_eq!(ManufacturerId::wire_len(0x41), 1);
    /// ```
    #[must_use]
    pub const fn wire_len(first: u8) -> usize {
        if first == 0 { 3 } else { 1 }
    }

    /// Reads the id at the start of `bytes`, and returns it with the bytes after it.
    ///
    /// Returns `None` if `bytes` ends inside the id, a byte of it is 128 or more, or it is
    /// `00 00 00`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::sysex::ManufacturerId;
    ///
    /// let (id, rest) = ManufacturerId::split_first(&[0x00, 0x21, 0x09, 0x55]).unwrap();
    /// assert_eq!((id.is_extended(), rest), (true, &[0x55][..]));
    /// assert_eq!(ManufacturerId::split_first(&[0x00, 0x21]), None);
    /// ```
    #[must_use]
    pub fn split_first(bytes: &[u8]) -> Option<(Self, &[u8])> {
        let (&first, rest) = bytes.split_first()?;
        if first != 0 {
            return Some((Self::one_byte(U7::new(first)?)?, rest));
        }
        let (&[high, low], rest) = rest.split_first_chunk()?;
        Some((Self::three_byte(U7::new(high)?, U7::new(low)?)?, rest))
    }

    /// Returns `true` for a three-byte id.
    ///
    /// See [`ManufacturerId`](ManufacturerId#examples) for an example.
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

/// Reads the three id bytes of an Identity Reply.
///
/// A first byte of `00` selects the three-byte id in the other two. Any other first byte is a
/// one-byte id, and the other two are zero (M2-104 section 7.1.3).
///
/// # Errors
///
/// - [`ManufacturerIdError::AllZero`] if all three bytes are zero.
/// - [`ManufacturerIdError::TrailingBytes`] if the first byte is a one-byte id and either other
///   byte is not zero: such bytes could not be turned back into the same value.
impl TryFrom<[U7; 3]> for ManufacturerId {
    type Error = ManufacturerIdError;

    #[inline]
    fn try_from(bytes: [U7; 3]) -> Result<Self, ManufacturerIdError> {
        let [first, second, third] = bytes;
        if first.get() == 0 {
            Self::three_byte(second, third).ok_or(ManufacturerIdError::AllZero)
        } else if second.get() == 0 && third.get() == 0 {
            Ok(Self(bytes))
        } else {
            Err(ManufacturerIdError::TrailingBytes { first: first.get() })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(b: [u8; 3]) -> [U7; 3] {
        b.map(|raw| U7::new(raw).unwrap())
    }

    /// A one-byte id is the byte, then two zeros in an Identity Reply.
    #[test]
    fn a_one_byte_id_is_the_byte_then_two_zeros() {
        for byte in [0x41, 0x7C, 0x7D, 0x7E, 0x7F] {
            let id = ManufacturerId::try_from(bytes([byte, 0, 0])).unwrap();
            assert_eq!(Some(id), ManufacturerId::one_byte(U7::new(byte).unwrap()));
            assert!(!id.is_extended());
            assert_eq!(id.to_bytes(), bytes([byte, 0, 0]));
        }
        assert_eq!(
            ManufacturerId::MIDI2_NON_COMMERCIAL.to_bytes(),
            bytes([0x7C, 0, 0])
        );
        assert_eq!(
            ManufacturerId::NON_COMMERCIAL.to_bytes(),
            bytes([0x7D, 0, 0])
        );
    }

    /// The wire form is one byte for a one-byte id and three for the others, and reads back with
    /// what follows it.
    /// Spec: m1/sysex/three-byte-id
    #[test]
    fn the_wire_form_is_one_byte_or_three_and_reads_back() {
        for (raw, wire) in [
            ([0x41, 0, 0], &[0x41][..]),
            ([0x7D, 0, 0], &[0x7D]),
            ([0x00, 0x21, 0x09], &[0x00, 0x21, 0x09]),
            ([0x00, 0x00, 0x01], &[0x00, 0x00, 0x01]),
        ] {
            let id = ManufacturerId::new(raw).unwrap();
            assert!(
                id.wire_bytes()
                    .iter()
                    .map(|byte| byte.get())
                    .eq(wire.iter().copied())
            );
            let followed = [wire, &[0x55, 0x00]].concat();
            assert_eq!(
                ManufacturerId::split_first(&followed),
                Some((id, &[0x55, 0x00][..]))
            );
        }
    }

    #[test]
    fn a_wire_form_that_is_no_id_is_refused() {
        for bytes in [
            &[][..],
            &[0x00],
            &[0x00, 0x21],
            &[0x00; 3],
            &[0x80],
            &[0x00, 0x80, 0x01],
        ] {
            assert_eq!(ManufacturerId::split_first(bytes), None, "{bytes:02x?}");
        }
    }

    /// A three-byte id is `00 xx yy`.
    #[test]
    fn a_three_byte_id_keeps_its_last_two_bytes() {
        let id = ManufacturerId::try_from(bytes([0x00, 0x21, 0x09])).unwrap();
        assert!(id.is_extended());
        assert_eq!(id.to_bytes(), bytes([0x00, 0x21, 0x09]));
        let top = ManufacturerId::try_from(bytes([0x00, 0x7F, 0x7F])).unwrap();
        assert_eq!(top.to_bytes(), bytes([0, 0x7F, 0x7F]));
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
            Err(ManufacturerIdError::TrailingBytes { first: 0x41 })
        );
        assert_eq!(
            ManufacturerId::try_from(bytes([0x41, 0x00, 0x01])),
            Err(ManufacturerIdError::TrailingBytes { first: 0x41 })
        );
        assert_eq!(
            ManufacturerId::try_from(bytes([0x41, 0x01, 0x00])),
            Err(ManufacturerIdError::TrailingBytes { first: 0x41 })
        );
    }

    /// "System Exclusive ID numbers 7E (Non-Real Time) and 7F (Real Time) are Universal
    /// Exclusive IDs".
    #[test]
    fn the_universal_ids_are_seven_e_and_seven_f() {
        assert_eq!(
            ManufacturerId::UNIVERSAL_NON_REAL_TIME.to_bytes(),
            bytes([0x7E, 0, 0])
        );
        assert_eq!(
            ManufacturerId::UNIVERSAL_REAL_TIME.to_bytes(),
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
    /// Spec: m1/sysex/zero-ids
    #[test]
    fn the_zero_ids_are_refused() {
        assert_eq!(
            ManufacturerId::try_from(bytes([0, 0, 0])),
            Err(ManufacturerIdError::AllZero)
        );
        assert!(ManufacturerId::try_from(bytes([0, 0, 1])).is_ok());
    }

    /// Every id survives the three-byte form, and `00` is no one-byte id.
    #[test]
    fn every_id_survives_the_three_byte_form() {
        assert_eq!(ManufacturerId::one_byte(U7::MIN), None);
        for byte in 1..=127u8 {
            let id = ManufacturerId::one_byte(U7::new(byte).unwrap()).unwrap();
            assert_eq!(ManufacturerId::try_from(id.to_bytes()), Ok(id));
        }
        for high in 0..=127u8 {
            for low in 0..=127u8 {
                let id = ManufacturerId::three_byte(U7::new(high).unwrap(), U7::new(low).unwrap());
                let back = id.map(|id| ManufacturerId::try_from(id.to_bytes()).unwrap());
                assert_eq!(back, id, "{high:#x} {low:#x}");
            }
        }
    }
}
