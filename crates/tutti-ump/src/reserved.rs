//! Numbers the specification has not yet given a meaning, kept as read.

/// A number the specification marks as reserved, kept as it was read.
///
/// *Reserved* means that a later revision may give it a meaning. Keeping it lets your program
/// pass such a message on unchanged. Examples are a Flex Data address of 2 or 3, a key letter
/// of 8 to 15, a Function Block direction of 0, or a controller number that Appendix A leaves
/// open (M2-104 section 2.1.3).
///
/// It is also the error of the `TryFrom<u8>` conversions of fields with a fixed set of values.
///
/// There is no constructor. You get one by decoding, or from [`MaybeReserved::from_raw`].
///
/// With the `serde` feature, deserializing a `Reserved` on its own accepts any byte, even one
/// that a field defines. Deserializing a [`MaybeReserved`] refuses such a byte.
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

    /// Returns the number as it was sent.
    ///
    /// See the example on [`MaybeReserved`].
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// A field with a fixed set of values: a known one, or a reserved number as received.
///
/// Decoding does not fail on a number outside the set, and encoding writes it back unchanged.
/// In code, only the decoder and [`from_raw`](Self::from_raw) build a reserved number. With the
/// `serde` feature, deserializing builds one too, and refuses a number the field defines.
///
/// # Examples
///
/// A Function Block number goes up to 31:
///
/// ```
/// use tutti_ump::function_block::Number;
/// use tutti_ump::reserved::MaybeReserved;
///
/// let five = MaybeReserved::<Number>::from_raw(5);
/// assert_eq!(five.value().map(Number::get), Some(5));
///
/// let forty = MaybeReserved::<Number>::from_raw(40);
/// assert!(matches!(forty, MaybeReserved::Reserved(r) if r.get() == 40));
/// assert_eq!(forty.value(), None);
/// ```
///
/// You cannot write a reserved number into one yourself:
///
/// ```compile_fail,E0423
/// use tutti_ump::reserved::MaybeReserved;
/// use tutti_ump::reserved::Reserved;
/// let _: MaybeReserved<tutti_ump::function_block::Number> = MaybeReserved::Reserved(Reserved(40));
/// ```
///
/// M2-104 section 2.1.3 (Reserved Items).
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
    /// A value the specification defines.
    Value(T),
    /// A number with no meaning yet, as read.
    Reserved(Reserved),
}

impl<T: Copy> MaybeReserved<T> {
    /// Returns the value, or `None` for a reserved number.
    ///
    /// See the example on [`MaybeReserved`].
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
    /// Reads a number that did not come from a packet, such as one an operating system gives you.
    ///
    /// A number outside the set is kept as [`Reserved`], never refused.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::reserved::MaybeReserved;
    /// use tutti_ump::stream::Protocol;
    ///
    /// assert_eq!(MaybeReserved::<Protocol>::from_raw(2), MaybeReserved::Value(Protocol::Midi2));
    /// let unknown = MaybeReserved::<Protocol>::from_raw(0);
    /// assert!(matches!(unknown, MaybeReserved::Reserved(r) if r.get() == 0));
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
    /// Returns the number this field writes into a packet.
    ///
    /// # Examples
    ///
    /// A reserved number comes out as it went in:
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
