//! The numbers and tags of a Function Block (M2-104 sections 6 and 7.1.8).

use crate::function_block;
use crate::reserved::MaybeReserved;
use crate::reserved::Reserved;
use tutti_units::Unit;

/// A Function Block number (`0..=31`). A reserved number read from the
/// wire is a [`MaybeReserved::Reserved`], not a value of
/// this type.
///
/// M2-104 section 7.1.8 (Function Block Number).
///
/// # Examples
///
/// ```
/// use tutti_ump::function_block::Number;
///
/// assert!(Number::new(31).is_some());
/// assert!(Number::new(32).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 0, max = 31))]
pub struct Number(u8);

impl tutti_midi_set::Slot for Number {
    type Bits = u32;

    const SLOTS: u32 = u32::MAX;

    fn position(self) -> u8 {
        self.get()
    }

    fn from_position(slot: u8) -> Option<Self> {
        Number::new(slot)
    }
}

/// How many Groups a Function Block spans (`1..=16`). A reserved count read
/// from the wire is a [`MaybeReserved::Reserved`].
///
/// M2-104 section 7.1.8 (Number of Groups Spanned).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 1, max = 16))]
pub struct GroupsSpanned(u8);

/// How many Function Blocks an Endpoint Info Notification declares
/// (`0..=32`, M2-104 section 7.1.2). A reserved count (`33..=127`) read from the
/// wire is a [`MaybeReserved::Reserved`],
/// not a value of this type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 0, max = 32))]
pub struct Count(u8);

impl function_block::Count {
    /// One Function Block.
    pub const ONE: Self = Self(1);

    /// The most blocks, as an array's length.
    pub(crate) const MOST: usize = Self::MAX.0 as usize;

    /// The ids of the declared blocks: an Endpoint that declares `count` blocks numbers them
    /// from 0 (M2-104 section 7.1.2, the Function Block Info Notification numbers).
    ///
    /// ```
    ///
    /// let count = tutti_ump::function_block::Count::new(2).unwrap();
    /// assert_eq!(
    ///     count.ids().collect::<Vec<_>>(),
    ///     [tutti_ump::function_block::Number::new(0).unwrap(), tutti_ump::function_block::Number::new(1).unwrap()]
    /// );
    /// ```
    pub fn ids(self) -> impl Iterator<Item = function_block::Number> + Clone {
        (0..self.0).filter_map(function_block::Number::new)
    }
}

/// A Function Block's connection direction (section 7.1.8), from the device's own side; `0b00` is
/// reserved, a [`MaybeReserved::Reserved`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Direction {
    /// Receives only (`0b01`).
    Input = 0b01,
    /// Transmits only (`0b10`).
    Output = 0b10,
    /// Both (`0b11`).
    Bidirectional = 0b11,
}

impl function_block::Direction {
    /// Whether a block of this direction receives (section 7.1.8): an Input or Bidirectional one.
    #[must_use]
    pub const fn receives(self) -> bool {
        matches!(self, Self::Input | Self::Bidirectional)
    }
}

impl TryFrom<u8> for function_block::Direction {
    type Error = Reserved;

    /// The direction a value names: `0b01` input, `0b10` output, `0b11`
    /// bidirectional, any other value the reserved raw.
    fn try_from(raw: u8) -> Result<Self, Reserved> {
        match raw {
            0b01 => Ok(Self::Input),
            0b10 => Ok(Self::Output),
            0b11 => Ok(Self::Bidirectional),
            n => Err(Reserved::from_wire(n)),
        }
    }
}

impl From<function_block::Direction> for u8 {
    fn from(direction: function_block::Direction) -> u8 {
        direction as u8
    }
}

/// A hint to a user interface about whether a Function Block mainly sends, mainly receives,
/// or both (M2-104 section 7.1.8, Figure 22: two bits).
///
/// [`TryFrom<u8>`] reads a value the field holds (`0` to `3`); any other number is returned
/// as a [`Reserved`], though the two-bit field never holds one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum UserInterfaceHint {
    /// Unknown or undeclared (`0`).
    Unknown = 0,
    /// Mainly a receiver (`1`).
    Receiver = 1,
    /// Mainly a sender (`2`).
    Sender = 2,
    /// Both (`3`).
    Both = 3,
}

