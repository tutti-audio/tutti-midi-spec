//! The pieces the Property Data of the standard Resources are made of: ranged
//! numbers, limited text, the closed sets of their enumerated properties, the
//! manufacturer-specific properties, and the reader of an object's properties.

use std::fmt;
use std::num::TryFromIntError;
use tutti_units::OutOfRange;
use tutti_units::Unit;

use tutti_ump::{
    Address, Bank, ControllerNumber, ManufacturerBytesError, MidiChannel, MidiGroup, U7, Voice1,
};

use tutti_midi_derive::{CheckedText, TextEnum};

use crate::resource::controllers::{ControllerIndexError, ControllerListError};
use crate::resource::resource_list::EntryError;
use tutti_midi_ci::{PeJson, PeJsonError, PeObject};
use tutti_midi_ci::{PeTextError, PropertyName, PropertyNameError, UnlistedTextError};

/// A MIDI Channel of a Function Block: 1 to 256, counted from the first
/// Channel of the first Group of the block and on across its Groups
/// (M2-105 Table 10, M2-117 Table 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a channel of a function block (1 to 256)",
    valid = |raw| raw >= 1 && raw <= 256
))]
pub struct PeChannel(u16);

impl PeChannel {
    /// The Channel of a Function Block that starts on `first_group` that `address`
    /// is, counted from the first Channel of the first Group and on across the Groups
    /// (M2-105 Table 10), or `None` for an address of a Group before `first_group`.
    #[must_use]
    pub fn of(first_group: MidiGroup, address: Address) -> Option<Self> {
        let groups = address.group.get().checked_sub(first_group.get())?;
        Self::new(u16::from(groups) * 16 + u16::from(address.channel.get()) + 1)
    }
}

/// The priority of a controller: 1, the most important, to 5, hidden
/// (M2-117 §2.1.1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a priority (1 to 5)", valid = |raw| raw >= 1 && raw <= 5))]
pub struct Priority(u8);

/// The significant bits of a 32-bit controller value: 1 to 32 (M2-117
/// Table 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a count of significant bits (1 to 32)",
    valid = |raw| raw >= 1 && raw <= 32
))]
pub struct SignificantBits(u8);

/// The number of steps of a stepped controller (M2-117 Table 5): at least 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a step count (at least 1)", valid = |raw| raw >= 1))]
pub struct StepCount(u32);

// Owned: the type has no bound, or counts characters, which no byte-bounded
// `Text` expresses.
/// A string a Resource requires: not empty (M2-103 §8.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = PeTextError, check = |t| if t.is_empty() { Err(PeTextError::Empty) } else { Ok(()) })]
pub struct PeText(String);

/// The identifier of a Mode: 1 to 36 characters (M2-106 §2.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = PeTextError, check = |t| chars_between(t, 36))]
pub struct ModeId(String);

/// The name of a Link role this crate has no type for: 1 to 32 characters
/// (M2-103 Table 64).
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = PeTextError, check = |t| chars_between(t, 32))]
pub struct RoleName(String);

/// `text` of 1 to `max` characters.
fn chars_between(text: &str, max: usize) -> Result<(), PeTextError> {
    match text.chars().count() {
        0 => Err(PeTextError::Empty),
        n if n > max => Err(PeTextError::TooManyChars { max }),
        _ => Ok(()),
    }
}

/// A JSON Pointer that names a parameter: at most 256 bytes (M2-117 Table 5).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ParamPath(tutti_midi_ci::JsonPointer);

impl ParamPath {
    /// The most bytes a path takes, 256.
    pub const MAX_LEN: usize = 256;

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// The path `text` spells: a JSON Pointer of at most [`MAX_LEN`](ParamPath::MAX_LEN)
/// bytes; [`ParamPathError::TooLong`] past that, and
/// [`ParamPathError::NotJsonPointer`] for text that is no JSON Pointer.
impl TryFrom<&str> for ParamPath {
    type Error = ParamPathError;

    fn try_from(text: &str) -> Result<Self, ParamPathError> {
        if text.len() > Self::MAX_LEN {
            return Err(ParamPathError::TooLong { len: text.len() });
        }
        tutti_midi_ci::JsonPointer::new(text)
            .map(Self)
            .ok_or(ParamPathError::NotJsonPointer)
    }
}

/// Text that is no [`ParamPath`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ParamPathError {
    /// More than [`ParamPath::MAX_LEN`] bytes (M2-117 Table 5).
    #[error("the path is {len} bytes, and at most {} fit", ParamPath::MAX_LEN)]
    TooLong {
        /// Its length in bytes.
        len: usize,
    },
    /// Not a JSON Pointer (RFC 6901).
    #[error("the path is no JSON Pointer")]
    NotJsonPointer,
}

