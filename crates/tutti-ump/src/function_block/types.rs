//! The numbers and settings of a Function Block (M2-104 sections 6 and 7.1.8).

use crate::function_block;
use crate::reserved::MaybeReserved;
use crate::reserved::Reserved;
use tutti_units::Unit;

/// The number of a Function Block, 0 to 31.
///
/// A reserved number read from a message is a [`MaybeReserved::Reserved`], not one of these
/// (M2-104 section 7.1.8).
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

/// How many Groups a Function Block covers, 1 to 16.
///
/// A reserved count read from a message is a [`MaybeReserved::Reserved`] (M2-104 section 7.1.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 1, max = 16))]
pub struct GroupsSpanned(u8);

/// How many Function Blocks an Endpoint has, 0 to 32 (M2-104 section 7.1.2).
///
/// A reserved count (`33` to `127`) read from a message is a [`MaybeReserved::Reserved`], not one
/// of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(min = 0, max = 32))]
pub struct Count(u8);

impl function_block::Count {
    /// One Function Block.
    pub const ONE: Self = Self(1);

    /// The most blocks, as an array's length.
    pub(crate) const MOST: usize = Self::MAX.0 as usize;

    /// Returns the block numbers of an Endpoint with this many blocks, from 0 (M2-104 section
    /// 7.1.2).
    ///
    /// # Examples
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

/// Whether a Function Block receives, sends or both, seen from the device (M2-104 section 7.1.8).
///
/// `0b00` is reserved and reads as a [`MaybeReserved::Reserved`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Direction {
    /// The device only receives (`0b01`).
    Input = 0b01,
    /// The device only sends (`0b10`).
    Output = 0b10,
    /// Both (`0b11`).
    Bidirectional = 0b11,
}

impl function_block::Direction {
    /// Returns `true` for an Input or Bidirectional block (section 7.1.8).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::function_block::Direction;
    ///
    /// assert!(Direction::Input.receives());
    /// assert!(Direction::Bidirectional.receives());
    /// assert!(!Direction::Output.receives());
    /// ```
    #[must_use]
    pub const fn receives(self) -> bool {
        matches!(self, Self::Input | Self::Bidirectional)
    }
}

impl TryFrom<u8> for function_block::Direction {
    type Error = Reserved;

    /// Reads `0b01` as input, `0b10` as output and `0b11` as bidirectional. Any other value is
    /// returned as the reserved raw.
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

/// A hint to a user interface about whether a Function Block mainly sends, mainly receives, or
/// both.
///
/// The message has two bits for it (M2-104 section 7.1.8, Figure 22). `TryFrom<u8>` reads 0 to 3,
/// and returns any other number as a [`Reserved`], which the two bits never hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum UserInterfaceHint {
    /// Not said (`0`).
    Unknown = 0,
    /// Mainly receives (`1`).
    Receiver = 1,
    /// Mainly sends (`2`).
    Sender = 2,
    /// Both (`3`).
    Both = 3,
}

impl UserInterfaceHint {
    /// Reads the hint from the low two bits of `raw` (`0` unknown, `1` receiver, `2` sender,
    /// `3` both). Higher bits are ignored.
    ///
    /// # Examples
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

    /// Reads `0` to `3`; any other value is returned as the reserved raw.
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

/// The speed of a Function Block that is a MIDI 1.0 port, the older kind of connection (M2-104
/// section 7.1.8).
///
/// `0x00` means no port, which is `None` where a bandwidth is optional. `0x03` is reserved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Midi1Bandwidth {
    /// A port at full speed (`0x01`).
    Unrestricted = 1,
    /// A port limited to 31.25 kbit/s, the speed of a MIDI 1.0 cable (`0x02`).
    Restricted = 2,
}

impl Midi1Bandwidth {
    /// Reads the byte of a Function Block Info: `None` for `0` (no MIDI 1.0 port), else the
    /// bandwidth, or the reserved number as read.
    ///
    /// # Examples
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

    /// Returns the Function Block Info byte for `port`, the inverse of
    /// [`from_raw`](Self::from_raw).
    ///
    /// # Examples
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

    /// Reads `1` as unrestricted and `2` as restricted. Any other value is returned as the reserved
    /// raw (`0` is no port, so no bandwidth).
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
