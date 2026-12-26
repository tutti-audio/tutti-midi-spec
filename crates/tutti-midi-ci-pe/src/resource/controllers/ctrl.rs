use crate::property;
use crate::resource::channels;
use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use tutti_midi1::U7;
use tutti_midi1::{
    control_change::ControllerNumber, parameter_number::Nrpn, parameter_number::Rpn,
};
use tutti_ump::Message;
use tutti_ump::midi2;
use tutti_ump::midi2::RegisteredPerNoteController;
use tutti_ump::midi2::{ControlValue, StepCount};
use tutti_ump::reserved::MaybeReserved;

use crate::header;
use crate::header::ResourceId;
use crate::property::Conflict;
use crate::property::ExpectedJson;
use crate::property::Fields;
use crate::property::InvalidValueError;
use crate::property::ManufacturerSpecific;
use crate::property::integer;
use crate::property::ints;
use crate::property::narrowed;
use crate::property::required_text;
use crate::property::text;
use crate::property::u32_json;
use crate::property::unsigned32;
use crate::resource::controllers::CtrlType;
use crate::resource::controllers::CtrlValueKind;
use crate::resource::controllers::NumSigBits;
use crate::resource::controllers::ParamPath;
use crate::resource::controllers::Priority;
use crate::resource::controllers::TypeHint;

/// Which controller an entry is about: its kind, and the number it needs (M2-117 Table 5).
///
/// These are the `ctrlType` and `ctrlIndex` properties.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::controllers::{Controller, CtrlType};
///
/// assert_eq!(Controller::PitchBend.ctrl_type(), CtrlType::PitchBend);
/// assert_eq!(Controller::PerNoteAssignable(3).ctrl_type(), CtrlType::PerNoteAssignable);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Controller {
    /// `cc`: a Control Change, the ordinary numbered knob message.
    ControlChange(CcIndex),
    /// `chPress`: Channel Pressure, how hard keys are pressed on the whole Channel.
    ChannelPressure,
    /// `pPress`: Poly Pressure, how hard each single key is pressed.
    PolyPressure,
    /// `rpn`: a Registered Controller, one the MIDI specifications number, by Bank and Index.
    Rpn(Rpn),
    /// `nrpn`: an Assignable Controller, one the manufacturer numbers, by Bank and Index.
    Nrpn(Nrpn),
    /// `pBend`: Pitch Bend.
    PitchBend,
    /// `pnrc`: a Per-Note Registered Controller, which moves one note (M2-104 Appendix A Table 22).
    ///
    /// A number the table does not define is kept as read.
    PerNoteRegistered(MaybeReserved<RegisteredPerNoteController>),
    /// `pnac`: a Per-Note Assignable Controller, by its number.
    PerNoteAssignable(u8),
    /// `pnp`: Per-Note Pitch Bend.
    PerNotePitchBend,
}

/// The number of a Control Change controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CcIndex {
    /// A 7-bit controller with one number.
    Single(ControllerNumber),
    /// A 14-bit controller made of two numbers, one for each half.
    Pair {
        /// The number carrying the high half (MSB).
        msb: ControllerNumber,
        /// The number carrying the low half (LSB).
        lsb: ControllerNumber,
    },
}

impl Controller {
    /// Returns the `ctrlType` of the controller.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::controllers::{Controller, CtrlType};
    ///
    /// assert_eq!(Controller::ChannelPressure.ctrl_type().as_str(), "chPress");
    /// ```
    #[must_use]
    pub const fn ctrl_type(self) -> CtrlType {
        match self {
            Self::ControlChange(_) => CtrlType::ControlChange,
            Self::ChannelPressure => CtrlType::ChannelPressure,
            Self::PolyPressure => CtrlType::PolyPressure,
            Self::Rpn(_) => CtrlType::Rpn,
            Self::Nrpn(_) => CtrlType::Nrpn,
            Self::PitchBend => CtrlType::PitchBend,
            Self::PerNoteRegistered(_) => CtrlType::PerNoteRegistered,
            Self::PerNoteAssignable(_) => CtrlType::PerNoteAssignable,
            Self::PerNotePitchBend => CtrlType::PerNotePitchBend,
        }
    }