impl UserInterfaceHint {
    /// The hint the two low bits of `raw` name (`0` unknown, `1` receiver, `2` sender, `3`
    /// both): the wire carries two bits, so the bits above them are not part of it.
    ///
    /// ```
    /// use tutti_ump::function_block::UserInterfaceHint;
    ///
    /// assert_eq!(UserInterfaceHint::masked(2), UserInterfaceHint::Sender);
    /// assert_eq!(UserInterfaceHint::masked(0b101), UserInterfaceHint::Receiver);
    /// ```
    #[must_use]
    pub const fn masked(raw: u32) -> Self {
        match raw & 0x3 {
            0 => Self::Unknown,
            1 => Self::Receiver,
            2 => Self::Sender,
            _ => Self::Both,
        }
    }
}

impl TryFrom<u8> for UserInterfaceHint {
    type Error = Reserved;

    /// The hint a field value names: `0` unknown, `1` receiver, `2` sender, `3` both, any
    /// other value the reserved raw (a value of the two-bit field is never one).
    fn try_from(raw: u8) -> Result<Self, Reserved> {
        match raw {
            0 => Ok(Self::Unknown),
            1 => Ok(Self::Receiver),
            2 => Ok(Self::Sender),
            3 => Ok(Self::Both),
            n => Err(Reserved::from_wire(n)),
        }
    }
}

impl From<UserInterfaceHint> for u8 {
    fn from(hint: UserInterfaceHint) -> u8 {
        hint as u8
    }
}

/// How a Function Block that is a MIDI 1.0 port limits its bandwidth (the MIDI 1.0 field of
/// M2-104 section 7.1.8: `0x01` and `0x02`). `0x00` is no port, which is `None` where a
/// bandwidth is optional, and `0x03` is reserved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Midi1Bandwidth {
    /// A MIDI 1.0 port at full speed (`0x01`).
    Unrestricted = 1,
    /// A MIDI 1.0 port limited to 31.25 kbit/s, the speed of a MIDI 1.0 cable (`0x02`).
    Restricted = 2,
}

impl Midi1Bandwidth {
    /// The port status a Function Block Info byte reads as: `None` for `0` (no MIDI 1.0 port),
    /// the bandwidth when it is one, else the reserved raw as read.
    ///
    /// ```
    /// use tutti_ump::reserved::MaybeReserved;
    /// use tutti_ump::function_block::Midi1Bandwidth;
    ///
    /// assert_eq!(Midi1Bandwidth::from_raw(0), None);
    /// assert_eq!(
    ///     Midi1Bandwidth::from_raw(2),
    ///     Some(MaybeReserved::Value(Midi1Bandwidth::Restricted)),
    /// );
    /// assert!(matches!(Midi1Bandwidth::from_raw(3), Some(MaybeReserved::Reserved(_))));
    /// ```
    #[must_use]
    pub fn from_raw(raw: u8) -> Option<MaybeReserved<Self>> {
        (raw != 0).then(|| MaybeReserved::from_raw(raw))
    }

    /// The Function Block Info byte of `port`: the inverse of [`read`](Self::from_raw).
    ///
    /// ```
    /// use tutti_ump::function_block::Midi1Bandwidth;
    ///
    /// assert_eq!(Midi1Bandwidth::to_raw(None), 0);
    /// assert_eq!(Midi1Bandwidth::to_raw(Midi1Bandwidth::from_raw(2)), 2);
    /// assert_eq!(Midi1Bandwidth::to_raw(Midi1Bandwidth::from_raw(3)), 3);
    /// ```
    #[must_use]
    pub fn to_raw(port: Option<MaybeReserved<Self>>) -> u8 {
        port.map_or(0, MaybeReserved::to_raw)
    }
}

impl TryFrom<u8> for Midi1Bandwidth {
    type Error = Reserved;

    /// The bandwidth a value names: `1` unrestricted, `2` restricted, any other value the
    /// reserved raw (`0` is no port, which is no bandwidth).
    fn try_from(raw: u8) -> Result<Self, Reserved> {
        match raw {
            1 => Ok(Self::Unrestricted),
            2 => Ok(Self::Restricted),
            n => Err(Reserved::from_wire(n)),
        }
    }
}

impl From<Midi1Bandwidth> for u8 {
    fn from(bandwidth: Midi1Bandwidth) -> u8 {
        bandwidth as u8
    }
}
