//! The parameters a channel keeps by number, and what a change names.

use tutti_midi1::parameter_number::{Nrpn, Rpn, three_dimensional_sound};
use tutti_midi1::{U7, U14};
use tutti_ump::midi2::ControlValue;
use tutti_ump::soundfont_nrpn;

use crate::{ChannelItem, Generator};
use tutti_units::Unit;

/// The registered numbers that are items of their own (M2-104 section 7.4.7).
const CHANNEL_VALUES: [Rpn; 7] = [
    Rpn::PITCH_BEND_SENSITIVITY,
    Rpn::CHANNEL_FINE_TUNING,
    Rpn::CHANNEL_COARSE_TUNING,
    Rpn::TUNING_PROGRAM_SELECT,
    Rpn::TUNING_BANK_SELECT,
    Rpn::MODULATION_DEPTH_RANGE,
    Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
];

const fn same(one: Rpn, other: Rpn) -> bool {
    one.bank().get() == other.bank().get() && one.index().get() == other.index().get()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Number {
    Registered(Rpn),
    Assignable(Nrpn),
}

/// A registered or assignable parameter that a channel keeps by its number.
///
/// These are the RPNs and NRPNs that the receiver gives no function of its own: a device's own
/// NRPNs, the RPNs of 3D sound, the MPE Configuration Message on a receiver without MPE. A number
/// that is a [`ChannelValue`](crate::ChannelValue) or a [`Generator`] is read as that item, so it
/// makes no `Parameter`, and neither does the Null Function.
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::Parameter;
/// use tutti_midi_receiver::midi1::U7;
/// use tutti_midi_receiver::midi1::parameter_number::{Nrpn, Rpn};
///
/// let number = Nrpn::new(U7::new(3).unwrap(), U7::new(4).unwrap());
/// let parameter = Parameter::try_from(number).unwrap();
/// assert_eq!(parameter.nrpn(), Some(number));
/// assert_eq!(parameter.rpn(), None);
/// assert!(Parameter::try_from(Rpn::PITCH_BEND_SENSITIVITY).is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Parameter(Number);

impl Parameter {
    /// The parameter `rpn` names, or `None` if it names none ([`ParameterError`]): what
    /// [`TryFrom`] does, for a constant.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::Parameter;
    /// use tutti_midi_receiver::midi1::parameter_number::Rpn;
    ///
    /// assert!(Parameter::registered(Rpn::NULL).is_none());
    /// assert!(Parameter::registered(Rpn::PITCH_BEND_SENSITIVITY).is_none());
    /// ```
    #[must_use]
    pub const fn registered(rpn: Rpn) -> Option<Self> {
        let mut index = 0;
        while index < CHANNEL_VALUES.len() {
            if same(CHANNEL_VALUES[index], rpn) {
                return None;
            }
            index += 1;
        }
        if same(Rpn::NULL, rpn) {
            None
        } else {
            Some(Self(Number::Registered(rpn)))
        }
    }

    /// Returns the registered number, or `None` for an assignable parameter.
    ///
    /// See the [type's example](Self#examples).
    #[must_use]
    pub const fn rpn(self) -> Option<Rpn> {
        match self.0 {
            Number::Registered(rpn) => Some(rpn),
            Number::Assignable(_) => None,
        }
    }

    /// Returns the assignable number, or `None` for a registered parameter.
    ///
    /// See the [type's example](Self#examples).
    #[must_use]
    pub const fn nrpn(self) -> Option<Nrpn> {
        match self.0 {
            Number::Assignable(nrpn) => Some(nrpn),
            Number::Registered(_) => None,
        }
    }

    /// The value a specification gives the parameter at power-up, or `None` where none does:
    /// of the parameters kept by number, the 3D Sound Controllers have one (RP-049 p.4 to p.7).
    pub(crate) fn default_value(self) -> Option<ControlValue> {
        let rpn = self.rpn()?;
        let parameter = three_dimensional_sound::Parameter::from_rpn(rpn)?;
        let data = parameter.default_value().to_data_entry();
        Some(ControlValue::from_registered(rpn.index(), data.to_u14()))
    }

    /// Returns the owner it lies with among a pool's [`OWNERS`](Self::OWNERS), for the channel at
    /// `channel`, and its id there.
    pub(crate) fn place(self, channel: usize) -> (usize, u16) {
        let (kind, bank, index) = match self.0 {
            Number::Registered(rpn) => (0, rpn.bank(), rpn.index()),
            Number::Assignable(nrpn) => (1, nrpn.bank(), nrpn.index()),
        };
        (2 * channel + kind, U14::from_msb_lsb(bank, index).get())
    }

    /// One owner for each kind of number of each channel.
    pub(crate) const OWNERS: usize = 32;

    /// Returns the two owners of the channel at `channel`.
    pub(crate) const fn owners(channel: usize) -> [usize; 2] {
        [2 * channel, 2 * channel + 1]
    }

    /// Returns the parameter a pool keeps with `owner` under `id`.
    pub(crate) fn from_place(owner: usize, id: u16) -> Option<Self> {
        let number = U14::new(id)?;
        let (bank, index): (U7, U7) = (number.msb(), number.lsb());
        Some(Self(if owner.is_multiple_of(2) {
            Number::Registered(Rpn::new(bank, index))
        } else {
            Number::Assignable(Nrpn::new(bank, index))
        }))
    }
}

impl TryFrom<Rpn> for Parameter {
    type Error = ParameterError;

    /// Fails for the Null Function and for a number that is an item of its own.
    fn try_from(rpn: Rpn) -> Result<Self, Self::Error> {
        if rpn.is_null() {
            return Err(ParameterError::Null);
        }
        if CHANNEL_VALUES.contains(&rpn) {
            return Err(ParameterError::HasItem);
        }
        Ok(Self(Number::Registered(rpn)))
    }
}

impl TryFrom<Nrpn> for Parameter {
    type Error = ParameterError;

    /// Fails for the Null Function and for the number of a SoundFont [`Generator`].
    fn try_from(nrpn: Nrpn) -> Result<Self, Self::Error> {
        if nrpn.is_null() {
            return Err(ParameterError::Null);
        }
        if nrpn.bank() == soundfont_nrpn::BANK && Generator::new(nrpn.index().get()).is_some() {
            return Err(ParameterError::HasItem);
        }
        Ok(Self(Number::Assignable(nrpn)))
    }
}

/// Why a number names no [`Parameter`].
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::midi1::parameter_number::Rpn;
/// use tutti_midi_receiver::{Parameter, ParameterError};
///
/// assert_eq!(Parameter::try_from(Rpn::NULL), Err(ParameterError::Null));
/// assert_eq!(
///     Parameter::try_from(Rpn::PITCH_BEND_SENSITIVITY),
///     Err(ParameterError::HasItem),
/// );
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParameterError {
    /// The number is the Null Function.
    Null,
    /// The receiver reads the number as a [`ChannelValue`](crate::ChannelValue) or a [`Generator`].
    HasItem,
}

impl core::fmt::Display for ParameterError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::Null => "the Null Function names no parameter",
            Self::HasItem => "the number is read as an item of its own",
        })
    }
}