    /// Returns whether `message` is one this controller describes.
    ///
    /// It compares `ctrlType` and `ctrlIndex` (M2-117 §2.3, §3.3) and ignores the Channel. Use the
    /// list's `matching` to compare Channels too.
    ///
    /// # Examples
    ///
    /// A Control Change matches its own number, or either number of a 14-bit pair:
    ///
    /// ```
    /// use tutti_midi1::channel_voice::Message as Voice;
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi_ci_pe::resource::controllers::{CcIndex, Controller};
    /// use tutti_ump::{Address, Group, Message};
    ///
    /// let number = |n| ControllerNumber::new(n).unwrap();
    /// let address = Address { group: Group::new(0).unwrap(), channel: MidiChannel::new(0).unwrap() };
    /// let cc = |n| {
    ///     let voice = Voice::ControlChange { controller: number(n), value: U7::new(64).unwrap() };
    ///     Message::Midi1ChannelVoice(address, voice)
    /// };
    ///
    /// let volume = Controller::ControlChange(CcIndex::Pair { msb: number(7), lsb: number(39) });
    /// assert!(volume.covers(&cc(7)));
    /// assert!(volume.covers(&cc(39)));
    /// assert!(!volume.covers(&cc(10)));
    /// ```
    ///
    /// # Which messages match
    ///
    /// A MIDI 2.0 Registered or Assignable Controller, absolute or relative, matches `rpn` or
    /// `nrpn` with the same Bank and Index. In MIDI 1.0 those controllers are sequences of Control
    /// Changes, so each of those messages matches as `cc`. Notes, Program Change and Per-Note
    /// Management match nothing.
    #[must_use]
    pub fn covers(self, message: &Message) -> bool {
        let controls_number = |number: ControllerNumber| match self {
            Self::ControlChange(CcIndex::Single(n)) => n == number,
            Self::ControlChange(CcIndex::Pair { msb, lsb }) => msb == number || lsb == number,
            _ => false,
        };
        match message {
            Message::Midi1ChannelVoice(_, voice) => match *voice {
                tutti_midi1::channel_voice::Message::ControlChange { controller, .. } => {
                    controls_number(controller)
                }
                tutti_midi1::channel_voice::Message::PolyphonicKeyPressure { .. } => {
                    self == Self::PolyPressure
                }
                tutti_midi1::channel_voice::Message::ChannelPressure(_) => {
                    self == Self::ChannelPressure
                }
                tutti_midi1::channel_voice::Message::PitchBend(_) => self == Self::PitchBend,
                tutti_midi1::channel_voice::Message::NoteOff { .. }
                | tutti_midi1::channel_voice::Message::NoteOn { .. }
                | tutti_midi1::channel_voice::Message::ProgramChange(_) => false,
            },
            Message::Midi2ChannelVoice(_, voice) => match *voice {
                midi2::ChannelVoice::ControlChange { controller, .. } => {
                    controls_number(controller)
                }
                midi2::ChannelVoice::RegisteredController { controller, .. }
                | midi2::ChannelVoice::RelativeRegisteredController { controller, .. } => {
                    self == Self::Rpn(controller)
                }
                midi2::ChannelVoice::AssignableController { controller, .. }
                | midi2::ChannelVoice::RelativeAssignableController { controller, .. } => {
                    self == Self::Nrpn(controller)
                }
                midi2::ChannelVoice::RegisteredPerNoteController { controller, .. } => {
                    self == Self::PerNoteRegistered(controller)
                }
                midi2::ChannelVoice::AssignablePerNoteController { controller, .. } => {
                    self == Self::PerNoteAssignable(controller)
                }
                midi2::ChannelVoice::PerNotePitchBend { .. } => self == Self::PerNotePitchBend,
                midi2::ChannelVoice::PolyPressure { .. } => self == Self::PolyPressure,
                midi2::ChannelVoice::ChannelPressure(_) => self == Self::ChannelPressure,
                midi2::ChannelVoice::PitchBend(_) => self == Self::PitchBend,
                midi2::ChannelVoice::NoteOff { .. }
                | midi2::ChannelVoice::NoteOn { .. }
                | midi2::ChannelVoice::ProgramChange { .. }
                | midi2::ChannelVoice::PerNoteManagement { .. } => false,
            },
            _ => false,
        }
    }

