use super::*;
use alloc::string::String;

/// A property that cannot be read from Property Data, or a value a Resource
/// refuses to carry (M2-103 §6.1).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("Property Data refused at {place}")]
#[non_exhaustive]
pub struct Error {
    /// Where the fault is.
    pub place: Path,
    /// What is wrong with it.
    #[source]
    pub fault: ValueError,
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

/// The property that another property cannot appear together with (M2-103 §7.1.1).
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

/// What is wrong with a property of Property Data (M2-103 §6.1).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ValueError {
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
/// refuses it, or the form of the spec that it breaks where no type holds it (M2-103 §6.1).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum InvalidValueError {
    /// A text that breaks the limit of its text type.
    #[error(transparent)]
    Text(#[from] header::TextError),
    /// The text is not a valid property name.
    #[error(transparent)]
    PropertyName(#[from] PropertyNameError),
    /// The text is not a valid `clusterType`.
    #[error(transparent)]
    ClusterType(#[from] ClusterTypeError),
    /// The text is not a valid `ctrlType`.
    #[error(transparent)]
    CtrlType(#[from] CtrlTypeError),
    /// The text is not a valid `typeHint`.
    #[error(transparent)]
    TypeHint(#[from] TypeHintError),
    /// The text is not a valid value kind of a controller.
    #[error(transparent)]
    CtrlValueKind(#[from] CtrlValueKindError),
    /// The text is not a valid `confirmType`.
    #[error(transparent)]
    ConfirmType(#[from] ConfirmTypeError),
    /// The text is not a valid `confirmIcon`.
    #[error(transparent)]
    ConfirmIcon(#[from] ConfirmIconError),
    /// The text is not a valid `canSet` value.
    #[error(transparent)]
    CanSet(#[from] CanSetError),
    /// The text is not a valid encoding.
    #[error(transparent)]
    Mutual(#[from] MutualError),
    /// A number that is no Channel of a Function Block.
    #[error(transparent)]
    FunctionBlockChannel(#[from] OutOfRange<Channel>),
    /// A number that is no MIDI Channel.
    #[error(transparent)]
    MidiChannel(#[from] OutOfRange<MidiChannel>),
    /// A number that is no MIDI mode.
    #[error(transparent)]
    MidiMode(#[from] ModeError),
    /// A number that is no controller priority.
    #[error(transparent)]
    Priority(#[from] OutOfRange<Priority>),
    /// A number that is no count of significant bits.
    #[error(transparent)]
    NumSigBits(#[from] OutOfRange<NumSigBits>),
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
    /// The text is not JSON of the form Property Exchange uses.
    #[error(transparent)]
    Json(#[from] JsonError),
    /// A ResourceList entry the rules of Property Exchange refuse.
    #[error(transparent)]
    Entry(#[from] EntryError),
    /// A controller list that lists a controller twice.
    #[error(transparent)]
    ControllerList(#[from] ControllerListError),
    /// Three bytes that are no Manufacturer id (M2-104 §7.1.3).
    #[error(transparent)]
    ManufacturerId(#[from] ManufacturerIdError),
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
    Extension(#[from] ManufacturerSpecificError),
    /// A Resource that has JSON Property Data was given data that is not JSON.
    #[error("the data has no JSON form")]
    NoJsonForm,
    /// A Resource that the specification defines must use its own data type; only
    /// other Resources can hold data of any form.
    #[error("the Resource is defined, so its data has a type")]
    ResourceIsTyped,
}

/// Where in Property Data a fault is: what holds it (a Resource, or an entry of
/// one), and the property of it when one is at fault, so the whole Property
/// Data is the fault when there is none (M2-103 §6.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Path {
    what: String,
    property: Option<String>,
}

impl Path {
    /// Creates a place that is the whole of a Resource or of one of its entries. Use
    /// [`property`](Self::property) to point at a property inside it.
    #[must_use]
    pub fn new(what: impl Into<String>) -> Self {
        Self {
            what: what.into(),
            property: None,
        }
    }

    /// Narrows the place to the property `name` inside it.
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
