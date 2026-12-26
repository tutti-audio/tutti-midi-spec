//! What can be sent to a controller: the values its entry allows (M2-117 §2.1.1.2, §2.1.1.3).

use crate::resource::controllers::ActiveControllerMessage;
use crate::resource::controllers::CtrlMapEntry;
use crate::resource::controllers::CtrlRange;
use crate::resource::controllers::CtrlValueKind;
use crate::resource::controllers::StepCount;
use crate::resource::controllers::TypeHint;
use crate::resource::list::EntryList;
use tutti_ump::midi2::ControlValue;

/// The error of [`ActiveControllerMessage::control`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ControlError {
    /// The device takes no value for this controller (`recognize` is `none`).
    #[error("the device does not recognize this controller")]
    NotRecognized,
    /// A choice among named values, with no `CtrlMapList` of them, or an empty one.
    #[error("a valueSelect controller needs its CtrlMapList")]
    NoCtrlMap,
}

/// The values a controller takes, so that no other can be made from it.
///
/// Get one with [`ActiveControllerMessage::control`].
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::property::Text;
/// use tutti_midi_ci_pe::resource::controllers::{
///     ActiveControllerMessage, Control, Controller, TypeHint,
/// };
/// use tutti_ump::midi2::ControlValue;
///
/// let title = Text::new("Sustain").unwrap();
/// let mut pedal = ActiveControllerMessage::new(title, Controller::PitchBend);
/// pedal.type_hint = Some(TypeHint::Momentary);
/// let Ok(Control::Switch(switch)) = pedal.control(None) else {
///     panic!("a switch");
/// };
/// assert_eq!(switch.value(true), ControlValue::MAX);
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Control<'a> {
    /// On or off.
    Switch(Switch),
    /// One of the named values of a `CtrlMapList`.
    Select(Select<'a>),
    /// One of a number of steps (`stepCount`).
    Stepped(Stepped),
    /// Any value between two bounds.
    Range(Range),
    /// Changes only, sent with the Relative Registered or Assignable Controllers.
    Relative,
}

/// A controller with two values.
///
/// See [`Control`] for an example.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Switch {
    off: ControlValue,
    on: ControlValue,
    latching: bool,
}

impl Switch {
    /// Returns the value to send for on or off.
    ///
    /// See [`Control`] for an example.
    #[must_use]
    pub fn value(self, on: bool) -> ControlValue {
        if on { self.on } else { self.off }
    }

    /// Returns whether each change from off to on flips the setting (`toggle`), rather than the
    /// setting following the value (`momentary`).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci_pe::property::Text;
    /// # use tutti_midi_ci_pe::resource::controllers::{
    /// #     ActiveControllerMessage, Control, Controller, TypeHint,
    /// # };
    /// # let title = Text::new("Hold").unwrap();
    /// # let mut button = ActiveControllerMessage::new(title, Controller::PitchBend);
    /// button.type_hint = Some(TypeHint::Toggle);
    /// let Ok(Control::Switch(switch)) = button.control(None) else {
    ///     panic!("a switch");
    /// };
    /// assert!(switch.is_toggle());
    /// ```
    #[must_use]
    pub fn is_toggle(self) -> bool {
        self.latching
    }
}

/// A controller whose values are the entries of a `CtrlMapList`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Select<'a> {
    map: &'a [CtrlMapEntry],
}

impl<'a> Select<'a> {
    /// Returns the choices, each with its title and value.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci_pe::property::Text;
    /// # use tutti_midi_ci_pe::resource::controllers::{
    /// #     ActiveControllerMessage, Control, Controller, CtrlMapEntry, TypeHint,
    /// # };
    /// # use tutti_midi_ci_pe::resource::list::EntryList;
    /// # use tutti_ump::midi2::ControlValue;
    /// # let title = Text::new("Wave").unwrap();
    /// # let mut wave = ActiveControllerMessage::new(title, Controller::PitchBend);
    /// wave.type_hint = Some(TypeHint::ValueSelect);
    /// let sine = CtrlMapEntry {
    ///     value: ControlValue::new(0),
    ///     title: Text::new("Sine").unwrap(),
    /// };
    /// let map = EntryList::from(vec![sine]);
    /// let Ok(Control::Select(select)) = wave.control(Some(&map)) else {
    ///     panic!("a choice");
    /// };
    /// assert_eq!(select.options().len(), 1);
    /// assert_eq!(select.value(0), Some(ControlValue::new(0)));
    /// assert_eq!(select.value(1), None);
    /// ```
    #[must_use]
    pub fn options(self) -> &'a [CtrlMapEntry] {
        self.map
    }

    /// Returns the value of the choice at `index`, or `None` past the last.
    ///
    /// See [`options`](Self::options) for an example.
    #[must_use]
    pub fn value(self, index: usize) -> Option<ControlValue> {
        self.map.get(index).map(|entry| entry.value)
    }
}

/// A controller with a number of steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stepped {
    count: StepCount,
}

impl Stepped {
    /// Returns how many steps there are.
    ///
    /// See [`value`](Self::value) for an example.
    #[must_use]
    pub fn count(self) -> StepCount {
        self.count
    }