    /// The `ctrlIndex`, absent for the kinds that need none.
    fn index_json(self) -> Option<header::Json> {
        match self {
            Self::ControlChange(CcIndex::Single(n)) => Some(ints(&[n.get()])),
            Self::ControlChange(CcIndex::Pair { msb, lsb }) => Some(ints(&[msb.get(), lsb.get()])),
            Self::Rpn(rpn) => Some(ints(&[rpn.bank().get(), rpn.index().get()])),
            Self::Nrpn(nrpn) => Some(ints(&[nrpn.bank().get(), nrpn.index().get()])),
            Self::PerNoteRegistered(number) => Some(ints(&[number.to_raw()])),
            Self::PerNoteAssignable(n) => Some(ints(&[n])),
            Self::ChannelPressure
            | Self::PolyPressure
            | Self::PitchBend
            | Self::PerNotePitchBend => None,
        }
    }

    /// The controller of `kind` the `ctrlIndex` names.
    fn from_parts(kind: CtrlType, index: Option<&[i64]>) -> Result<Self, ControllerIndexError> {
        let byte = |n: i64| u8::try_from(n).map_err(|_| ControllerIndexError::NotAByte(n));
        let seven = |n: i64| {
            byte(n)
                .ok()
                .and_then(U7::new)
                .ok_or(ControllerIndexError::NotSevenBit(n))
        };
        let number = |n: i64| {
            byte(n)
                .ok()
                .and_then(ControllerNumber::new)
                .ok_or(ControllerIndexError::NotSevenBit(n))
        };
        Ok(match (kind, index) {
            (CtrlType::ChannelPressure, _) => Self::ChannelPressure,
            (CtrlType::PolyPressure, _) => Self::PolyPressure,
            (CtrlType::PitchBend, _) => Self::PitchBend,
            (CtrlType::PerNotePitchBend, _) => Self::PerNotePitchBend,
            (CtrlType::ControlChange, Some(&[n])) => {
                Self::ControlChange(CcIndex::Single(number(n)?))
            }
            (CtrlType::ControlChange, Some(&[msb, lsb])) => Self::ControlChange(CcIndex::Pair {
                msb: number(msb)?,
                lsb: number(lsb)?,
            }),
            (CtrlType::Rpn, Some(&[bank, index])) => {
                Self::Rpn(Rpn::new(seven(bank)?, seven(index)?))
            }
            (CtrlType::Nrpn, Some(&[bank, index])) => {
                Self::Nrpn(Nrpn::new(seven(bank)?, seven(index)?))
            }
            (CtrlType::PerNoteRegistered, Some(&[n])) => {
                Self::PerNoteRegistered(MaybeReserved::from_raw(byte(n)?))
            }
            (CtrlType::PerNoteAssignable, Some(&[n])) => Self::PerNoteAssignable(byte(n)?),
            (kind, None) => return Err(ControllerIndexError::Missing { kind }),
            (kind, Some(index)) => {
                return Err(ControllerIndexError::Shape {
                    kind,
                    integers: index.len(),
                });
            }
        })
    }
}

/// A `ctrlIndex` that does not fit its `ctrlType` (M2-117 Table 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum ControllerIndexError {
    /// The type needs a number and the entry has none.
    #[error("a `{}` controller needs a ctrlIndex", .kind.as_str())]
    Missing {
        /// The `ctrlType`.
        kind: CtrlType,
    },
    /// The index has the wrong count of integers for the type.
    #[error("a `{}` controller takes no ctrlIndex of length {integers}", .kind.as_str())]
    Shape {
        /// The `ctrlType`.
        kind: CtrlType,
        /// How many integers it had.
        integers: usize,
    },
    /// An integer outside the 7-bit range, 0 to 127.
    #[error("the index {0} is not a 7-bit value")]
    NotSevenBit(i64),
    /// An integer outside the byte range, 0 to 255.
    #[error("the index {0} is not a byte")]
    NotAByte(i64),
}

