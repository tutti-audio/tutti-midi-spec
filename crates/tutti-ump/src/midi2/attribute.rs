//! A Note On or Note Off attribute (M2-104 section 7.4.14).

use crate::midi2::Pitch;

/// Extra information sent with a MIDI 2.0 Note On or Note Off, such as a pitch or a
/// manufacturer-specific value (M2-104 section 7.4.14). An attribute type of `0x00` carries no
/// data; types `0x04` to `0xFF` are [`OtherAttribute`]s.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Attribute {
    /// Type `0x00`.
    NoAttributeData,
    /// Type `0x01`: manufacturer specific.
    ManufacturerSpecific(u16),
    /// Type `0x02`: specific to the active MIDI-CI Profile.
    ProfileSpecific(u16),
    /// Type `0x03`: a pitch for the note, as a [`Pitch`]. On the wire it has 16 bits (7
    /// integer and 9 fractional, in semitones); encoding keeps the top 16 bits of the
    /// [`Pitch`] ([`Pitch::q7_9`]) and drops a finer fraction.
    Pitch7_9(Pitch),
    /// A type `0x04` to `0xFF`, which the specification does not define: one the decoder read,
    /// or one a MIDI-CI Profile writes.
    Other(OtherAttribute),
}

impl Attribute {
    /// The attribute type and data as they lie on the wire (M2-104 section 7.4.1).
    #[must_use]
    pub const fn wire_parts(self) -> (u8, u16) {
        match self {
            Self::NoAttributeData => (0x00, 0),
            Self::ManufacturerSpecific(data) => (0x01, data),
            Self::ProfileSpecific(data) => (0x02, data),
            Self::Pitch7_9(pitch) => (0x03, pitch.q7_9()),
            Self::Other(o) => (o.kind(), o.data()),
        }
    }

    /// The pitch of an [`Attribute::Pitch7_9`] (section 7.4.15.3), or `None` for any other
    /// attribute.
    #[must_use]
    pub const fn pitch(self) -> Option<Pitch> {
        match self {
            Self::Pitch7_9(pitch) => Some(pitch),
            _ => None,
        }
    }
}

/// An attribute whose type the specification does not define (4 to 255, M2-104 Table 8):
/// either a type added later, or one a MIDI-CI Profile defines. Whether a type is reserved or
/// a Profile's is that Profile's judgment, not the type's. Create one with
/// [`OtherAttribute::new`].
///
/// ```compile_fail,E0451
/// use tutti_ump::midi2::OtherAttribute;
/// let _ = OtherAttribute { kind: 4, data: 0 };
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "(u8, u16)", into = "(u8, u16)"))]
pub struct OtherAttribute {
    kind: u8,
    data: u16,
}

/// The error returned by [`OtherAttribute::new`] when the type is 0 to 3, which the
/// specification defines; use the matching [`Attribute`] variant instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("attribute type {0:#04x} is one M2-104 defines; an other attribute is 0x04 to 0xFF")]
pub struct OtherAttributeError(pub u8);

impl OtherAttribute {
    /// The attribute of type `kind` and `data`.
    ///
    /// # Errors
    ///
    /// [`OtherAttributeError`] for a `kind` below `0x04`, which M2-104 defines.
    pub const fn new(kind: u8, data: u16) -> Result<Self, OtherAttributeError> {
        if kind < 0x04 {
            Err(OtherAttributeError(kind))
        } else {
            Ok(Self { kind, data })
        }
    }

    /// A type the decoder has already matched against `0x00..=0x03`.
    pub(crate) const fn wire(kind: u8, data: u16) -> Self {
        debug_assert!(kind >= 0x04);
        Self { kind, data }
    }

    /// The attribute type, `0x04..=0xFF`.
    #[must_use]
    pub const fn kind(self) -> u8 {
        self.kind
    }

    /// The attribute data.
    #[must_use]
    pub const fn data(self) -> u16 {
        self.data
    }
}

/// The `(kind, data)` pair, the serde form.
impl TryFrom<(u8, u16)> for OtherAttribute {
    type Error = OtherAttributeError;

    fn try_from((kind, data): (u8, u16)) -> Result<Self, Self::Error> {
        Self::new(kind, data)
    }
}

impl From<OtherAttribute> for (u8, u16) {
    fn from(attribute: OtherAttribute) -> Self {
        (attribute.kind, attribute.data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_other_attribute_is_a_type_from_four_up() {
        for kind in 0..4 {
            assert_eq!(OtherAttribute::new(kind, 7), Err(OtherAttributeError(kind)));
            assert_eq!(
                OtherAttribute::try_from((kind, 7)),
                Err(OtherAttributeError(kind))
            );
        }
        for kind in 4..=u8::MAX {
            let other = OtherAttribute::new(kind, 7).unwrap();
            assert_eq!((other.kind(), other.data()), (kind, 7));
            assert_eq!(<(u8, u16)>::from(other), (kind, 7));
        }
    }

    #[test]
    fn only_the_pitch_attribute_has_a_pitch() {
        assert_eq!(
            Attribute::Pitch7_9(Pitch::from_q7_9(61 << 9)).pitch(),
            Some(Pitch::from_q7_25(61 << 25))
        );
        assert_eq!(Attribute::NoAttributeData.pitch(), None);
        assert_eq!(Attribute::ManufacturerSpecific(61 << 9).pitch(), None);
        assert_eq!(Attribute::Other(OtherAttribute::wire(4, 1)).pitch(), None);
    }
}
