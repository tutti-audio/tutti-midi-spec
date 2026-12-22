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
use tutti_ump::midi2::ControlValue;
use tutti_ump::midi2::RegisteredPerNoteController;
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
use crate::resource::controllers::StepCount;
use crate::resource::controllers::TypeHint;

/// Which controller message an entry describes: the kind and the index it needs
/// (M2-117 Table 5, `ctrlType` and `ctrlIndex`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Controller {
    /// `cc`: Control Change, one index, or the MSB and LSB of a 14-bit one.
    ControlChange(CcIndex),
    /// `chPress`: Channel Pressure.
    ChannelPressure,
    /// `pPress`: Poly Pressure.
    PolyPressure,
    /// `rpn`: a Registered Controller, by Bank (MSB) and Index (LSB).
    Rpn(Rpn),
    /// `nrpn`: an Assignable Controller, by Bank (MSB) and Index (LSB).
    Nrpn(Nrpn),
    /// `pBend`: Pitch Bend.
    PitchBend,
    /// `pnrc`: a Per-Note Registered Controller (M2-104 Appendix A Table 22). A number the table does
    /// not define is kept as it was read.
    PerNoteRegistered(MaybeReserved<RegisteredPerNoteController>),
    /// `pnac`: a Per-Note Assignable Controller, by index.
    PerNoteAssignable(u8),
    /// `pnp`: Per-Note Pitch Bend.
    PerNotePitchBend,
}

/// The controller number of a Control Change entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CcIndex {
    /// A 7-bit controller.
    Single(ControllerNumber),
    /// A 14-bit controller: the MSB and LSB controller numbers.
    Pair {
        /// The MSB controller number.
        msb: ControllerNumber,
        /// The LSB controller number.
        lsb: ControllerNumber,
    },
}

impl Controller {
    /// The `ctrlType` of the message.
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

    /// Returns `true` if `message`, from a MIDI Message Report, is the one this entry describes. It
    /// compares `ctrlType` and `ctrlIndex` (M2-117 sections 2.3 and 3.3) and not the Channel: the
    /// AllCtrlList matches it in its `matching`, and a ChCtrlList is one Channel's.
    ///
    /// A Control Change matches the `cc` entry whose index is its number, or, for a
    /// 14-bit entry, either of the MSB and LSB numbers. A MIDI 2.0 Registered or
    /// Assignable Controller, absolute or relative, matches the `rpn` or `nrpn` entry
    /// of its Bank and Index. A MIDI 1.0 message is a Control Change, a pressure or a
    /// Pitch Bend only: its Registered and Assignable Controllers are sequences of Control
    /// Changes, each a `cc` message here. Notes, Program Change and Per-Note
    /// Management are no controller of either list and match none.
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
    /// The type needs an index and the entry has none.
    #[error("a `{}` controller needs a ctrlIndex", .kind.as_str())]
    Missing {
        /// The `ctrlType`.
        kind: CtrlType,
    },
    /// The index has the wrong number of integers for the type.
    #[error("a `{}` controller takes no ctrlIndex of length {integers}", .kind.as_str())]
    Shape {
        /// The `ctrlType`.
        kind: CtrlType,
        /// How many integers the index had.
        integers: usize,
    },
    /// An index integer that is no 7-bit value.
    #[error("the index {0} is not a 7-bit value")]
    NotSevenBit(i64),
    /// An index integer that is no byte.
    #[error("the index {0} is not a byte")]
    NotAByte(i64),
}

/// What a controller recognizes: every value, a number of steps, or a range of
/// values. `stepCount` and `minMax` shall not both be present (M2-117 §2.1.1.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CtrlRange {
    /// The whole 32-bit range.
    Full,
    /// `stepCount`: a number of discrete steps.
    Steps(StepCount),
    /// `minMax`: the values from `min` to `max`, unsigned 32-bit.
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

/// A controller message of a device, as AllCtrlList and ChCtrlList describe it
/// (M2-117 Tables 5 and 11).
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveControllerMessage {
    /// The name of the message.
    pub title: property::Text,
    /// What it does, in CommonMark.
    pub description: Option<String>,
    /// The controller message.
    pub controller: Controller,
    /// How important the controller is, from 1 (most) to 5 (hidden), for a user interface that
    /// decides what to show.
    pub priority: Option<Priority>,
    /// The value the controller has after a reset, an unsigned 32-bit number.
    pub default: Option<ControlValue>,
    /// The values it sends.
    pub transmit: CtrlValueKind,
    /// The values it recognizes.
    pub recognize: CtrlValueKind,
    /// The significant bits of its 32-bit values, when not all 32.
    pub num_sig_bits: Option<NumSigBits>,
    /// Where it sits in a tree of parameters.
    pub param_path: Option<ParamPath>,
    /// The `typeHint`: the control that suits the controller (M2-117 §2.1.1.2).
    pub type_hint: Option<TypeHint>,
    /// The `ctrlMapId`: the `resId` of the CtrlMapList that names the controller's values. A
    /// [`TypeHint::ValueSelect`] entry shall have it (M2-117 §2.1.1.2).
    pub ctrl_map_id: Option<ResourceId>,
    /// The values it recognizes.
    pub range: CtrlRange,
    /// The manufacturer-specific properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl ActiveControllerMessage {
    /// Creates a controller with only the properties the spec requires: absolute values
    /// both ways, any control, the whole range.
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

/// A controller that is listed twice where the spec allows once: a
/// `ctrlType` and `ctrlIndex` (and Channel) is listed again only to describe
/// what the device sends where the first describes what it recognizes
/// (M2-117 §2.1.3, §3.1.3).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error("{controller:?}{} is listed twice, and not once for transmit and once for recognize", channel_text(.channel))]
#[non_exhaustive]
pub struct ControllerListError {
    /// The controller listed twice.
    pub controller: Controller,
    /// The Channel of the entries in an AllCtrlList; `None` in a ChCtrlList,
    /// which is of one Channel.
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