/// Which values a controller recognizes: all, a number of steps, or a range.
///
/// An entry gives at most one of `stepCount` and `minMax` (M2-117 §2.1.1.3).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::header::Json;
/// use tutti_midi_ci_pe::property::Data;
/// use tutti_midi_ci_pe::resource::Defined;
/// use tutti_midi_ci_pe::resource::controllers::CtrlRange;
/// use tutti_midi_ci_pe::tutti_ump::midi2::StepCount;
///
/// let text = br#"[{"title":"Sync","ctrlType":"cc","ctrlIndex":[80],"stepCount":2}]"#;
/// let json = Json::try_from(text.as_slice()).unwrap();
/// let Data::ChCtrlList(list) = Data::decode(Defined::ChCtrlList, &json).unwrap() else {
///     unreachable!()
/// };
/// let range = list.as_slice()[0].ctrl().range;
/// assert_eq!(range, CtrlRange::Steps(StepCount::new(2).unwrap()));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CtrlRange {
    /// Every 32-bit value.
    Full,
    /// `stepCount`: this many separate steps.
    Steps(StepCount),
    /// `minMax`: the values from `min` to `max`.
    MinMax {
        /// The lowest value recognized.
        min: ControlValue,
        /// The highest value recognized.
        max: ControlValue,
    },
}

/// A 32-bit controller value read from a JSON integer.
pub(super) fn control_value(json: &header::Json) -> Option<ControlValue> {
    unsigned32(json).map(ControlValue::new)
}

/// A controller value as a JSON integer.
pub(super) fn control_value_json(value: ControlValue) -> header::Json {
    u32_json(value.get())
}