impl fmt::Display for ParamPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A Bank Select and Program Change, as the `bankPC` property carries them: the
/// three 7-bit values, 0-based (M2-105 Table 10, M2-107 §2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PeBankProgram {
    /// The Bank MSB and LSB.
    pub bank: Bank,
    /// The Program Change number.
    pub program: U7,
}

impl PeBankProgram {
    /// The messages that recall the Program on a Channel, in the order to send them:
    /// Bank Select MSB (Control Change 0), Bank Select LSB (Control Change 32), then
    /// Program Change (M2-107 §2.3). The Channel is the one of the ChannelList entry
    /// whose `links` declared the Program Collection.
    #[must_use]
    pub const fn recall(self) -> [Voice1; 3] {
        [
            Voice1::ControlChange {
                controller: ControllerNumber::BANK_SELECT,
                value: self.bank.msb,
            },
            Voice1::ControlChange {
                controller: ControllerNumber::BANK_SELECT_LSB,
                value: self.bank.lsb,
            },
            Voice1::ProgramChange(self.program),
        ]
    }

    pub(super) fn to_json(self) -> PeJson {
        ints(&[self.bank.msb.get(), self.bank.lsb.get(), self.program.get()])
    }

    pub(super) fn from_json(json: &PeJson) -> Option<Self> {
        let [msb, lsb, program] = u7_array::<3>(json)?;
        Some(Self {
            bank: Bank { msb, lsb },
            program,
        })
    }
}

/// A MIDI mode: Omni on or off, Poly or Mono (M2-108 §2.2). The numbers are
/// those of the Complete MIDI 1.0 Detailed Specification's modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PeMidiMode {
    /// 1: Omni On, Poly.
    OmniOnPoly,
    /// 2: Omni On, Mono.
    OmniOnMono,
    /// 3: Omni Off, Poly.
    OmniOffPoly,
    /// 4: Omni Off, Mono.
    OmniOffMono,
}

impl PeMidiMode {
    /// The number the property carries, 1 to 4.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::OmniOnPoly => 1,
            Self::OmniOnMono => 2,
            Self::OmniOffPoly => 3,
            Self::OmniOffMono => 4,
        }
    }

    /// The mode a number names, or `None` outside 1 to 4.
    #[must_use]
    pub const fn new(number: u8) -> Option<Self> {
        match number {
            1 => Some(Self::OmniOnPoly),
            2 => Some(Self::OmniOnMono),
            3 => Some(Self::OmniOffPoly),
            4 => Some(Self::OmniOffMono),
            _ => None,
        }
    }
}

/// A raw number that is not a MIDI mode: outside 1 to 4.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0} is not a MIDI mode (1 to 4)")]
#[non_exhaustive]
pub struct PeMidiModeError(pub i64);

impl TryFrom<i64> for PeMidiMode {
    type Error = PeMidiModeError;

    fn try_from(number: i64) -> Result<Self, PeMidiModeError> {
        u8::try_from(number)
            .ok()
            .and_then(Self::new)
            .ok_or(PeMidiModeError(number))
    }
}

/// The kind of a Cluster of Channels (M2-105 Table 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
#[text_enum(error = UnlistedTextError)]
pub enum ClusterKind {
    /// `other`: any Cluster.
    #[text("other")]
    Other,
    /// `profile`: a Cluster of a MIDI-CI Profile, MPE's included.
    #[text("profile")]
    Profile,
    /// `mpe1`: an MPE zone of MPE 1.x, not the Profile.
    #[text("mpe1")]
    Mpe1,
}

/// The kind of a controller message (M2-117 Table 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
#[text_enum(error = UnlistedTextError)]
pub enum CtrlKind {
    /// `cc`: Control Change.
    #[text("cc")]
    ControlChange,
    /// `chPress`: Channel Pressure.
    #[text("chPress")]
    ChannelPressure,
    /// `pPress`: Poly Pressure.
    #[text("pPress")]
    PolyPressure,
    /// `nrpn`: an Assignable Controller.
    #[text("nrpn")]
    Nrpn,
    /// `rpn`: a Registered Controller.
    #[text("rpn")]
    Rpn,
    /// `pBend`: Pitch Bend.
    #[text("pBend")]
    PitchBend,
    /// `pnrc`: a Per-Note Registered Controller (MIDI 2.0 only).
    #[text("pnrc")]
    PerNoteRegistered,
    /// `pnac`: a Per-Note Assignable Controller (MIDI 2.0 only).
    #[text("pnac")]
    PerNoteAssignable,
    /// `pnp`: Per-Note Pitch Bend (MIDI 2.0 only).
    #[text("pnp")]
    PerNotePitchBend,
}