    /// Returns the value to send for step `step`, counted from 0, or `None` past the last.
    ///
    /// It is the middle of the step's share of the 32 bits, and with two steps the two ends
    /// (M2-115 §5.1), as
    /// [`ControlValue::from_step`] gives it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci_pe::property::Text;
    /// # use tutti_midi_ci_pe::resource::controllers::{
    /// #     ActiveControllerMessage, Control, Controller, CtrlRange, StepCount,
    /// # };
    /// # use tutti_ump::midi2::ControlValue;
    /// # let title = Text::new("Octave").unwrap();
    /// # let mut octave = ActiveControllerMessage::new(title, Controller::PitchBend);
    /// octave.range = CtrlRange::Steps(StepCount::new(4).unwrap());
    /// let Ok(Control::Stepped(steps)) = octave.control(None) else {
    ///     panic!("steps");
    /// };
    /// assert_eq!(steps.value(2), Some(ControlValue::new(0xA000_0000)));
    /// assert_eq!(steps.value(4), None);
    /// ```
    #[must_use]
    pub fn value(self, step: u32) -> Option<ControlValue> {
        match tutti_ump::midi2::StepCount::new(self.count.get()) {
            Some(count) => ControlValue::from_step(step, count),
            // M2-117 allows a count of 1, which is no choice to make: its one step has the
            // whole range as its share, and the centre as its middle.
            None => (step == 0).then_some(ControlValue::CENTER),
        }
    }
}

/// A controller that takes any value between two bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Range {
    min: ControlValue,
    max: ControlValue,
}

impl Range {
    /// Returns the lowest value.
    ///
    /// See [`value`](Self::value) for an example.
    #[must_use]
    pub fn min(self) -> ControlValue {
        self.min
    }

    /// Returns the highest value.
    ///
    /// See [`value`](Self::value) for an example.
    #[must_use]
    pub fn max(self) -> ControlValue {
        self.max
    }

    /// Returns `value` if the device recognizes it, or `None` outside the bounds (M2-117
    /// §2.1.1.3).
    ///
    /// # Examples
    ///
    /// ```
    /// # use tutti_midi_ci_pe::property::Text;
    /// # use tutti_midi_ci_pe::resource::controllers::{
    /// #     ActiveControllerMessage, Control, Controller, CtrlRange,
    /// # };
    /// # use tutti_ump::midi2::ControlValue;
    /// # let title = Text::new("Cutoff").unwrap();
    /// # let mut cutoff = ActiveControllerMessage::new(title, Controller::PitchBend);
    /// let (min, max) = (ControlValue::new(10), ControlValue::new(20));
    /// cutoff.range = CtrlRange::MinMax { min, max };
    /// let Ok(Control::Range(range)) = cutoff.control(None) else {
    ///     panic!("a range");
    /// };
    /// assert_eq!(range.value(max), Some(max));
    /// assert_eq!(range.value(ControlValue::new(21)), None);
    /// ```
    #[must_use]
    pub fn value(self, value: ControlValue) -> Option<ControlValue> {
        let bounds = self.min.get()..=self.max.get();
        bounds.contains(&value.get()).then_some(value)
    }
}

impl ActiveControllerMessage {
    /// Returns what can be sent to this controller, from its `typeHint` and range.
    ///
    /// A `valueSelect` controller needs `map`, the `CtrlMapList` whose `resId` is
    /// [`ctrl_map_id`](Self::ctrl_map_id). The others ignore it.
    ///
    /// # Errors
    ///
    /// - [`ControlError::NotRecognized`] if `recognize` is `none`.
    /// - [`ControlError::NoCtrlMap`] for a `valueSelect` without a map that has entries.
    ///
    /// See [`Control`] for an example.
    pub fn control<'a>(
        &self,
        map: Option<&'a EntryList<CtrlMapEntry>>,
    ) -> Result<Control<'a>, ControlError> {
        let relative_only = self.recognize == CtrlValueKind::Relative;
        if self.recognize == CtrlValueKind::None {
            return Err(ControlError::NotRecognized);
        }
        if relative_only || self.type_hint == Some(TypeHint::Relative) {
            return Ok(Control::Relative);
        }
        let (min, max) = match self.range {
            CtrlRange::MinMax { min, max } => (min, max),
            CtrlRange::Full | CtrlRange::Steps(_) => (ControlValue::MIN, ControlValue::MAX),
        };
        let switch = |latching| {
            Control::Switch(Switch {
                off: min,
                on: max,
                latching,
            })
        };
        Ok(match self.type_hint {
            Some(TypeHint::Momentary) => switch(false),
            Some(TypeHint::Toggle) => switch(true),
            Some(TypeHint::ValueSelect) => {
                let map = map.map(EntryList::as_slice).unwrap_or_default();
                if map.is_empty() {
                    return Err(ControlError::NoCtrlMap);
                }
                Control::Select(Select { map })
            }
            _ => match self.range {
                CtrlRange::Steps(count) => Control::Stepped(Stepped { count }),
                _ => Control::Range(Range { min, max }),
            },
        })
    }
}