/// What a device says about one of its controllers (M2-117 Tables 5 and 11).
///
/// # Examples
///
/// Start from the name and the kind, then set what you know:
///
/// ```
/// use tutti_midi_ci_pe::property::{Data, Text};
/// use tutti_midi_ci_pe::resource::controllers::{
///     ActiveControllerMessage, ChCtrlEntry, Controller, Priority,
/// };
/// use tutti_midi_ci_pe::resource::list::EntryList;
///
/// let mut bend = ActiveControllerMessage::new(Text::new("Bend").unwrap(), Controller::PitchBend);
/// bend.priority = Priority::new(1);
/// let list = EntryList::try_from(vec![ChCtrlEntry::new(bend)]).unwrap();
/// let json = Data::ChCtrlList(list).to_json().unwrap();
/// assert_eq!(json.encode(), br#"[{"title":"Bend","ctrlType":"pBend","priority":1}]"#);
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveControllerMessage {
    /// The name of the controller (`title`).
    pub title: property::Text,
    /// What it does, in CommonMark, a form of Markdown (`description`).
    pub description: Option<String>,
    /// The controller listed twice.
    pub controller: Controller,
    /// How important it is, from 1 (most) to 5 (hidden), to help a screen decide what to show.
    pub priority: Option<Priority>,
    /// The value it has after a reset (`default`).
    pub default: Option<ControlValue>,
    /// The kind of values it sends (`transmit`).
    pub transmit: CtrlValueKind,
    /// The kind of values it recognizes (`recognize`).
    pub recognize: CtrlValueKind,
    /// How many of the 32 bits matter, if fewer (`numSigBits`).
    pub num_sig_bits: Option<NumSigBits>,
    /// Where it sits in a tree of parameters (`paramPath`).
    pub param_path: Option<ParamPath>,
    /// The kind of control that suits it (`typeHint`, M2-117 §2.1.1.2).
    pub type_hint: Option<TypeHint>,
    /// The `resId` of the `CtrlMapList` that names its values (`ctrlMapId`).
    ///
    /// An entry with [`TypeHint::ValueSelect`] shall have it (M2-117 §2.1.1.2).
    pub ctrl_map_id: Option<ResourceId>,
    /// Which values it recognizes (`stepCount` or `minMax`).
    pub range: CtrlRange,
    /// The manufacturer's own properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl ActiveControllerMessage {
    /// Where it sorts in a list: priority 1 to 5, then none.
    pub(crate) fn rank(&self) -> u8 {
        self.priority.map_or(u8::MAX, Priority::get)
    }

    /// Creates a controller with only what the spec requires.
    ///
    /// It sends and recognizes absolute values over the whole range.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::controllers::{
    ///     ActiveControllerMessage, Controller, CtrlRange, CtrlValueKind,
    /// };
    ///
    /// let c = ActiveControllerMessage::new(Text::new("Bend").unwrap(), Controller::PitchBend);
    /// assert_eq!(c.transmit, CtrlValueKind::Absolute);
    /// assert_eq!(c.range, CtrlRange::Full);
    /// ```
    #[must_use]
    pub fn new(title: property::Text, controller: Controller) -> Self {
        Self {
            title,
            description: None,
            controller,
            priority: None,
            default: None,
            transmit: CtrlValueKind::Absolute,
            recognize: CtrlValueKind::Absolute,
            num_sig_bits: None,
            param_path: None,
            type_hint: None,
            ctrl_map_id: None,
            range: CtrlRange::Full,
            manufacturer_specific: ManufacturerSpecific::default(),
        }
    }

    pub(super) fn write(&self, o: &mut header::Object) {
        o.insert("title", self.title.as_str().into());
        if let Some(d) = &self.description {
            o.insert("description", d.as_str().into());
        }
        o.insert("ctrlType", self.controller.ctrl_type().as_str().into());
        if let Some(index) = self.controller.index_json() {
            o.insert("ctrlIndex", index);
        }
        if let Some(p) = self.priority {
            o.insert("priority", i64::from(p.get()).into());
        }
        if let Some(d) = self.default {
            o.insert("default", control_value_json(d));
        }
        if self.transmit != CtrlValueKind::Absolute {
            o.insert("transmit", self.transmit.as_str().into());
        }
        if self.recognize != CtrlValueKind::Absolute {
            o.insert("recognize", self.recognize.as_str().into());
        }
        if let Some(bits) = self.num_sig_bits {
            o.insert("numSigBits", i64::from(bits.get()).into());
        }
        if let Some(path) = &self.param_path {
            o.insert("paramPath", path.as_str().into());
        }
        if let Some(hint) = self.type_hint {
            o.insert("typeHint", hint.as_str().into());
        }
        if let Some(map) = &self.ctrl_map_id {
            o.insert("ctrlMapId", map.as_str().into());
        }
        match self.range {
            CtrlRange::Full => {}
            CtrlRange::Steps(n) => o.insert("stepCount", u32_json(n.get())),
            CtrlRange::MinMax { min, max } => {
                o.insert(
                    "minMax",
                    header::Json::Array(vec![control_value_json(min), control_value_json(max)]),
                );
            }
        }
        self.manufacturer_specific.write(o);
    }

    pub(super) fn read(f: &mut Fields<'_>) -> Result<Self, property::Error> {
        let title = required_text(f, "title")?;
        let description = f.optional("description", ExpectedJson::String, |j| {
            text(j).map(str::to_owned)
        })?;
        let kind_text = f
            .required("ctrlType", ExpectedJson::String, text)?
            .to_owned();
        let kind = CtrlType::try_from(kind_text.as_str()).map_err(|e| f.invalid("ctrlType", e))?;
        let index = f.optional("ctrlIndex", ExpectedJson::IntegerArray, |j| {
            j.as_array()?
                .iter()
                .map(integer)
                .collect::<Option<Vec<i64>>>()
        })?;
        let controller = Controller::from_parts(kind, index.as_deref())
            .map_err(|e| f.invalid("ctrlIndex", e))?;
        let priority = f
            .optional("priority", ExpectedJson::Integer, integer)?
            .map(|n| narrowed::<u8, Priority>(n).map_err(|e| f.invalid("priority", e)))
            .transpose()?;
        let default = f.optional("default", ExpectedJson::Unsigned32, control_value)?;
        let transmit = value_kind(f, "transmit")?;
        let recognize = value_kind(f, "recognize")?;
        let num_sig_bits = f
            .optional("numSigBits", ExpectedJson::Integer, integer)?
            .map(|n| narrowed::<u8, NumSigBits>(n).map_err(|e| f.invalid("numSigBits", e)))
            .transpose()?;
        let param_path = f
            .optional("paramPath", ExpectedJson::String, text)?
            .map(|t| ParamPath::try_from(t).map_err(|e| f.invalid("paramPath", e)))
            .transpose()?;
        let type_hint = f
            .optional("typeHint", ExpectedJson::String, text)?
            .map(|t| TypeHint::try_from(t).map_err(|e| f.invalid("typeHint", e)))
            .transpose()?;
        let ctrl_map_id = f
            .optional("ctrlMapId", ExpectedJson::String, text)?
            .map(|t| ResourceId::try_from(t).map_err(|e| f.invalid("ctrlMapId", e)))
            .transpose()?;
        if type_hint == Some(TypeHint::ValueSelect) && ctrl_map_id.is_none() {
            return Err(f.fail("ctrlMapId", property::ValueError::Missing));
        }
        let steps = f
            .optional("stepCount", ExpectedJson::Integer, unsigned32)?
            .map(|n| StepCount::try_from(n).map_err(|e| f.invalid("stepCount", e)))
            .transpose()?;
        let min_max = f.optional("minMax", ExpectedJson::Unsigned32Pair, |j| {
            match j.as_array()? {
                [lo, hi] => Some((control_value(lo)?, control_value(hi)?)),
                _ => None,
            }
        })?;
        let range = match (steps, min_max) {
            (None, None) => CtrlRange::Full,
            (Some(n), None) => CtrlRange::Steps(n),
            (None, Some((min, max))) if min <= max => CtrlRange::MinMax { min, max },
            (None, Some(_)) => return Err(f.invalid("minMax", InvalidValueError::MinAboveMax)),
            (Some(_), Some(_)) => {
                return Err(f.fail(
                    "minMax",
                    property::ValueError::Conflicts(Conflict::StepCount),
                ));
            }
        };
        Ok(Self {
            title,
            description,
            controller,
            priority,
            default,
            transmit,
            recognize,
            num_sig_bits,
            param_path,
            type_hint,
            ctrl_map_id,
            range,
            manufacturer_specific: ManufacturerSpecific::default(),
        })
    }
}