/// The kind of value a controller sends or recognizes (M2-117 Table 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
#[text_enum(error = UnlistedTextError)]
pub enum CtrlValueKind {
    /// `absolute`: absolute values, the default.
    #[text("absolute")]
    Absolute,
    /// `relative`: relative values.
    #[text("relative")]
    Relative,
    /// `both`: absolute and relative values.
    #[text("both")]
    Both,
    /// `none`: no value.
    #[text("none")]
    None,
}

/// The control that suits a controller, except `valueSelect`, which names a
/// map and so is a [`CtrlControl`](crate::CtrlControl) of its own (M2-117
/// §2.1.1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
#[text_enum(error = UnlistedTextError)]
pub enum TypeHint {
    /// `continuous`: a contiguous set of values.
    #[text("continuous")]
    Continuous,
    /// `momentary`: a binary switch that follows the control.
    #[text("momentary")]
    Momentary,
    /// `toggle`: a binary switch that alternates.
    #[text("toggle")]
    Toggle,
    /// `relative`: relative values.
    #[text("relative")]
    Relative,
}

/// An array of integers as JSON.
pub(super) fn ints(values: &[u8]) -> PeJson {
    PeJson::Array(
        values
            .iter()
            .map(|&n| PeJson::Integer(i64::from(n)))
            .collect(),
    )
}

/// The integer `n` as the `T` of raw width `R`.
pub(super) fn narrowed<R, T>(n: i64) -> Result<T, InvalidValueError>
where
    R: TryFrom<i64, Error = TryFromIntError>,
    T: TryFrom<R>,
    InvalidValueError: From<T::Error>,
{
    let raw = R::try_from(n).map_err(|source| InvalidValueError::Width {
        value: n,
        bits: u32::try_from(8 * std::mem::size_of::<R>()).unwrap_or(u32::MAX),
        source,
    })?;
    Ok(T::try_from(raw)?)
}

/// An array of `N` 7-bit integers.
pub(super) fn u7_array<const N: usize>(json: &PeJson) -> Option<[U7; N]> {
    let items = json.as_array()?;
    if items.len() != N {
        return None;
    }
    let mut out = [U7::new(0).unwrap(); N];
    for (slot, item) in out.iter_mut().zip(items) {
        let PeJson::Integer(n) = item else {
            return None;
        };
        *slot = U7::new(u8::try_from(*n).ok()?)?;
    }
    Some(out)
}

/// A property that cannot be read from Property Data, or a value a Resource
/// refuses to carry.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("Property Data refused at {place}")]
#[non_exhaustive]
pub struct PeDataError {
    /// Where the fault is.
    pub place: Place,
    /// What is wrong with it.
    #[source]
    pub fault: PeDataValueError,
}

/// The JSON type a property of Property Data must have (M2-103 §8.2, with the
/// element form each standard property gives it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum ExpectedJson {
    /// Any JSON value.
    #[error("any JSON value")]
    Any,
    /// A boolean.
    #[error("a boolean")]
    Boolean,
    /// An integer.
    #[error("an integer")]
    Integer,
    /// An unsigned 32-bit integer.
    #[error("an unsigned 32-bit integer")]
    Unsigned32,
    /// A string.
    #[error("a string")]
    String,
    /// An object.
    #[error("an object")]
    Object,
    /// An array.
    #[error("an array")]
    Array,
    /// An array of integers.
    #[error("an array of integers")]
    IntegerArray,
    /// An array of 2 unsigned 32-bit integers.
    #[error("an array of 2 unsigned 32-bit integers")]
    Unsigned32Pair,
    /// An array of this many data bytes.
    #[error("an array of {0} data bytes")]
    DataBytes(u8),
}

/// The property a property of Property Data cannot be given beside.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Conflict {
    /// A link that names a `property`.
    #[error("property")]
    Property,
    /// A `stepCount` beside a range that fixes the values.
    #[error("stepCount")]
    StepCount,
    /// Another entry of the same Resource.
    #[error("another entry of the same Resource")]
    DuplicateEntry,
}

