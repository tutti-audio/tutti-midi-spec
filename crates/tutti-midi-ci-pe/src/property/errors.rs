use super::*;
use alloc::string::String;

/// Why Property Data was refused, and where in it (M2-103 §6.1).
///
/// Reading data returns this, and so does a value that a Resource cannot carry.
///
/// # Examples
///
/// A `DeviceInfo` with nothing in it lacks its first required property:
///
/// ```
/// use tutti_midi_ci_pe::header::{Json, Object};
/// use tutti_midi_ci_pe::property::{Data, ValueError};
/// use tutti_midi_ci_pe::resource::Defined;
///
/// let empty = Json::Object(Object::new());
/// let error = Data::decode(Defined::DeviceInfo, &empty).unwrap_err();
/// assert_eq!(error.place.to_string(), "DeviceInfo.manufacturerId");
/// assert_eq!(error.fault, ValueError::Missing);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("Property Data refused at {place}")]
#[non_exhaustive]
pub struct Error {
    /// Where the fault is.
    pub place: Path,
    /// What is wrong there.
    #[source]
    pub fault: ValueError,
}

/// The kind of JSON value a property must have (M2-103 §8.2).
///
/// Each standard property also says what the elements of an array must be.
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

/// What a property may not appear together with (M2-103 §7.1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Conflict {
    /// A `property`, in a table column that also has a `link`.
    #[error("property")]
    Property,
    /// A `stepCount` (how many positions a controller has), beside a range that already fixes the
    /// values.
    #[error("stepCount")]
    StepCount,
    /// Another entry of the same Resource.
    #[error("another entry of the same Resource")]
    DuplicateEntry,
}

/// What is wrong with a property (M2-103 §6.1).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ValueError {
    /// A required property is absent, or is empty where it must not be (M2-103 §8.3).
    #[error("required and missing")]
    Missing,
    /// The value is the wrong kind of JSON, such as a number for a string.
    #[error("not {0}")]
    WrongType(ExpectedJson),
    /// The value is the right kind of JSON, but out of range or badly formed.
    #[error("not valid: {0}")]
    NotValid(InvalidValueError),
    /// Two properties appear that the spec does not allow together.
    #[error("not allowed with {0}")]
    Conflicts(Conflict),
    /// Something that must be a JSON object, such as the entry of a list, is not one.
    #[error("not an object")]
    NotAnObject,
}

