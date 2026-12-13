use tutti_midi1::U7;
use tutti_midi1::{
    control_change::ControllerNumber, parameter_number::Nrpn, parameter_number::Rpn,
};
use tutti_ump::Message;
use tutti_ump::midi2;
use tutti_ump::midi2::ControlValue;
use tutti_ump::midi2::RegisteredPerNoteController;
use tutti_ump::reserved::MaybeReserved;

use crate::Conflict;
use crate::ExpectedJson;
use crate::fields::{
    self, CtrlKind, CtrlValueKind, Extensions, Fields, InvalidValueError, ParamPath, Priority,
    SignificantBits, StepCount, TypeHint, integer, ints, narrowed, required_text, text, u32_json,
    unsigned32,
};
use crate::header;
use crate::header::ResourceId;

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
    pub const fn kind(self) -> CtrlKind {
        match self {
            Self::ControlChange(_) => CtrlKind::ControlChange,
            Self::ChannelPressure => CtrlKind::ChannelPressure,
            Self::PolyPressure => CtrlKind::PolyPressure,
            Self::Rpn(_) => CtrlKind::Rpn,
            Self::Nrpn(_) => CtrlKind::Nrpn,
            Self::PitchBend => CtrlKind::PitchBend,
            Self::PerNoteRegistered(_) => CtrlKind::PerNoteRegistered,
            Self::PerNoteAssignable(_) => CtrlKind::PerNoteAssignable,
            Self::PerNotePitchBend => CtrlKind::PerNotePitchBend,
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
    /// Pitch Bend only: its Registered and Assignable Controllers are runs of Control
    /// Changes, each a `cc` message here. Notes, Program Change and Per-Note
    /// Management are no controller of either list and match none.
    #[must_use]
    pub fn covers(self, message: &Message) -> bool {
        let cc = |number: ControllerNumber| match self {
            Self::ControlChange(CcIndex::Single(n)) => n == number,
            Self::ControlChange(CcIndex::Pair { msb, lsb }) => msb == number || lsb == number,
            _ => false,
        };
        match message {
            Message::Midi1ChannelVoice(_, voice) => match *voice {
                tutti_midi1::channel_voice::Message::ControlChange { controller, .. } => {
                    cc(controller)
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
                midi2::ChannelVoice::ControlChange { controller, .. } => cc(controller),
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
    fn from_parts(kind: CtrlKind, index: Option<&[i64]>) -> Result<Self, ControllerIndexError> {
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
            (CtrlKind::ChannelPressure, _) => Self::ChannelPressure,
            (CtrlKind::PolyPressure, _) => Self::PolyPressure,
            (CtrlKind::PitchBend, _) => Self::PitchBend,
            (CtrlKind::PerNotePitchBend, _) => Self::PerNotePitchBend,
            (CtrlKind::ControlChange, Some(&[n])) => {
                Self::ControlChange(CcIndex::Single(number(n)?))
            }
            (CtrlKind::ControlChange, Some(&[msb, lsb])) => Self::ControlChange(CcIndex::Pair {
                msb: number(msb)?,
                lsb: number(lsb)?,
            }),
            (CtrlKind::Rpn, Some(&[bank, index])) => {
                Self::Rpn(Rpn::new(seven(bank)?, seven(index)?))
            }
            (CtrlKind::Nrpn, Some(&[bank, index])) => {
                Self::Nrpn(Nrpn::new(seven(bank)?, seven(index)?))
            }
            (CtrlKind::PerNoteRegistered, Some(&[n])) => {
                Self::PerNoteRegistered(MaybeReserved::from_raw(byte(n)?))
            }
            (CtrlKind::PerNoteAssignable, Some(&[n])) => Self::PerNoteAssignable(byte(n)?),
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
        kind: CtrlKind,
    },
    /// The index has the wrong number of integers for the type.
    #[error("a `{}` controller takes no ctrlIndex of length {integers}", .kind.as_str())]
    Shape {
        /// The `ctrlType`.
        kind: CtrlKind,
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

/// How a controller is meant to be shown and driven (`typeHint`, `ctrlMapId`;
/// M2-117 §2.1.1.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CtrlControl {
    /// Any control; the hint and the value map are each optional.
    Free {
        /// The `typeHint`, other than `valueSelect`.
        hint: Option<TypeHint>,
        /// The `ctrlMapId`: the `resId` of the CtrlMapList that names its values.
        map: Option<ResourceId>,
    },
    /// `valueSelect`: the control sends only the values of a CtrlMapList, whose
    /// `resId` is the `ctrlMapId` the entry shall have.
    ValueSelect {
        /// The `ctrlMapId`.
        map: ResourceId,
    },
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
pub struct Ctrl {
    /// The name of the message.
    pub title: fields::Text,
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
    pub significant_bits: Option<SignificantBits>,
    /// Where it sits in a tree of parameters.
    pub param_path: Option<ParamPath>,
    /// The control it suits.
    pub control: CtrlControl,
    /// The values it recognizes.
    pub range: CtrlRange,
    /// The manufacturer-specific properties.
    pub extensions: Extensions,
}

impl Ctrl {
    /// Creates a controller with only the properties the spec requires: absolute values
    /// both ways, any control, the whole range.
    #[must_use]
    pub fn new(title: fields::Text, controller: Controller) -> Self {
        Self {
            title,
            description: None,
            controller,
            priority: None,
            default: None,
            transmit: CtrlValueKind::Absolute,
            recognize: CtrlValueKind::Absolute,
            significant_bits: None,
            param_path: None,
            control: CtrlControl::Free {
                hint: None,
                map: None,
            },
            range: CtrlRange::Full,
            extensions: Extensions::default(),
        }
    }

    pub(super) fn write(&self, o: &mut header::Object) {
        o.insert("title", self.title.as_str().into());
        if let Some(d) = &self.description {
            o.insert("description", d.as_str().into());
        }
        o.insert("ctrlType", self.controller.kind().as_str().into());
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
        if let Some(bits) = self.significant_bits {
            o.insert("numSigBits", i64::from(bits.get()).into());
        }
        if let Some(path) = &self.param_path {
            o.insert("paramPath", path.as_str().into());
        }
        match &self.control {
            CtrlControl::Free { hint, map } => {
                if let Some(hint) = hint {
                    o.insert("typeHint", hint.as_str().into());
                }
                if let Some(map) = map {
                    o.insert("ctrlMapId", map.as_str().into());
                }
            }
            CtrlControl::ValueSelect { map } => {
                o.insert("typeHint", "valueSelect".into());
                o.insert("ctrlMapId", map.as_str().into());
            }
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
        self.extensions.write(o);
    }

    pub(super) fn read(f: &mut Fields<'_>) -> Result<Self, fields::DataError> {
        let title = required_text(f, "title")?;
        let description = f.optional("description", ExpectedJson::String, |j| {
            text(j).map(str::to_owned)
        })?;
        let kind_text = f
            .required("ctrlType", ExpectedJson::String, text)?
            .to_owned();
        let kind = CtrlKind::try_from(kind_text.as_str()).map_err(|e| f.invalid("ctrlType", e))?;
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
        let significant_bits = f
            .optional("numSigBits", ExpectedJson::Integer, integer)?
            .map(|n| narrowed::<u8, SignificantBits>(n).map_err(|e| f.invalid("numSigBits", e)))
            .transpose()?;
        let param_path = f
            .optional("paramPath", ExpectedJson::String, text)?
            .map(|t| ParamPath::try_from(t).map_err(|e| f.invalid("paramPath", e)))
            .transpose()?;
        let hint_text = f.optional("typeHint", ExpectedJson::String, |j| {
            text(j).map(str::to_owned)
        })?;
        let map = f
            .optional("ctrlMapId", ExpectedJson::String, text)?
            .map(|t| ResourceId::try_from(t).map_err(|e| f.invalid("ctrlMapId", e)))
            .transpose()?;
        let control = match hint_text.as_deref() {
            Some("valueSelect") => CtrlControl::ValueSelect {
                map: map.ok_or_else(|| f.fail("ctrlMapId", fields::ValueError::Missing))?,
            },
            Some(other) => CtrlControl::Free {
                hint: Some(TypeHint::try_from(other).map_err(|e| f.invalid("typeHint", e))?),
                map,
            },
            None => CtrlControl::Free { hint: None, map },
        };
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
                return Err(f.fail("minMax", fields::ValueError::Conflicts(Conflict::StepCount)));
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
            significant_bits,
            param_path,
            control,
            range,
            extensions: Extensions::default(),
        })
    }
}

pub(super) fn value_kind(
    f: &mut Fields<'_>,
    name: &'static str,
) -> Result<CtrlValueKind, fields::DataError> {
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
    pub channel: Option<fields::Channel>,
}

pub(super) fn channel_text(channel: &Option<fields::Channel>) -> String {
    channel.map_or_else(String::new, |c| format!(" of Channel {}", c.get()))
}

/// Whether `a` and `b` are the one controller seen as sent and as recognized.
pub(super) fn complementary(a: &Ctrl, b: &Ctrl) -> bool {
    (a.transmit == CtrlValueKind::None && b.recognize == CtrlValueKind::None)
        || (b.transmit == CtrlValueKind::None && a.recognize == CtrlValueKind::None)
}

pub(super) fn check_unique<'a>(
    items: impl Iterator<Item = (Controller, Option<fields::Channel>, &'a Ctrl)>,
) -> Result<(), ControllerListError> {
    let seen: Vec<_> = items.collect();
    for (at, &(controller, channel, ctrl)) in seen.iter().enumerate() {
        for &(other_controller, other_channel, other) in &seen[..at] {
            if (controller, channel) == (other_controller, other_channel)
                && !complementary(ctrl, other)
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
