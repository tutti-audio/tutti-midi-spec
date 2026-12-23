//! Values the specification reserves, kept as the decoder read them.

/// A value that the specification marks as reserved, kept exactly as read so a message from
/// a newer revision can be forwarded unchanged: for example a Flex Data address of 2 or 3, a
/// key letter of 8 to 15, a Function Block direction of 0, or a controller number Appendix A
/// leaves open (M2-104 section 2.1.3).
///
/// A program cannot construct one; it only comes from decoding (or [`MaybeReserved::from_raw`]). Use
/// [`get`](Self::get) for the raw number. A message read from the wire keeps its reserved
/// value and re-encodes exactly.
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
    pub(crate) const fn from_wire(raw: u8) -> Self {
        Self(raw)
    }

    /// The reserved value as the wire carried it.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// A field of a message that has a fixed set of valid values: either a
/// [`Value`](MaybeReserved::Value) of type `T`, or a [`Reserved`](MaybeReserved::Reserved) number outside the
/// set, as received.
///
/// M2-104 section 2.1.3 (Reserved Items).
///
/// Only the decoder and [`MaybeReserved::from_raw`] build a `Reserved`, so a message a receiver read
/// re-encodes exactly.
///
/// # Examples
///
/// ```
/// use tutti_ump::function_block::Number;
/// use tutti_ump::reserved::MaybeReserved;
///
/// assert!(matches!(MaybeReserved::<Number>::from_raw(5), MaybeReserved::Value(id) if id.get() == 5));
/// assert!(matches!(MaybeReserved::<Number>::from_raw(40), MaybeReserved::Reserved(r) if r.get() == 40));
/// ```
///
/// ```compile_fail,E0423
/// use tutti_ump::reserved::MaybeReserved;
/// use tutti_ump::reserved::Reserved;
/// let _: MaybeReserved<tutti_ump::function_block::Number> = MaybeReserved::Reserved(Reserved(40));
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
pub enum MaybeReserved<T> {
    /// A value in range.
    Value(T),
    /// A raw outside the range, as read.
    Reserved(Reserved),
}

impl<T: Copy> MaybeReserved<T> {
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
            None => Self::Reserved(Reserved::from_wire(raw)),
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

impl<T: Copy + TryFrom<u8>> MaybeReserved<T> {
    /// The field of a raw read from somewhere other than a packet (a number an
    /// operating system holds, say): the value when it is in range, else the
    /// [`Reserved`] raw as read. A raw the table does not define is kept as
    /// [`Reserved`], never refused, so it writes back unchanged.
    ///
    /// ```
    /// use tutti_ump::reserved::MaybeReserved;
    /// use tutti_ump::stream::Protocol;
    ///
    /// assert_eq!(MaybeReserved::<Protocol>::from_raw(2), MaybeReserved::Value(Protocol::Midi2));
    /// assert!(matches!(MaybeReserved::<Protocol>::from_raw(0), MaybeReserved::Reserved(r) if r.get() == 0));
    /// ```
    #[must_use]
    pub fn from_raw(raw: u8) -> Self {
        match T::try_from(raw) {
            Ok(value) => Self::Value(value),
            Err(_) => Self::Reserved(Reserved::from_wire(raw)),
        }
    }
}

impl<T: Copy> MaybeReserved<T>
where
    u8: From<T>,
{
    /// The raw byte this field writes: the value's byte, or the [`Reserved`] raw
    /// as read, so a field read with [`from_raw`](Self::from_raw) writes back
    /// unchanged.
    ///
    /// ```
    /// use tutti_ump::reserved::MaybeReserved;
    /// use tutti_ump::stream::Protocol;
    ///
    /// assert_eq!(MaybeReserved::Value(Protocol::Midi2).to_raw(), 2);
    /// assert_eq!(MaybeReserved::<Protocol>::from_raw(0).to_raw(), 0);
    /// ```
    #[must_use]
    pub fn to_raw(self) -> u8 {
        self.raw(u8::from)
    }
}

impl<T> From<T> for MaybeReserved<T> {
    fn from(value: T) -> Self {
        Self::Value(value)
    }
}

/// Why a serialized [`MaybeReserved::Reserved`] is refused: its raw is one the field's
/// table defines, so it is a value and no reserved raw.
#[cfg(feature = "serde")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("{0:#04x} is in the field's range, so it is no reserved raw")]
struct DefinedValueError(u8);

/// The serde form of a [`MaybeReserved`], read back through the table's own check.
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
enum FieldRepr<T> {
    Value(T),
    Reserved(Reserved),
}

#[cfg(feature = "serde")]
impl<T: TryFrom<u8>> TryFrom<FieldRepr<T>> for MaybeReserved<T> {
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
