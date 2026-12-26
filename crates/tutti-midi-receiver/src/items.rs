//! The names of what a channel keeps, so that one value can be compared, copied and sent.

#![deny(clippy::wildcard_enum_match_arm)]

use core::ops::{BitOr, BitOrAssign};

use tutti_midi1::control_change::ControllerNumber;
use tutti_ump::soundfont_nrpn;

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
    Scalar {
        /// The program and its bank.
        Program,
        /// The Channel Pressure.
        Pressure,
        /// The Pitch Bend wheel.
        Wheel,
        /// The Pitch Bend Sensitivity, RPN 00/00.
        BendRange,
        /// The Channel Fine Tuning, RPN 00/01.
        FineTuning,
        /// The Channel Coarse Tuning, RPN 00/02.
        CoarseTuning,
        /// The Tuning Program Select, RPN 00/03.
        TuningProgram,
        /// The Tuning Bank Select, RPN 00/04.
        TuningBank,
        /// The Modulation Depth Range, RPN 00/05.
        ModulationRange,
        /// The Per-Note Pitch Bend Sensitivity, RPN 00/07.
        PerNoteBendRange,
        /// Whether the channel is in an Omni On mode.
        Omni,
        /// Whether the channel is in a Mono mode.
        Mono,
        /// The key the next note glides from, CC 84.
        PortamentoSource,
    }
}

listed! {
    /// The kinds of [`ChannelItem`].
    Family {
        /// The [`Scalar`] values.
        Scalar,
        /// The controllers that keep a value.
        Controller,
        /// SoundFont's generators.
        Generator,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Generator(u8);

impl Generator {
    /// Returns generator `number`, or `None` from 100 up.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::Generator;
    ///
    /// assert_eq!(Generator::new(8).map(Generator::get), Some(8));
    /// assert!(Generator::new(100).is_none());
    /// ```
    #[must_use]
    pub const fn new(number: u8) -> Option<Self> {
        if (number as usize) < soundfont_nrpn::GENERATORS {
            Some(Self(number))
        } else {
            None
        }
    }

    /// Returns the generator's number.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }

    fn all() -> impl Iterator<Item = Self> {
        (0..=u8::MAX).map_while(Self::new)
    }
}

impl From<Generator> for u8 {
    fn from(generator: Generator) -> Self {
        generator.0
    }
}

impl TryFrom<u8> for Generator {
    type Error = u8;

    fn try_from(number: u8) -> Result<Self, u8> {
        Self::new(number).ok_or(number)
    }
}

/// One value that each channel has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChannelItem {
    /// A value that there is one of.
    Scalar(Scalar),
    /// A controller's value.
    Controller(DataController),
    /// A SoundFont generator's offset.
    Generator(Generator),
}

/// The place of `item` in a chase: modes, the program, ranges and tunings, generators,
/// controllers, the glide source, the wheel, pressure and last the pedals.
pub(crate) fn rank(item: ChannelItem) -> u8 {
    match item {
        ChannelItem::Scalar(Scalar::Omni | Scalar::Mono) => 0,
        ChannelItem::Scalar(Scalar::Program) => 1,
        ChannelItem::Scalar(
            Scalar::BendRange
            | Scalar::FineTuning
            | Scalar::CoarseTuning
            | Scalar::TuningProgram
            | Scalar::TuningBank
            | Scalar::ModulationRange
            | Scalar::PerNoteBendRange,
        ) => 2,
        ChannelItem::Generator(_) => 3,
        ChannelItem::Controller(controller) if matches!(controller.get().get(), 64..=69) => {
            LAST_RANK
        }
        ChannelItem::Controller(_) => 4,
        ChannelItem::Scalar(Scalar::PortamentoSource) => 5,
        ChannelItem::Scalar(Scalar::Wheel) => 6,
        ChannelItem::Scalar(Scalar::Pressure) => 7,
    }
}

/// The rank of the pedals, the last.
pub(crate) const LAST_RANK: u8 = 8;

/// Where each family's bits begin in an [`ItemSet`].
const CONTROLLER_BITS: usize = 16;
const GENERATOR_BITS: usize = CONTROLLER_BITS + 128;
const BITS: usize = 256;

const _: () = assert!(Scalar::ALL.len() <= CONTROLLER_BITS);
const _: () = assert!(GENERATOR_BITS + soundfont_nrpn::GENERATORS <= BITS);

impl ChannelItem {
    /// Returns every item, the scalars first.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::ChannelItem;
    ///
    /// // 13 scalars, 108 controllers and 100 generators.
    /// assert_eq!(ChannelItem::all().count(), 221);
    /// ```
    pub fn all() -> impl Iterator<Item = Self> {
        Family::ALL.iter().flat_map(|family| {
            let (scalars, controllers, generators) = match family {
                Family::Scalar => (Some(Scalar::ALL), None, None),
                Family::Controller => (None, Some(DataController::all()), None),
                Family::Generator => (None, None, Some(Generator::all())),
            };
            let scalars = scalars.into_iter().flatten().copied().map(Self::Scalar);
            let controllers = controllers.into_iter().flatten().map(Self::Controller);
            let generators = generators.into_iter().flatten().map(Self::Generator);
            scalars.chain(controllers).chain(generators)
        })
    }

    fn bit(self) -> usize {
        match self {
            Self::Scalar(scalar) => scalar as usize,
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
/// use tutti_midi_receiver::{ChannelItem, ItemSet, Scalar};
///
/// let mut changed = ItemSet::EMPTY;
/// changed.insert(ChannelItem::Scalar(Scalar::Wheel));
/// assert!(changed.contains(ChannelItem::Scalar(Scalar::Wheel)));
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

    /// Returns the items in the set, the scalars first.
    ///
    /// See the example on [`ItemSet`].
    pub fn iter(&self) -> impl Iterator<Item = ChannelItem> {
        let set = *self;
        ChannelItem::all().filter(move |&item| set.contains(item))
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
