//! A value a spec table reserves, as the decoder reads it.

/// A value a table of M2-104 reserves, read from the wire: a Flex Data address
/// of 2 or 3, a key letter of 8 to 15, a Function Block direction of 0, a
/// controller number Appendix A leaves open, and so on.
///
/// Only the decoder and [`Field::from_raw`] build one. A caller names a
/// reserved value (M2-104 §2.1.3) only by reading one, with the decoder or
/// [`Field::from_raw`]: every message a caller constructs
/// otherwise encodes a defined value. A message read from the wire keeps its reserved value and
/// re-encodes exactly, so a forwarder passes a later revision's message on
/// unchanged.
///
/// It implements [`Error`](core::error::Error) so a caller that needs a defined
/// value can return it, but it is not named `...Error`: a reserved value is
/// data the decoder keeps and a receiver forwards, not a failure.
///
/// ```compile_fail,E0423
/// use tutti_ump::reserved::Reserved;
/// let _ = Reserved(2);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
#[error("reserved value {0:#04x}")]
pub struct Reserved(u8);

impl Reserved {
    pub(crate) const fn wire(raw: u8) -> Self {
        Self(raw)
    }

    /// The reserved value as the wire carried it.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// A field a table bounds, as read from the wire: a value in range, or the
/// [`Reserved`] raw outside it. Only the decoder and [`Field::from_raw`] build the
/// second, so a caller names a reserved raw only by reading one, and a message a
/// receiver read re-encodes exactly.
///
/// ```compile_fail,E0423
/// use tutti_ump::reserved::Field;
/// use tutti_ump::reserved::Reserved;
/// let _: Field<tutti_ump::function_block::Id> = Field::Reserved(Reserved(40));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(
        try_from = "FieldRepr<T>",
        bound(deserialize = "T: serde::Deserialize<'de> + TryFrom<u8>")
    )
)]
pub enum Field<T> {
    /// A value in range.
    Value(T),
    /// A raw outside the range, as read.
    Reserved(Reserved),
}

impl<T: Copy> Field<T> {
    /// The value, or `None` for a reserved raw.
    #[must_use]
    pub const fn value(self) -> Option<T> {
        match self {
            Self::Value(value) => Some(value),
            Self::Reserved(_) => None,
        }
    }

    /// The field of the checked `value`, or the reserved `raw` it came from.
    pub(crate) const fn read(value: Option<T>, raw: u8) -> Self {
        match value {
            Some(value) => Self::Value(value),
            None => Self::Reserved(Reserved::wire(raw)),
        }
    }

    /// The raw byte: `get` of the value, or the reserved raw.
    pub(crate) fn raw(self, get: impl FnOnce(T) -> u8) -> u8 {
        match self {
            Self::Value(value) => get(value),
            Self::Reserved(reserved) => reserved.get(),
        }
    }
}

impl<T: Copy + TryFrom<u8>> Field<T> {
    /// The field of a raw read from somewhere other than a packet (a number an
    /// operating system holds, say): the value when it is in range, else the
    /// [`Reserved`] raw as read. A raw the table does not define is kept as
    /// [`Reserved`], never refused, so it writes back unchanged.
    ///
    /// ```
    /// use tutti_ump::reserved::Field;
    /// use tutti_ump::stream::Protocol;
    ///
    /// assert_eq!(Field::<Protocol>::from_raw(2), Field::Value(Protocol::Midi2));
    /// assert!(matches!(Field::<Protocol>::from_raw(0), Field::Reserved(r) if r.get() == 0));
    /// ```
    #[must_use]
    pub fn from_raw(raw: u8) -> Self {
        match T::try_from(raw) {
            Ok(value) => Self::Value(value),
            Err(_) => Self::Reserved(Reserved::wire(raw)),
        }
    }
}

impl<T: Copy> Field<T>
where
    u8: From<T>,
{
    /// The raw byte this field writes: the value's byte, or the [`Reserved`] raw
    /// as read, so a field read with [`from_raw`](Self::from_raw) writes back
    /// unchanged.
    ///
    /// ```
    /// use tutti_ump::reserved::Field;
    /// use tutti_ump::stream::Protocol;
    ///
    /// assert_eq!(Field::Value(Protocol::Midi2).to_raw(), 2);
    /// assert_eq!(Field::<Protocol>::from_raw(0).to_raw(), 0);
    /// ```
    #[must_use]
    pub fn to_raw(self) -> u8 {
        self.raw(u8::from)
    }
}

impl<T> From<T> for Field<T> {
    fn from(value: T) -> Self {
        Self::Value(value)
    }
}

/// Why a serialized [`Field::Reserved`] is refused: its raw is one the field's
/// table defines, so it is a value and no reserved raw.
#[cfg(feature = "serde")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("{0:#04x} is in the field's range, so it is no reserved raw")]
struct DefinedValueError(u8);

/// The serde form of a [`Field`], read back through the table's own check.
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
enum FieldRepr<T> {
    Value(T),
    Reserved(Reserved),
}

#[cfg(feature = "serde")]
impl<T: TryFrom<u8>> TryFrom<FieldRepr<T>> for Field<T> {
    type Error = DefinedValueError;

    fn try_from(repr: FieldRepr<T>) -> Result<Self, Self::Error> {
        match repr {
            FieldRepr::Value(value) => Ok(Self::Value(value)),
            FieldRepr::Reserved(reserved) if T::try_from(reserved.get()).is_err() => {
                Ok(Self::Reserved(reserved))
            }
            FieldRepr::Reserved(reserved) => Err(DefinedValueError(reserved.get())),
        }
    }
}
