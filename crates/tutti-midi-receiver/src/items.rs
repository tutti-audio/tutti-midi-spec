//! The names of what a channel keeps, so that one value can be compared, copied and sent.

#![deny(clippy::wildcard_enum_match_arm)]

use core::ops::{BitOr, BitOrAssign};

use tutti_midi1::control_change::ControllerNumber;
use tutti_ump::soundfont_nrpn;
use tutti_units::Unit;

/// Declares a fieldless enum and the list of all its variants from one list, so that a variant
/// cannot be missing from the list.
macro_rules! listed {
    ($(#[$meta:meta])* $name:ident { $($(#[$doc:meta])* $variant:ident,)* }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$doc])* $variant,)*
        }

        impl $name {
            /// Every value, in the order of its declaration.
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];
        }
    };
}

listed! {
    /// A value of a channel that is not one of many of its kind.
    ChannelValue {
        /// The program and its bank.
        Program,
        /// The Channel Pressure.
        Pressure,
        /// The Pitch Bend.
        PitchBend,
        /// The Pitch Bend Sensitivity, RPN 00/00.
        PitchBendSensitivity,
        /// The Channel Fine Tuning, RPN 00/01.
        FineTuning,
        /// The Channel Coarse Tuning, RPN 00/02.
        CoarseTuning,
        /// The Tuning Program Select, RPN 00/03.
        TuningProgram,
        /// The Tuning Bank Select, RPN 00/04.
        TuningBank,
        /// The Modulation Depth Range, RPN 00/05.
        ModulationDepthRange,
        /// The Per-Note Pitch Bend Sensitivity, RPN 00/07.
        PerNotePitchBendSensitivity,
        /// Whether the channel is in an Omni On mode.
        Omni,
        /// Whether the channel is in a Mono mode.
        Mono,
        /// The key the next note glides from, CC 84.
        PortamentoSource,
        /// Local Control (CC 122): whether the device's own keyboard sounds it.
        LocalControl,
    }
}

/// A controller number that keeps a value of its own.
///
/// It is none of CC 0, 6, 32, 38, 98 to 101 (selections and their data), 84, 88, 96 and 97
/// (commands) and 120 to 127 (Channel Mode).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DataController(ControllerNumber);

impl DataController {
    /// Returns `controller` as a data controller, or `None` if it keeps no value.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::DataController;
    /// use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    ///
    /// assert!(DataController::new(ControllerNumber::PAN).is_some());
    /// assert!(DataController::new(ControllerNumber::DATA_ENTRY_MSB).is_none());
    /// ```
    #[must_use]
    pub const fn new(controller: ControllerNumber) -> Option<Self> {
        let number = controller.get();
        if matches!(number, 0 | 6 | 32 | 38 | 84 | 88 | 96..=101 | 120..) {
            None
        } else {
            Some(Self(controller))
        }
    }

    /// Returns the controller number.
    #[must_use]
    pub const fn get(self) -> ControllerNumber {
        self.0
    }

    fn all() -> impl Iterator<Item = Self> {
        (0..=127)
            .filter_map(ControllerNumber::new)
            .filter_map(Self::new)
    }
}

/// The number of a SoundFont generator, below 100.
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::Generator;
///
/// assert_eq!(Generator::new(8).map(Generator::get), Some(8));
/// assert_eq!(Generator::new(100), None);
/// assert!(Generator::try_from(100).is_err());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(what = "a generator number below 100", valid = |raw| (raw as usize) < soundfont_nrpn::GENERATORS))]
pub struct Generator(u8);

impl Generator {
    fn all() -> impl Iterator<Item = Self> {
        (0..=u8::MAX).map_while(Self::new)
    }
}

/// One value that each channel has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChannelItem {
    /// A value of the channel that has a name of its own.
    Value(ChannelValue),
    /// A controller's value.
    Controller(DataController),
    /// A SoundFont generator's offset.
    Generator(Generator),
}

/// The rank of the pedals, the last.
pub(crate) const LAST_RANK: u8 = 8;

/// Where each family's bits begin in an [`ItemSet`].
const CONTROLLER_BITS: usize = 16;
const GENERATOR_BITS: usize = CONTROLLER_BITS + 128;
const BITS: usize = 256;

const _: () = assert!(ChannelValue::ALL.len() <= CONTROLLER_BITS);
const _: () = assert!(GENERATOR_BITS + soundfont_nrpn::GENERATORS <= BITS);

impl ChannelItem {
    /// The place of the item in a chase: modes, the program, ranges and tunings, generators,
    /// controllers, the glide source, Pitch Bend, pressure and last the pedals.
    pub(crate) fn rank(self) -> u8 {
        match self {
            Self::Value(ChannelValue::Omni | ChannelValue::Mono) => 0,
            Self::Value(ChannelValue::Program) => 1,
            Self::Value(
                ChannelValue::PitchBendSensitivity
                | ChannelValue::FineTuning
                | ChannelValue::CoarseTuning
                | ChannelValue::TuningProgram
                | ChannelValue::TuningBank
                | ChannelValue::ModulationDepthRange
                | ChannelValue::PerNotePitchBendSensitivity
                | ChannelValue::LocalControl,
            ) => 2,
            Self::Generator(_) => 3,
            Self::Controller(controller) if matches!(controller.get().get(), 64..=69) => LAST_RANK,
            Self::Controller(_) => 4,
            Self::Value(ChannelValue::PortamentoSource) => 5,
            Self::Value(ChannelValue::PitchBend) => 6,
            Self::Value(ChannelValue::Pressure) => 7,
        }
    }

