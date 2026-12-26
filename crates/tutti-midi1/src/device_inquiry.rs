//! Asking a device who it is: the Identity Reply of MIDI's Device Inquiry.
//!
//! The host sends an Identity Request and the device answers with its maker and model (MIDI 1.0
//! Device Inquiry, Universal System Exclusive, General Information). A UMP Endpoint, MIDI-CI
//! Discovery and the Universal Identity Reply each carry the answer.

use crate::sysex::ManufacturerId;
use crate::{U7, U14};

/// What a device reports about itself: its manufacturer, family, model and software revision.
///
/// It is the Identity Reply (sub-ID#2 `02`) of a Device Inquiry (MIDI 1.0 Device Inquiry; M2-104
/// section 7.1.3). Every byte is 7 bits. With `serde` the fields are checked when read back.
///
/// # Examples
///
/// ```
/// use tutti_midi1::device_inquiry::IdentityReply;
///
/// let bytes = [0x00, 0x21, 0x09, 0x34, 0x12, 0x01, 0x00, 1, 2, 3, 4];
/// let reply = IdentityReply::from_bytes(bytes).unwrap();
/// assert_eq!(reply.family_code.get(), 0x12 << 7 | 0x34);
/// assert_eq!(reply.to_bytes(), bytes);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct IdentityReply {
    /// The manufacturer's System Exclusive id (on the wire `xx 00 00` or `00 xx yy`).
    pub manufacturer: ManufacturerId,
    /// The device family code: 14 bits, sent least significant byte first.
    pub family_code: U14,
    /// The model within the family: 14 bits, sent least significant byte first.
    pub family_member_code: U14,
    /// The software revision level.
    pub software_revision_level: SoftwareRevisionLevel,
}

impl IdentityReply {
    /// How many bytes [`to_bytes`](Self::to_bytes) writes, with the manufacturer id padded to
    /// three.
    pub const BYTES: usize = 11;

    /// The bytes after the manufacturer id.
    const TAIL: usize = 8;

    /// The reply of a device that has no identity of its own: the manufacturer id
    /// [`MIDI2_NON_COMMERCIAL`](ManufacturerId::MIDI2_NON_COMMERCIAL) (`7C`), with family, model
    /// and revision zero.
    ///
    /// Use it only for a product that earns no money, directly or not: a sold product needs an id
    /// of its own (M2-101 Appendix D). It is a constant and not a `Default` so that taking it is
    /// written out.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::device_inquiry::IdentityReply;
    ///
    /// let bytes = IdentityReply::MIDI2_NON_COMMERCIAL.to_bytes();
    /// assert_eq!(bytes, [0x7C, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    /// ```
    pub const MIDI2_NON_COMMERCIAL: Self = Self {
        manufacturer: ManufacturerId::MIDI2_NON_COMMERCIAL,
        family_code: U14::MIN,
        family_member_code: U14::MIN,
        software_revision_level: SoftwareRevisionLevel([U7::MIN; 4]),
    };

    /// Returns the reply with its manufacturer id padded to three bytes.
    ///
    /// This is how MIDI-CI Discovery (M2-101) and a UMP Device Identity Notification (M2-104
    /// section 7.1.3) carry it: the id, the family and the model least significant byte first, then
    /// the revision.
    ///
    /// # Examples
    ///
    /// See [`IdentityReply`].
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; Self::BYTES] {
        let [a, b, c] = self.manufacturer.to_bytes();
        let [f, g, m, n, r, s, t, u] = self.tail();
        [a.get(), b.get(), c.get(), f, g, m, n, r, s, t, u]
    }

    /// Reads what [`to_bytes`](Self::to_bytes) writes.
    ///
    /// Returns `None` if a byte is 128 or more, or the first three are no manufacturer id.
    ///
    /// # Examples
    ///
    /// See [`IdentityReply`](IdentityReply#examples) for an example.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; Self::BYTES]) -> Option<Self> {
        let [a, b, c, f, g, m, n, r, s, t, u] = bytes;
        match ManufacturerId::new([a, b, c]) {
            Some(manufacturer) => Self::from_tail(manufacturer, [f, g, m, n, r, s, t, u]),
            None => None,
        }
    }

    /// Returns the bytes of the reply as a Universal System Exclusive message carries them.
    ///
    /// The manufacturer id is one byte or three ([`ManufacturerId::wire_bytes`]).
    ///
    /// # Examples
    ///
    /// A one-byte id gives a nine-byte reply:
    ///
    /// ```
    /// use tutti_midi1::device_inquiry::IdentityReply;
    ///
    /// let wire = [0x41, 0x34, 0x12, 0x01, 0x00, 1, 2, 3, 4, 0xF7];
    /// let (reply, rest) = IdentityReply::split_first(&wire).unwrap();
    /// assert_eq!(rest, [0xF7]);
    /// assert!(reply.wire_bytes().eq(wire[..9].iter().copied()));
    /// ```
    pub fn wire_bytes(&self) -> impl Iterator<Item = u8> {
        let id = self.manufacturer;
        let len = id.wire_bytes().len();
        let id = id.to_bytes().into_iter().take(len).map(U7::get);
        id.chain(self.tail())
    }

    /// Returns how many bytes the reply takes when its manufacturer id starts with `first`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::device_inquiry::IdentityReply;
    ///
    /// assert_eq!(IdentityReply::wire_len(0x41), 9);
    /// assert_eq!(IdentityReply::wire_len(0x00), 11);
    /// ```
    #[must_use]
    pub const fn wire_len(first: u8) -> usize {
        ManufacturerId::wire_len(first) + Self::TAIL
    }

    /// Reads the reply at the start of `bytes`, and returns it with the bytes after it.
    ///
    /// It reads what [`wire_bytes`](Self::wire_bytes) writes. Returns `None` if the bytes are cut
    /// short or a byte is not allowed. See [`wire_bytes`](Self::wire_bytes) for an example.
    #[must_use]
    pub fn split_first(bytes: &[u8]) -> Option<(Self, &[u8])> {
        let (manufacturer, rest) = ManufacturerId::split_first(bytes)?;
        let (&tail, rest) = rest.split_first_chunk()?;
        Some((Self::from_tail(manufacturer, tail)?, rest))
    }

    /// What follows the manufacturer id.
    const fn tail(&self) -> [u8; Self::TAIL] {
        let [f, g] = self.family_code.to_le_bytes();
        let [m, n] = self.family_member_code.to_le_bytes();
        let [r, s, t, u] = self.software_revision_level.to_bytes();
        [f, g, m, n, r, s, t, u]
    }

    const fn from_tail(manufacturer: ManufacturerId, tail: [u8; Self::TAIL]) -> Option<Self> {
        let [f, g, m, n, r, s, t, u] = tail;
        match (
            U14::from_le_bytes([f, g]),
            U14::from_le_bytes([m, n]),
            SoftwareRevisionLevel::from_bytes([r, s, t, u]),
        ) {
            (Some(family_code), Some(family_member_code), Some(software_revision_level)) => {
                Some(Self {
                    manufacturer,
                    family_code,
                    family_member_code,
                    software_revision_level,
                })
            }
            _ => None,
        }
    }
}