impl core::error::Error for ParameterError {}

/// One thing a channel has a value of: what a message changed, or what to return to its start.
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::{ChannelItem, Item, ChannelValue};
///
/// let item = Item::from(ChannelItem::Value(ChannelValue::Program));
/// assert_eq!(item, Item::Channel(ChannelItem::Value(ChannelValue::Program)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    /// A value every channel has.
    Channel(ChannelItem),
    /// A parameter the channel keeps by its number.
    Parameter(Parameter),
}

impl From<ChannelItem> for Item {
    fn from(item: ChannelItem) -> Self {
        Self::Channel(item)
    }
}

impl From<Parameter> for Item {
    fn from(parameter: Parameter) -> Self {
        Self::Parameter(parameter)
    }
}

/// How many [`Parameter`]s the 16 channels of a receiver keep between them, 1 to 1024.
///
/// The receiver looks a parameter up in its channel's list, so this also bounds the work of one
/// message.
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::ParameterCapacity;
///
/// assert_eq!(ParameterCapacity::DEFAULT.get(), 256);
/// assert_eq!(ParameterCapacity::new(0), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(what = "within 1..=1024", valid = |raw| raw >= 1 && raw <= 1024))]
pub struct ParameterCapacity(u16);

impl ParameterCapacity {
    /// Room for 256 parameters, 2 KiB.
    pub const DEFAULT: Self = Self::new(256).unwrap();
}