/// What is wrong with a property of Property Data.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PeDataValueError {
    /// The property is required and absent, or empty where the spec requires it
    /// not to be (M2-103 §8.3).
    #[error("required and missing")]
    Missing,
    /// The value is not of the type the property has.
    #[error("not {0}")]
    WrongType(ExpectedJson),
    /// The value is of the type and outside the range or form the spec allows.
    #[error("not valid: {0}")]
    NotValid(InvalidValueError),
    /// Two properties the spec does not allow together.
    #[error("not allowed with {0}")]
    Conflicts(Conflict),
    /// The entry of a list is not an object.
    #[error("not an object")]
    NotAnObject,
}

/// Why a value of the right JSON type is not valid: the error of the type that
/// refuses it, or the form of the spec that it breaks where no type holds it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum InvalidValueError {
    /// A text that breaks the limit of its text type.
    #[error(transparent)]
    Text(#[from] PeTextError),
    /// A text that is no property name.
    #[error(transparent)]
    PropertyName(#[from] PropertyNameError),
    /// A text that none of the values of a closed set.
    #[error(transparent)]
    Unlisted(#[from] UnlistedTextError),
    /// A number that is no Channel of a Function Block.
    #[error(transparent)]
    FunctionBlockChannel(#[from] OutOfRange<PeChannel>),
    /// A number that is no MIDI Channel.
    #[error(transparent)]
    MidiChannel(#[from] OutOfRange<MidiChannel>),
    /// A number that is no MIDI mode.
    #[error(transparent)]
    MidiMode(#[from] PeMidiModeError),
    /// A number that is no controller priority.
    #[error(transparent)]
    Priority(#[from] OutOfRange<Priority>),
    /// A number that is no count of significant bits.
    #[error(transparent)]
    SignificantBits(#[from] OutOfRange<SignificantBits>),
    /// A number that is no step count.
    #[error(transparent)]
    StepCount(#[from] OutOfRange<StepCount>),
    /// An integer outside the unsigned width of the value it is read as.
    #[error("{value} does not fit an unsigned {bits}-bit value")]
    Width {
        /// The integer read.
        value: i64,
        /// The bits of the width it was read as.
        bits: u32,
        /// Why it does not fit.
        source: TryFromIntError,
    },
    /// Text that is not JSON of the Property Exchange form.
    #[error(transparent)]
    Json(#[from] PeJsonError),
    /// A ResourceList entry the rules of Property Exchange refuse.
    #[error(transparent)]
    Entry(#[from] EntryError),
    /// A controller list with a controller listed twice.
    #[error(transparent)]
    ControllerListError(#[from] ControllerListError),
    /// Three bytes that are no Manufacturer id (M2-104 §7.1.3).
    #[error(transparent)]
    ManufacturerId(#[from] ManufacturerBytesError),
    /// A `ctrlIndex` that does not fit the `ctrlType` (M2-117 Table 5).
    #[error(transparent)]
    ControllerIndex(#[from] ControllerIndexError),
    /// A `paramPath` that is no JSON Pointer of at most 256 bytes (M2-117
    /// Table 5).
    #[error(transparent)]
    ParamPath(#[from] ParamPathError),
    /// A `minMax` whose minimum is above its maximum (M2-117 Table 5).
    #[error("the minimum is above the maximum")]
    MinAboveMax,
    /// A `defaultCCMap` of a controller that is not a Control Change (M2-117
    /// Table 20).
    #[error("only a Control Change takes the flag")]
    NotControlChange,
    /// The options Resource of a `selectorAction` Link, which is no List Resource
    /// (M2-103 §13.1.2).
    #[error("the options Resource of a selector is not a List Resource")]
    NotAListResource,
    /// An `x-` property a list object cannot hold.
    #[error(transparent)]
    Extension(#[from] ExtensionError),
    /// Data of a Resource that has a JSON form, held in none.
    #[error("the data has no JSON form")]
    NoJsonForm,
    /// Data of a Resource the spec defines, where only a Resource without a
    /// definition holds data of any form.
    #[error("the Resource is defined, so its data has a type")]
    ResourceIsTyped,
}

/// Where in Property Data a fault is: what holds it (a Resource, or an entry of
/// one), and the property of it when one is at fault, so the whole Property
/// Data is the fault when there is none.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    what: String,
    property: Option<String>,
}

impl Place {
    /// The Resource, or the entry of one, as a whole.
    #[must_use]
    pub fn of(what: impl Into<String>) -> Self {
        Self {
            what: what.into(),
            property: None,
        }
    }

    /// The property `name` of it.
    #[must_use]
    pub fn property(mut self, name: impl Into<String>) -> Self {
        self.property = Some(name.into());
        self
    }

    /// What holds the fault: a Resource, or an entry of one.
    #[must_use]
    pub fn what(&self) -> &str {
        &self.what
    }

    /// The property at fault, or `None` when the whole of [`what`](Self::what) is.
    #[must_use]
    pub fn at_property(&self) -> Option<&str> {
        self.property.as_deref()
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.property {
            Some(property) => write!(f, "{}.{property}", self.what),
            None => f.write_str(&self.what),
        }
    }
}

impl From<&str> for Place {
    fn from(what: &str) -> Self {
        Self::of(what)
    }
}

impl PeDataError {
    pub(super) fn new(place: impl Into<Place>, fault: PeDataValueError) -> Self {
        Self {
            place: place.into(),
            fault,
        }
    }
}

/// The manufacturer-specific properties of an object: names that start `x-`
/// (M2-103 §6.1.4), kept and written back.
///
/// On the object of a List Resource a value is a plain value, or an array of plain
/// values (null, a boolean, a number or a string), never an object or a nested array
/// (§8.6.1); `Default` is that form. DeviceInfo's has any JSON value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PeExtensions {
    items: Vec<(PropertyName, PeJson)>,
    nested: bool,
}

/// A property of a list object that cannot be an extension.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ExtensionError {
    /// A name that does not start with `x-`, so is not manufacturer-specific.
    #[error("{:?} does not start with \"x-\"", .0.as_str())]
    NotVendorName(PropertyName),
    /// A value of a list object that is an object or holds one, or an array that
    /// holds an array (M2-103 §8.6.1).
    #[error("a list object holds plain values and arrays of them, not objects")]
    Nested,
}

impl ExtensionError {
    fn check(value: &PeJson) -> Result<(), Self> {
        let plain = |j: &PeJson| j.is_scalar() || matches!(j, PeJson::Null);
        let flat = plain(value)
            || value
                .as_array()
                .is_some_and(|items| items.iter().all(plain));
        if flat { Ok(()) } else { Err(Self::Nested) }
    }
}

impl PeExtensions {
    /// Adds a property, replacing the value of one with the same name.
    ///
    /// # Errors
    ///
    /// [`ExtensionError::NotVendorName`] unless the name starts `x-`, and
    /// [`ExtensionError::Nested`] for a value a list object does not hold.
    pub fn insert(&mut self, name: PropertyName, value: PeJson) -> Result<(), ExtensionError> {
        if !name.as_str().starts_with("x-") {
            return Err(ExtensionError::NotVendorName(name));
        }
        if !self.nested {
            ExtensionError::check(&value)?;
        }
        match self.items.iter_mut().find(|(n, _)| *n == name) {
            Some((_, old)) => *old = value,
            None => self.items.push((name, value)),
        }
        Ok(())
    }

    /// The value of the property `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&PeJson> {
        self.items
            .iter()
            .find(|(n, _)| n.as_str() == name)
            .map(|(_, v)| v)
    }

    /// The properties, in order.
    pub fn iter(
        &self,
    ) -> impl ExactSizeIterator<Item = (&PropertyName, &PeJson)> + DoubleEndedIterator {
        self.items.iter().map(|(name, value)| (name, value))
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(super) fn write(&self, object: &mut PeObject) {
        for (name, value) in &self.items {
            object.insert(name.as_str(), value.clone());
        }
    }
}

/// The properties of one object being read: each is taken once, and what is
/// left is the manufacturer-specific ones (or a name that is none).
pub(super) struct Fields<'a> {
    what: &'static str,
    left: Vec<(&'a str, &'a PeJson)>,
}

impl<'a> Fields<'a> {
    pub(super) fn new(json: &'a PeJson, what: &'static str) -> Result<Self, PeDataError> {
        match json {
            PeJson::Object(object) => Ok(Self {
                what,
                left: object
                    .iter()
                    .map(|(name, value)| (name.as_str(), value))
                    .collect(),
            }),
            _ => Err(PeDataError::new(what, PeDataValueError::NotAnObject)),
        }
    }

    pub(super) fn fail(&self, name: &str, fault: PeDataValueError) -> PeDataError {
        PeDataError::new(Place::of(self.what).property(name), fault)
    }

    /// The fault of the property `name` whose value is invalid for `why`.
    pub(super) fn invalid(&self, name: &str, why: impl Into<InvalidValueError>) -> PeDataError {
        self.fail(name, PeDataValueError::NotValid(why.into()))
    }

    fn take(&mut self, name: &str) -> Option<&'a PeJson> {
        let at = self.left.iter().position(|(n, _)| *n == name)?;
        Some(self.left.remove(at).1)
    }

    /// The property `name` read by `read`, or `None` when it is absent.
    ///
    /// # Errors
    ///
    /// The property is there and `read` refuses it, as `expected`.
    pub(super) fn optional<T>(
        &mut self,
        name: &'static str,
        expected: ExpectedJson,
        read: impl FnOnce(&'a PeJson) -> Option<T>,
    ) -> Result<Option<T>, PeDataError> {
        match self.take(name) {
            None => Ok(None),
            Some(json) => read(json)
                .map(Some)
                .ok_or_else(|| self.fail(name, PeDataValueError::WrongType(expected))),
        }
    }

    /// The property `name`, which the object must have.
    pub(super) fn required<T>(
        &mut self,
        name: &'static str,
        expected: ExpectedJson,
        read: impl FnOnce(&'a PeJson) -> Option<T>,
    ) -> Result<T, PeDataError> {
        self.optional(name, expected, read)?
            .ok_or_else(|| self.fail(name, PeDataValueError::Missing))
    }

    /// The remaining properties: those that start `x-` are the manufacturer's;
    /// another that is a valid property name is a later version's and is
    /// dropped.
    ///
    /// # Errors
    ///
    /// [`PeDataValueError::NotValid`] for a name that is no property name.
    pub(super) fn finish(self) -> Result<PeExtensions, PeDataError> {
        self.finish_as(PeExtensions::default())
    }

    /// [`finish`](Self::finish) for an object that is no list object: its
    /// extensions hold any JSON value.
    pub(super) fn finish_unrestricted(self) -> Result<PeExtensions, PeDataError> {
        self.finish_as(PeExtensions {
            items: Vec::new(),
            nested: true,
        })
    }

    fn finish_as(self, mut extensions: PeExtensions) -> Result<PeExtensions, PeDataError> {
        for (name, value) in self.left {
            let valid = PropertyName::try_from(name).map_err(|e| {
                PeDataError::new(
                    Place::of(self.what).property(name),
                    PeDataValueError::NotValid(e.into()),
                )
            })?;
            if valid.as_str().starts_with("x-") {
                let place = Place::of(self.what).property(name);
                extensions.insert(valid, value.clone()).map_err(|e| {
                    PeDataError::new(
                        place,
                        PeDataValueError::NotValid(InvalidValueError::Extension(e)),
                    )
                })?;
            }
        }
        Ok(extensions)
    }
}

pub(super) fn text(json: &PeJson) -> Option<&str> {
    json.as_str()
}

pub(super) fn boolean(json: &PeJson) -> Option<bool> {
    match json {
        PeJson::Bool(b) => Some(*b),
        _ => None,
    }
}

pub(super) fn integer(json: &PeJson) -> Option<i64> {
    match json {
        PeJson::Integer(n) => Some(*n),
        _ => None,
    }
}

pub(super) fn unsigned32(json: &PeJson) -> Option<u32> {
    u32::try_from(integer(json)?).ok()
}

/// A required, non-empty text property.
pub(super) fn required_text(
    fields: &mut Fields<'_>,
    name: &'static str,
) -> Result<PeText, PeDataError> {
    let text = fields.required(name, ExpectedJson::String, |j| text(j).map(str::to_owned))?;
    PeText::new(&text).ok_or_else(|| fields.fail(name, PeDataValueError::Missing))
}

/// A property that is an array of `T` read by `read`, each element or none.
pub(super) fn list<T>(
    fields: &mut Fields<'_>,
    name: &'static str,
    read: impl Fn(&PeJson) -> Result<T, PeDataValueError>,
) -> Result<Vec<T>, PeDataError> {
    let Some(items) = fields.optional(name, ExpectedJson::Array, |j| {
        j.as_array().map(<[PeJson]>::to_vec)
    })?
    else {
        return Ok(Vec::new());
    };
    items
        .iter()
        .map(|item| read(item).map_err(|fault| fields.fail(name, fault)))
        .collect()
}

/// The unsigned 32-bit integer of a JSON value.
pub(super) fn u32_json(value: u32) -> PeJson {
    PeJson::Integer(i64::from(value))
}

#[cfg(test)]
mod tests;