pub(super) fn value_kind(
    f: &mut Fields<'_>,
    name: &'static str,
) -> Result<CtrlValueKind, property::Error> {
    Ok(f.optional(name, ExpectedJson::String, text)?
        .map(|t| CtrlValueKind::try_from(t).map_err(|e| f.invalid(name, e)))
        .transpose()?
        .unwrap_or(CtrlValueKind::Absolute))
}

/// A controller listed twice where the spec allows it once (M2-117 §2.1.3, §3.1.3).
///
/// The same `ctrlType`, `ctrlIndex` and Channel may appear again only to describe what the device
/// sends, when the first entry describes what it recognizes.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error("{controller:?}{} is listed twice, and not once for transmit and once for recognize", channel_text(.channel))]
#[non_exhaustive]
pub struct ControllerListError {
    /// The controller listed twice.
    pub controller: Controller,
    /// Its Channel in an `AllCtrlList`, or `None` in a `ChCtrlList`.
    pub channel: Option<channels::Channel>,
}

pub(super) fn channel_text(channel: &Option<channels::Channel>) -> String {
    channel.map_or_else(String::new, |c| format!(" of Channel {}", c.get()))
}

/// Whether `a` and `b` are the one controller seen as sent and as recognized.
pub(super) fn are_complementary(a: &ActiveControllerMessage, b: &ActiveControllerMessage) -> bool {
    (a.transmit == CtrlValueKind::None && b.recognize == CtrlValueKind::None)
        || (b.transmit == CtrlValueKind::None && a.recognize == CtrlValueKind::None)
}

pub(super) fn check_unique<'a>(
    items: impl Iterator<
        Item = (
            Controller,
            Option<channels::Channel>,
            &'a ActiveControllerMessage,
        ),
    >,
) -> Result<(), ControllerListError> {
    let seen: Vec<_> = items.collect();
    for (at, &(controller, channel, ctrl)) in seen.iter().enumerate() {
        for &(other_controller, other_channel, other) in &seen[..at] {
            if (controller, channel) == (other_controller, other_channel)
                && !are_complementary(ctrl, other)
            {
                return Err(ControllerListError {
                    controller,
                    channel,
                });
            }
        }
    }
    Ok(())
}