/// A device's software revision: four 7-bit bytes whose meaning its maker chooses.
///
/// The specification says "Format device specific", "typically the version of software or firmware
/// but may also be the version of hardware" (Device Inquiry; M2-104 section 7.1.3).
///
/// # Examples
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
    /// Takes the four bytes as the device sent them.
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
    /// Returns the four bytes.
    ///
    /// See [`SoftwareRevisionLevel`](SoftwareRevisionLevel#examples) for an example.
    #[must_use]
    pub const fn get(self) -> [U7; 4] {
        self.0
    }

    /// Returns the level in these four bytes, or `None` if one is 128 or more.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::device_inquiry::SoftwareRevisionLevel;
    ///
    /// let level = SoftwareRevisionLevel::from_bytes([1, 2, 3, 4]).unwrap();
    /// assert_eq!(level.to_bytes(), [1, 2, 3, 4]);
    /// assert_eq!(SoftwareRevisionLevel::from_bytes([1, 2, 3, 0x80]), None);
    /// ```
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 4]) -> Option<Self> {
        match U7::array(bytes) {
            Some(bytes) => Some(Self(bytes)),
            None => None,
        }
    }

    /// Returns the four bytes as plain bytes, each below 128.
    ///
    /// See [`from_bytes`](Self::from_bytes) for an example.
    #[must_use]
    pub const fn to_bytes(self) -> [u8; 4] {
        let [a, b, c, d] = self.0;
        [a.get(), b.get(), c.get(), d.get()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MIDI 1.0, Device Inquiry: `mm ff ff dd dd ss ss ss ss`, with the family and the member LSB
    /// first, and `00 mm mm` for an extended id.
    #[test]
    fn the_wire_form_has_the_id_of_one_byte_or_three() {
        let tail = [0x34, 0x12, 0x01, 0x02, 1, 2, 3, 4];
        for (id, padded) in [
            (&[0x41][..], [0x41, 0, 0]),
            (&[0x00, 0x21, 0x09], [0x00, 0x21, 0x09]),
        ] {
            let wire = [id, &tail, &[0x55]].concat();
            let (reply, rest) = IdentityReply::split_first(&wire).unwrap();
            assert_eq!(rest, [0x55]);
            assert_eq!(reply.family_code.get(), 0x12 << 7 | 0x34);
            assert_eq!(reply.family_member_code.get(), 0x02 << 7 | 0x01);
            assert_eq!(reply.software_revision_level.to_bytes(), [1, 2, 3, 4]);
            assert!(
                reply
                    .wire_bytes()
                    .eq(wire[..wire.len() - 1].iter().copied())
            );
            let bytes: [u8; 11] = [&padded[..], &tail].concat().try_into().unwrap();
            assert_eq!(reply.to_bytes(), bytes);
            assert_eq!(IdentityReply::from_bytes(bytes), Some(reply));
        }
    }

    /// Every byte is a data byte, and the first three are an id.
    #[test]
    fn a_byte_that_is_no_data_is_refused_wherever_it_is() {
        let good = [0x00, 0x21, 0x09, 0, 0, 0, 0, 0, 0, 0, 0];
        assert!(IdentityReply::from_bytes(good).is_some());
        for at in 0..good.len() {
            let mut bad = good;
            bad[at] = 0x80;
            assert_eq!(IdentityReply::from_bytes(bad), None, "byte {at}");
            assert_eq!(IdentityReply::split_first(&bad), None, "byte {at}");
        }
        assert_eq!(IdentityReply::from_bytes([0; 11]), None);
        assert_eq!(IdentityReply::split_first(&good[..10]), None);
    }
}
