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

impl IdentityReply {
    /// How many bytes the reply takes with its manufacturer id padded to three.
    pub const BYTES: usize = 11;

    /// The bytes after the manufacturer id.
    const TAIL: usize = 8;

    /// The reply with its manufacturer id padded to three bytes, as MIDI-CI Discovery (M2-101) and
    /// a UMP Device Identity Notification (M2-104 section 7.1.3) carry it: the id, the family and
    /// the member least significant byte first, then the revision.
    ///
    /// ```
    /// use tutti_midi1::device_inquiry::IdentityReply;
    ///
    /// let bytes = [0x00, 0x21, 0x09, 0x34, 0x12, 0x01, 0x00, 1, 2, 3, 4];
    /// let reply = IdentityReply::from_bytes(bytes).unwrap();
    /// assert_eq!(reply.family_code.get(), 0x12 << 7 | 0x34);
    /// assert_eq!(reply.to_bytes(), bytes);
    /// ```
    #[must_use]
    pub const fn to_bytes(&self) -> [u8; Self::BYTES] {
        let [a, b, c] = self.manufacturer.to_bytes();
        let [f, g, m, n, r, s, t, u] = self.tail();
        [a.get(), b.get(), c.get(), f, g, m, n, r, s, t, u]
    }

    /// Reads what [`to_bytes`](Self::to_bytes) writes. `None` when a byte is 128 or more or the
    /// first three are no manufacturer id.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; Self::BYTES]) -> Option<Self> {
        let [a, b, c, f, g, m, n, r, s, t, u] = bytes;
        match ManufacturerId::new([a, b, c]) {
            Some(manufacturer) => Self::from_tail(manufacturer, [f, g, m, n, r, s, t, u]),
            None => None,
        }
    }

    /// The bytes of the reply in a Universal System Exclusive message, whose manufacturer id is one
    /// byte or three ([`ManufacturerId::wire_bytes`]).
    pub fn wire_bytes(&self) -> impl Iterator<Item = u8> {
        let id = self.manufacturer;
        let len = id.wire_bytes().len();
        let id = id.to_bytes().into_iter().take(len).map(U7::get);
        id.chain(self.tail())
    }

    /// How many bytes the reply takes in a Universal System Exclusive message whose manufacturer id
    /// begins with `first`: what [`split_first`](Self::split_first) needs, and
    /// [`wire_bytes`](Self::wire_bytes) writes.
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

    /// Reads the reply that opens `bytes`, as a Universal System Exclusive message carries it, and
    /// returns it with the bytes after it: the inverse of [`wire_bytes`](Self::wire_bytes).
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

    /// The level of four bytes, or `None` when one is 128 or more.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 4]) -> Option<Self> {
        match U7::array(bytes) {
            Some(bytes) => Some(Self(bytes)),
            None => None,
        }
    }

    /// The four bytes as plain bytes, each below 128: the inverse of
    /// [`from_bytes`](Self::from_bytes).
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