/// Why a value of the right JSON kind is still refused (M2-103 §6.1).
///
/// Most variants carry the error of the Rust type that refused the value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum InvalidValueError {
    /// A string that is too long, too short or uses characters its property does not allow.
    #[error(transparent)]
    Text(#[from] header::TextError),
    /// A string that is not a valid property name.
    #[error(transparent)]
    PropertyName(#[from] PropertyNameError),
    /// A string that is not a valid `clusterType` (what a group of Channels is for).
    #[error(transparent)]
    ClusterType(#[from] ClusterTypeError),
    /// A string that is not a valid `ctrlType` (the kind of controller message).
    #[error(transparent)]
    CtrlType(#[from] CtrlTypeError),
    /// A string that is not a valid `typeHint` (how to show a controller).
    #[error(transparent)]
    TypeHint(#[from] TypeHintError),
    /// A string that is not a valid kind of controller value.
    #[error(transparent)]
    CtrlValueKind(#[from] CtrlValueKindError),
    /// A string that is not a valid `confirmType` (the buttons of a confirmation box).
    #[error(transparent)]
    ConfirmType(#[from] ConfirmTypeError),
    /// A string that is not a valid `confirmIcon` (the icon of that box).
    #[error(transparent)]
    ConfirmIcon(#[from] ConfirmIconError),
    /// A string that is not a valid `canSet` value.
    #[error(transparent)]
    CanSet(#[from] CanSetError),
    /// A string that is not a valid encoding name.
    #[error(transparent)]
    Mutual(#[from] MutualError),
    /// A number that is not a Channel of a Function Block (one functional part of a device).
    #[error(transparent)]
    FunctionBlockChannel(#[from] OutOfRange<Channel>),
    /// A number that is not a MIDI Channel.
    #[error(transparent)]
    MidiChannel(#[from] OutOfRange<MidiChannel>),
    /// A number that is not a MIDI mode.
    #[error(transparent)]
    MidiMode(#[from] ModeError),
    /// A number that is not a controller priority.
    #[error(transparent)]
    Priority(#[from] OutOfRange<Priority>),
    /// A number that is not a count of significant bits.
    #[error(transparent)]
    NumSigBits(#[from] OutOfRange<NumSigBits>),
    /// A number that is not a step count.
    #[error(transparent)]
    StepCount(#[from] OutOfRange<StepCount>),
    /// An integer too big or too small for the unsigned type it is read as.
    #[error("{value} does not fit an unsigned {bits}-bit value")]
    Width {
        /// The integer read.
        value: i64,
        /// The size in bits of the type it was read as.
        bits: u32,
        /// The conversion's own error.
        source: TryFromIntError,
    },
    /// Text that is not JSON of the form Property Exchange uses.
    #[error(transparent)]
    Json(#[from] JsonError),
    /// A `ResourceList` entry that breaks a rule of Property Exchange.
    #[error(transparent)]
    Entry(#[from] EntryError),
    /// A controller list that names one controller twice.
    #[error(transparent)]
    ControllerList(#[from] ControllerListError),
    /// Three bytes that are not a manufacturer id (M2-104 §7.1.3).
    #[error(transparent)]
    ManufacturerId(#[from] ManufacturerIdError),
    /// A `ctrlIndex` (which controller) that does not fit its `ctrlType` (M2-117 Table 5).
    #[error(transparent)]
    ControllerIndex(#[from] ControllerIndexError),
    /// A `paramPath` that is not a JSON Pointer (a path into JSON) of at most 256 bytes (M2-117
    /// Table 5).
    #[error(transparent)]
    ParamPath(#[from] ParamPathError),
    /// A `minMax` range whose minimum is above its maximum (M2-117 Table 5).
    #[error("the minimum is above the maximum")]
    MinAboveMax,
    /// A `defaultCCMap` flag on a controller that is not a Control Change message (M2-117 Table
    /// 20).
    #[error("only a Control Change takes the flag")]
    NotControlChange,
    /// A `selectorAction` Link whose options Resource is not a List Resource (M2-103 §13.1.2).
    #[error("the options Resource of a selector is not a List Resource")]
    NotAListResource,
    /// A manufacturer's `x-` property that a list object cannot carry.
    #[error(transparent)]
    Extension(#[from] ManufacturerSpecificError),
    /// A Resource whose data is JSON was given data that is not.
    #[error("the data has no JSON form")]
    NoJsonForm,
    /// A Resource with a Rust type was given data of another format.
    /// Only State, and Resources with no Rust type, take data that is not JSON.
    #[error("the Resource is defined, so its data has a type")]
    ResourceIsTyped,
}

/// Where in Property Data a fault is (M2-103 §6.1).
///
/// It names a Resource, or an entry of one, and often one property inside it.
/// With no property, the whole thing is at fault.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Path {
    what: String,
    property: Option<String>,
}

impl Path {
    /// Creates a place that means the whole of `what`: a Resource, or an entry of one.
    ///
    /// # Examples
    ///
    /// Printing a place:
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Path;
    ///
    /// let place = Path::new("DeviceInfo");
    /// assert_eq!(place.to_string(), "DeviceInfo");
    /// assert_eq!(place.at_property(), None);
    /// ```
    #[must_use]
    pub fn new(what: impl Into<String>) -> Self {
        Self {
            what: what.into(),
            property: None,
        }
    }

    /// Returns the place of the property `name` inside this one.
    ///
    /// # Examples
    ///
    /// The two parts are printed with a dot between them:
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Path;
    ///
    /// let place = Path::new("DeviceInfo").property("model");
    /// assert_eq!(place.to_string(), "DeviceInfo.model");
    /// assert_eq!(place.what(), "DeviceInfo");
    /// assert_eq!(place.at_property(), Some("model"));
    /// ```
    #[must_use]
    pub fn property(mut self, name: impl Into<String>) -> Self {
        self.property = Some(name.into());
        self
    }

    /// Returns the Resource or entry the fault is in.
    #[must_use]
    pub fn what(&self) -> &str {
        &self.what
    }

    /// Returns the property at fault, or `None` if the whole of [`what`](Self::what) is.
    #[must_use]
    pub fn at_property(&self) -> Option<&str> {
        self.property.as_deref()
    }
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.property {
            Some(property) => write!(f, "{}.{property}", self.what),
            None => f.write_str(&self.what),
        }
    }
}

impl From<&str> for Path {
    fn from(what: &str) -> Self {
        Self::new(what)
    }
}

impl Error {
    pub(crate) fn new(place: impl Into<Path>, fault: ValueError) -> Self {
        Self {
            place: place.into(),
            fault,
        }
    }
}