    /// Returns every item, the channel values first.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChannelItem;
    ///
    /// // 14 channel values, 108 controllers and 100 generators.
    /// assert_eq!(ChannelItem::all().count(), 222);
    /// ```
    pub fn all() -> impl Iterator<Item = Self> {
        let values = ChannelValue::ALL.iter().copied().map(Self::Value);
        let controllers = DataController::all().map(Self::Controller);
        let generators = Generator::all().map(Self::Generator);
        values.chain(controllers).chain(generators)
    }

    /// The item of `bit`, the reverse of [`bit`](Self::bit).
    fn from_bit(bit: usize) -> Option<Self> {
        if let Some(number) = bit.checked_sub(GENERATOR_BITS) {
            let number = u8::try_from(number).ok()?;
            Generator::new(number).map(Self::Generator)
        } else if let Some(number) = bit.checked_sub(CONTROLLER_BITS) {
            let number = ControllerNumber::new(u8::try_from(number).ok()?)?;
            DataController::new(number).map(Self::Controller)
        } else {
            ChannelValue::ALL.get(bit).copied().map(Self::Value)
        }
    }

    pub(crate) fn bit(self) -> usize {
        match self {
            Self::Value(channel_value) => channel_value as usize,
            Self::Controller(controller) => CONTROLLER_BITS + usize::from(controller.get().get()),
            Self::Generator(generator) => GENERATOR_BITS + usize::from(generator.get()),
        }
    }
}

/// A set of [`ChannelItem`]s.
///
/// # Examples
///
/// ```
/// use tutti_midi_receiver::{ChannelItem, ItemSet, ChannelValue};
///
/// let mut changed = ItemSet::EMPTY;
/// changed.insert(ChannelItem::Value(ChannelValue::PitchBend));
/// assert!(changed.contains(ChannelItem::Value(ChannelValue::PitchBend)));
/// assert_eq!(changed.iter().count(), 1);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ItemSet([u64; BITS / 64]);

impl ItemSet {
    /// The set of no item.
    pub const EMPTY: Self = Self([0; BITS / 64]);

    /// Adds `item`.
    ///
    /// See the example on [`ItemSet`].
    pub fn insert(&mut self, item: ChannelItem) {
        let bit = item.bit();
        self.0[bit / 64] |= 1 << (bit % 64);
    }

    /// Takes `item` out.
    ///
    /// See the example on [`ItemSet`].
    pub fn remove(&mut self, item: ChannelItem) {
        let bit = item.bit();
        self.0[bit / 64] &= !(1 << (bit % 64));
    }

    /// Returns whether `item` is in the set.
    ///
    /// See the example on [`ItemSet`].
    #[must_use]
    pub fn contains(&self, item: ChannelItem) -> bool {
        let bit = item.bit();
        self.0[bit / 64] & (1 << (bit % 64)) != 0
    }

    /// Returns whether no item is in the set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::EMPTY
    }

    /// Returns the items in the set, the channel values first.
    ///
    /// See the example on [`ItemSet`].
    pub fn iter(&self) -> impl Iterator<Item = ChannelItem> {
        // The set bits alone, each word's from its lowest: a chase goes through a set often.
        self.0
            .into_iter()
            .zip((0..).step_by(64))
            .flat_map(|(word, first)| {
                core::iter::successors((word != 0).then_some(word), |&left| {
                    let rest = left & (left - 1);
                    (rest != 0).then_some(rest)
                })
                .filter_map(move |left| {
                    let at = usize::try_from(left.trailing_zeros()).ok()?;
                    ChannelItem::from_bit(first + at)
                })
            })
    }
}

impl ItemSet {
    /// Returns the items that are in this set and not in `other`.
    #[must_use]
    pub(crate) fn difference(mut self, other: Self) -> Self {
        for (word, less) in self.0.iter_mut().zip(other.0) {
            *word &= !less;
        }
        self
    }
}

impl BitOr for ItemSet {
    type Output = Self;

    fn bitor(mut self, other: Self) -> Self {
        self |= other;
        self
    }
}

impl BitOrAssign for ItemSet {
    fn bitor_assign(&mut self, other: Self) {
        for (word, more) in self.0.iter_mut().zip(other.0) {
            *word |= more;
        }
    }
}

impl FromIterator<ChannelItem> for ItemSet {
    fn from_iter<T: IntoIterator<Item = ChannelItem>>(items: T) -> Self {
        let mut set = Self::EMPTY;
        items.into_iter().for_each(|item| set.insert(item));
        set
    }
}
