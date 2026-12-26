//! Extra information sent with a key press or release (M2-104 section 7.4.14).

use crate::midi2::Pitch;

/// Extra information sent with a Note On or Note Off, such as an exact pitch.
///
/// A MIDI 2.0 key press carries a note number and a velocity. It can also carry one *attribute*,
/// a type number with 16 bits of data (M2-104 section 7.4.14).
///
/// # Examples
///
/// Pressing middle C and asking for it a quarter tone high:
///
/// ```
/// use tutti_ump::midi2::{Attribute, Pitch};
///
/// // 60.5 semitones: 60 in the top 7 bits, half a semitone below them.
/// let sharp = Attribute::Pitch7_9(Pitch::from_q7_9((60 << 9) | 256));
/// assert_eq!(sharp.wire_parts(), (0x03, (60 << 9) | 256));
/// assert_eq!(sharp.pitch().unwrap().to_semitones().get(), 60.5);
/// assert_eq!(Attribute::NoAttributeData.wire_parts(), (0x00, 0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Attribute {
    /// Type `0x00`: no extra information.
    NoAttributeData,
    /// Type `0x01`: a value whose meaning the manufacturer defines.
    ManufacturerSpecific(u16),
    /// Type `0x02`: a value whose meaning the active MIDI-CI Profile defines.
    ProfileSpecific(u16),
    /// Type `0x03`: the pitch of the note.
    ///
    /// The message carries 16 bits: 7 for whole semitones and 9 for the fraction. Encoding keeps the
    /// top 16 bits of the [`Pitch`] ([`Pitch::q7_9`]) and drops a finer fraction.
    Pitch7_9(Pitch),
    /// A type `0x04` to `0xFF`, which the specification does not define.
    ///
    /// The decoder read it, or a MIDI-CI Profile writes it.
    Other(OtherAttribute),
}

impl Attribute {
    /// Returns the attribute type and data as sent (M2-104 section 7.4.1).
    ///
    /// See [`Attribute`] for an example.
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

    /// Returns the pitch of an [`Attribute::Pitch7_9`] (section 7.4.15.3), or `None` for any other.
    ///
    /// See [`Attribute`] for an example.
    #[must_use]
    pub const fn pitch(self) -> Option<Pitch> {
        match self {
            Self::Pitch7_9(pitch) => Some(pitch),
            _ => None,
        }
    }
}

/// An attribute of a type the specification does not define, 4 to 255 (M2-104 Table 8).
///
/// It is either a type added later, or one a MIDI-CI Profile defines. Whether a type is reserved
/// or belongs to a Profile is for that Profile to say.
///
/// # Examples
///
/// ```
/// use tutti_ump::midi2::{Attribute, OtherAttribute};
///
/// let other = OtherAttribute::new(4, 7).unwrap();
/// assert_eq!(Attribute::Other(other).wire_parts(), (4, 7));
/// // Types 0 to 3 have variants of their own.
/// assert!(OtherAttribute::new(3, 7).is_err());
/// ```
///
/// The fields are private, so it cannot be built any other way:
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

/// The error of [`OtherAttribute::new`] for a type of 0 to 3.
///
/// The specification defines those, so use the matching [`Attribute`] variant instead. The value
/// is the refused type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("attribute type {0:#04x} is one M2-104 defines; an other attribute is 0x04 to 0xFF")]
pub struct OtherAttributeError(pub u8);

impl OtherAttribute {
    /// Creates the attribute of type `kind` with `data`.
    ///
    /// # Errors
    ///
    /// Returns [`OtherAttributeError`] if `kind` is below `0x04`, which M2-104 defines.
    ///
    /// # Examples
    ///
    /// See the example on [`OtherAttribute`].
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

    /// Returns the attribute type, `0x04..=0xFF`.
    ///
    /// See the example on [`OtherAttribute`].
    #[must_use]
    pub const fn kind(self) -> u8 {
        self.kind
    }

    /// Returns the attribute data.
    ///
    /// See the example on [`OtherAttribute`].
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
