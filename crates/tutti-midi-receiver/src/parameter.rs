//! The parameters a channel keeps by number, and what a change names.

use tutti_midi1::parameter_number::{Nrpn, Rpn};
use tutti_midi1::{U7, U14};
use tutti_ump::soundfont_nrpn;

use crate::{ChannelItem, Generator};
use tutti_units::Unit;

/// The registered numbers that are items of their own (M2-104 section 7.4.7).
const SCALARS: [Rpn; 7] = [
    Rpn::PITCH_BEND_SENSITIVITY,
    Rpn::CHANNEL_FINE_TUNING,
    Rpn::CHANNEL_COARSE_TUNING,
    Rpn::TUNING_PROGRAM_SELECT,
    Rpn::TUNING_BANK_SELECT,
    Rpn::MODULATION_DEPTH_RANGE,
    Rpn::SENSITIVITY_OF_PER_NOTE_PITCH_BEND,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Number {
    Registered(Rpn),
    Assignable(Nrpn),
}

/// A registered or assignable parameter that a channel keeps by its number.
///
/// These are the RPNs and NRPNs that the receiver gives no function of its own: a device's own
/// NRPNs, the RPNs of 3D sound, the MPE Configuration Message on a receiver without MPE. A
/// number that is a [`Scalar`](crate::Scalar) or a [`Generator`] is read as that item, so it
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
/// let parameter = Parameter::assignable(number).unwrap();
/// assert_eq!(parameter.as_assignable(), Some(number));
/// assert_eq!(parameter.as_registered(), None);
/// assert_eq!(Parameter::registered(Rpn::PITCH_BEND_SENSITIVITY), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Parameter(Number);

impl Parameter {
    /// Returns the registered parameter `rpn`, or `None` if it is an item of its own or the Null
    /// Function.
    ///
    /// See the [type's example](Self#examples).
    #[must_use]
    pub fn registered(rpn: Rpn) -> Option<Self> {
        (!rpn.is_null() && !SCALARS.contains(&rpn)).then_some(Self(Number::Registered(rpn)))
    }

    /// Returns the assignable parameter `nrpn`, or `None` if it is a SoundFont [`Generator`] or
    /// the Null Function.
    ///
    /// See the [type's example](Self#examples).
    #[must_use]
    pub fn assignable(nrpn: Nrpn) -> Option<Self> {
        let generator =
            nrpn.bank() == soundfont_nrpn::BANK && Generator::new(nrpn.index().get()).is_some();
        (!nrpn.is_null() && !generator).then_some(Self(Number::Assignable(nrpn)))
    }

    /// Returns the registered number, or `None` for an assignable parameter.
    ///
    /// See the [type's example](Self#examples).
    #[must_use]
    pub const fn as_registered(self) -> Option<Rpn> {
        match self.0 {
            Number::Registered(rpn) => Some(rpn),
            Number::Assignable(_) => None,
        }
    }

    /// Returns the assignable number, or `None` for a registered parameter.
    ///
    /// See the [type's example](Self#examples).
    #[must_use]
    pub const fn as_assignable(self) -> Option<Nrpn> {
        match self.0 {
            Number::Assignable(nrpn) => Some(nrpn),
            Number::Registered(_) => None,
        }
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
    pub(crate) fn at(owner: usize, id: u16) -> Option<Self> {
        let number = U14::new(id)?;
        let (bank, index): (U7, U7) = (number.msb(), number.lsb());
        Some(Self(if owner.is_multiple_of(2) {
            Number::Registered(Rpn::new(bank, index))
        } else {
            Number::Assignable(Nrpn::new(bank, index))
        }))
    }
}

/// One thing a channel has a value of: what a message changed, or what to return to its start.
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::{ChannelItem, Item, Scalar};
///
/// let item = Item::from(ChannelItem::Scalar(Scalar::Program));
/// assert_eq!(item, Item::Channel(ChannelItem::Scalar(Scalar::Program)));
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
#[unit(range(what = "within 1..=1024", valid = |raw| raw >= 1 && raw <= 1024))]
pub struct ParameterCapacity(u16);

impl ParameterCapacity {
    /// Room for 256 parameters, 2 KiB.
    pub const DEFAULT: Self = Self::new(256).unwrap();
}
