//! What a Profile changes of Reset All Controllers.

use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::DataEntry;
use tutti_ump::midi2::{BendValue, ControlValue};

use crate::{ChannelItem, ChannelValue, DataController, ItemSet, Parameter};

/// What Reset All Controllers (CC 121) does to one controller a [`ResetList`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reset {
    /// It keeps its value.
    Keep,
    /// It takes this value. A controller of 0 to 63 takes the top 7 bits, as a MIDI 1.0 pair
    /// is told.
    To(ControlValue),
    /// It takes the value the channel started with ([`Config::start`](crate::Config::start)).
    Start,
}

/// A channel value that is no controller, and what a [`ResetList`] sets it to.
///
/// # Examples
///
/// See the example on [`ResetList::items`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResetSetting {
    /// Channel Pressure.
    ChannelPressure(ControlValue),
    /// The Pitch Bend.
    PitchBend(BendValue),
    /// Pitch Bend Sensitivity (RPN 0), as its Data Entry.
    PitchBendSensitivity(DataEntry),
    /// Channel Fine Tuning (RPN 1), as its Data Entry.
    FineTuning(DataEntry),
    /// Channel Coarse Tuning (RPN 2), as its Data Entry.
    CoarseTuning(DataEntry),
}

/// Which [`ResetSetting`] it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingKind {
    ChannelPressure,
    PitchBend,
    PitchBendSensitivity,
    FineTuning,
    CoarseTuning,
}

impl SettingKind {
    pub(crate) const ALL: [Self; 5] = [
        Self::ChannelPressure,
        Self::PitchBend,
        Self::PitchBendSensitivity,
        Self::FineTuning,
        Self::CoarseTuning,
    ];

    pub(crate) const fn item(self) -> ChannelItem {
        ChannelItem::Value(match self {
            Self::ChannelPressure => ChannelValue::Pressure,
            Self::PitchBend => ChannelValue::PitchBend,
            Self::PitchBendSensitivity => ChannelValue::PitchBendSensitivity,
            Self::FineTuning => ChannelValue::FineTuning,
            Self::CoarseTuning => ChannelValue::CoarseTuning,
        })
    }

    /// Whether [`Unlisted::Start`] covers it: what RP-015 resets and no controller is.
    const fn is_unlisted(self) -> bool {
        matches!(self, Self::ChannelPressure | Self::PitchBend)
    }
}

impl ResetSetting {
    pub(crate) const fn kind(self) -> SettingKind {
        match self {
            Self::ChannelPressure(_) => SettingKind::ChannelPressure,
            Self::PitchBend(_) => SettingKind::PitchBend,
            Self::PitchBendSensitivity(_) => SettingKind::PitchBendSensitivity,
            Self::FineTuning(_) => SettingKind::FineTuning,
            Self::CoarseTuning(_) => SettingKind::CoarseTuning,
        }
    }
}

/// What the lists of a channel make of one channel value on one message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingRule {
    Set(ResetSetting),
    Keep,
    /// No list covers it, or one that returns what it does not name.
    Rp015,
}

/// What a [`ResetList`] says of the Control Changes, Channel Pressure and Pitch Bend it does not
/// name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unlisted {
    /// Nothing: it does not cover them.
    Rp015,
    /// It covers them. Each Control Change takes the value the channel started with
    /// ([`Config::start`](crate::Config::start)); Channel Pressure goes to 0 and Pitch Bend to
    /// the centre, as in RP-015.
    Start,
}

/// For which values of Reset All Controllers a [`ResetList`] resets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResetValues {
    /// Every value.
    Any,
    /// Only 0, the value the message has by default.
    Zero,
    /// Only the largest value, 127 on MIDI 1.0.
    Max,
}

/// What Reset All Controllers does while a Profile is on.
///
/// Give a channel the lists of its Profiles with
/// [`Receiver::set_reset_lists`](crate::Receiver::set_reset_lists). A list *covers* the
/// controllers and [settings](Self::settings) it names and, with [`Unlisted::Start`], every
/// Control Change, Channel Pressure and Pitch Bend. For each of those, on one message:
///
/// - if a list that covers it resets on the message's value, the first such list's rule applies;
/// - if only lists that do not reset on that value cover it, it is kept;
/// - if no list covers it, the recommended practice RP-015 decides.
///
/// Key pressure goes as Channel Pressure does. A Parameter is set by the first list that names
/// it and resets on the value. Each pedal and switch (CC 64 to 69) is decided as any
/// controller, and the notes then follow what it has become.
///
/// CC 0 to 31 and 32 to 63 are the two halves of a pair, and are best named alike.
/// [`Reset::Keep`] and [`Reset::Start`] of the first half carry the second with them, and given
/// to the second half alone they do nothing. [`Reset::To`] sets the half it names; on the first
/// half it also sets the second to 0, unless the list gives the second its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResetList {
    /// The Control Changes it names.
    pub controllers: &'static [(ControllerNumber, Reset)],
    /// The [`Parameter`]s it sets, each to its value.
    pub parameters: &'static [(Parameter, ControlValue)],
    /// The channel values it sets that are no controllers. Like a controller it names, one of
    /// these is kept on a value the list does not reset on.
    pub settings: &'static [ResetSetting],
    /// What it says of what it does not name.
    pub unlisted: Unlisted,
    /// For which values of the message it resets.
    pub values: ResetValues,
}

impl ResetList {
    fn named(&self, controller: ControllerNumber) -> Option<Reset> {
        self.controllers
            .iter()
            .find(|&&(number, _)| number == controller)
            .map(|&(_, reset)| reset)
    }

    fn resets_on(&self, value: ControlValue) -> bool {
        match self.values {
            ResetValues::Any => true,
            ResetValues::Zero => value == ControlValue::MIN,
            ResetValues::Max => value == ControlValue::MAX,
        }
    }

    /// Returns the items of the controllers and channel values the list names.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_receiver::midi1::control_change::ControllerNumber;
    /// use tutti_midi_receiver::{ChannelItem, ChannelValue, ResetList, ResetSetting};
    /// use tutti_midi_receiver::{ResetValues, Unlisted};
    /// use tutti_ump::midi2::{BendValue, ControlValue};
    ///
    /// static LIST: ResetList = ResetList {
    ///     controllers: &[],
    ///     parameters: &[],
    ///     settings: &[ResetSetting::PitchBend(BendValue::CENTER)],
    ///     unlisted: Unlisted::Rp015,
    ///     values: ResetValues::Any,
    /// };
    /// let bend = ChannelItem::Value(ChannelValue::PitchBend);
    /// assert_eq!(LIST.items().iter().collect::<Vec<_>>(), [bend]);
    /// ```
    #[must_use]
    pub fn items(&self) -> ItemSet {
        let mut items = ItemSet::EMPTY;
        for &(controller, _) in self.controllers {
            if let Some(data) = DataController::new(controller) {
                items.insert(ChannelItem::Controller(data));
            }
        }
        for setting in self.settings {
            items.insert(setting.kind().item());
        }
        items
    }
}

/// How many lists a channel has room for.
const ROOM: usize = 4;

/// The [`ResetList`]s of one channel, at most four, in the order that decides between them.
///
/// # Examples
///
/// A fifth list is given back:
///
/// ```
/// use tutti_midi_receiver::{ResetList, ResetLists, ResetValues, Unlisted};
///
/// static LIST: ResetList = ResetList {
///     controllers: &[],
///     parameters: &[],
///     settings: &[],
///     unlisted: Unlisted::Rp015,
///     values: ResetValues::Any,
/// };
/// let mut lists = ResetLists::NONE;
/// for _ in 0..4 {
///     assert_eq!(lists.push(&LIST), Ok(()));
/// }
/// assert_eq!(lists.push(&LIST), Err(&LIST));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ResetLists {
    lists: [Option<&'static ResetList>; ROOM],
}

/// What the lists of a channel make of one value on one message.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Rule {
    Listed(Reset),
    /// No list covers it.
    Rp015,
}

impl ResetLists {
    /// No list: RP-015 alone.
    pub const NONE: Self = Self {
        lists: [None; ROOM],
    };

    /// Adds `list` after those already here.
    ///
    /// # Errors
    ///
    /// Gives `list` back when there are four already.
    pub fn push(&mut self, list: &'static ResetList) -> Result<(), &'static ResetList> {
        let free = self.lists.iter_mut().find(|place| place.is_none());
        *free.ok_or(list)? = Some(list);
        Ok(())
    }

    /// Returns the lists, the first first.
    pub fn iter(&self) -> impl Iterator<Item = &'static ResetList> + '_ {
        self.lists.iter().flatten().copied()
    }

    fn rule(&self, value: ControlValue, covered: impl Fn(&ResetList) -> Option<Reset>) -> Rule {
        let mut rule = Rule::Rp015;
        for list in self.iter() {
            if let Some(reset) = covered(list) {
                if list.resets_on(value) {
                    return Rule::Listed(reset);
                }
                rule = Rule::Listed(Reset::Keep);
            }
        }
        rule
    }

    pub(crate) fn controller(&self, controller: ControllerNumber, value: ControlValue) -> Rule {
        self.rule(value, |list| {
            list.named(controller)
                .or((list.unlisted == Unlisted::Start).then_some(Reset::Start))
        })
    }

    /// What a message of `value` makes of the channel value `kind`: the first list that covers
    /// it and resets on the value decides.
    pub(crate) fn setting(&self, kind: SettingKind, value: ControlValue) -> SettingRule {
        let mut rule = SettingRule::Rp015;
        for list in self.iter() {
            let named = list.settings.iter().find(|setting| setting.kind() == kind);
            let unlisted = list.unlisted == Unlisted::Start && kind.is_unlisted();
            if named.is_none() && !unlisted {
                continue;
            }
            if list.resets_on(value) {
                return named.map_or(SettingRule::Rp015, |&setting| SettingRule::Set(setting));
            }
            rule = SettingRule::Keep;
        }
        rule
    }

    /// What a message of `value` makes of an item no list names, by the lists that cover all of
    /// those.
    pub(crate) fn unnamed(&self, value: ControlValue) -> Rule {
        self.rule(value, |list| {
            (list.unlisted == Unlisted::Start).then_some(Reset::Start)
        })
    }

    /// The parameters a message of `value` sets, with their values, each once.
    pub(crate) fn parameters(
        &self,
        value: ControlValue,
    ) -> impl Iterator<Item = (Parameter, ControlValue)> + '_ {
        let active = move || self.iter().filter(move |list| list.resets_on(value));
        active().enumerate().flat_map(move |(index, list)| {
            list.parameters
                .iter()
                .copied()
                .filter(move |(parameter, _)| {
                    !active()
                        .take(index)
                        .any(|before| before.parameters.iter().any(|(at, _)| at == parameter))
                })
        })
    }
}
