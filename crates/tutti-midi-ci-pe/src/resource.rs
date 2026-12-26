//! The named things a device can be asked about, and the data each one carries.
//!
//! A *Resource* is one named thing that can be read or set, such as `DeviceInfo` or `LocalOn`.
//! The *Initiator* is the device that asks, and the *Responder* is the device that answers.
//! Property Exchange (M2-103 §8) sends each Resource's data, its *Property Data*, as JSON.
//!
//! Each family of Resources has a module here with the Rust type of its data. You name a Resource
//! with [`Defined`] or [`Resource`], and describe one you offer with a [`resource_list::Entry`].
//!
//! # Examples
//!
//! A name on the wire is either a standard Resource or some other:
//!
//! ```
//! use tutti_midi_ci_pe::header::ResourceName;
//! use tutti_midi_ci_pe::resource::{Defined, Resource};
//!
//! let name = ResourceName::new("DeviceInfo").unwrap();
//! assert_eq!(Resource::from_name(&name), Defined::DeviceInfo);
//!
//! let name = ResourceName::new("X-Drawbars").unwrap();
//! assert!(matches!(Resource::from_name(&name), Resource::Other(_)));
//! ```

use crate::resource::resource_list::CanSet;
use crate::resource::resource_list::Defaults;
use crate::resource::resource_list::ResIdUse;
pub mod channels;
pub mod controllers;
pub mod device_info;
pub mod json_schema;
pub mod links;
pub mod list;
pub mod mode_list;
pub mod program_list;
pub mod resource_list;
pub(crate) mod simple;
pub(crate) mod spec;
pub mod state;

use core::fmt;

use tutti_midi_derive::TextEnum;

use crate::header::ResourceName;

/// The name of a Resource a manufacturer made up, which starts with `X-`.
///
/// After the `X-` come ASCII letters and digits, 36 characters in all (M2-103 §8.4, Table 13).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::Custom;
///
/// assert_eq!(Custom::new("X-Drawbars").unwrap().as_str(), "X-Drawbars");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Custom(ResourceName);

impl Custom {
    /// Returns the Resource `text` names, or `None` if it is not a manufacturer's name.
    ///
    /// # Examples
    ///
    /// The name needs the `X-` prefix and only letters and digits after it:
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Custom;
    ///
    /// assert!(Custom::new("X-Drawbars").is_some());
    /// assert!(Custom::new("Drawbars").is_none());
    /// assert!(Custom::new("X-draw bars").is_none());
    /// ```
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        text.starts_with("X-")
            .then(|| ResourceName::new(text).map(Self))
            .flatten()
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// A standard Resource: one the MIDI specifications define and this crate has a type for.
///
/// These are the Resources of M2-103 and its companion documents. How each may be used is fixed by
/// the spec, so a ResourceList entry never changes `canGet`, `canSet`, `requireResId`,
/// `canPaginate` or `schema` for them (M2-103 §14.3).
///
/// # Examples
///
/// Each name is spelled as in the JSON:
///
/// ```
/// use tutti_midi_ci_pe::resource::Defined;
///
/// assert_eq!(Defined::LocalOn.as_str(), "LocalOn");
/// assert_eq!(Defined::new("JSONSchema"), Some(Defined::JsonSchema));
/// assert_eq!(Defined::new("Volume"), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum Defined {
    /// `ResourceList`: the Resources a device has (M2-103 §14).
    #[text("ResourceList")]
    ResourceList,
    /// `DeviceInfo`: what the device is (M2-105 §3).
    #[text("DeviceInfo")]
    DeviceInfo,
    /// `ChannelList`: the Channels in use (M2-105 §4).
    #[text("ChannelList")]
    ChannelList,
    /// JSONSchema: a JSON Schema a ResourceList entry refers to (M2-105 §5).
    #[text("JSONSchema")]
    JsonSchema,
    /// `ModeList`: the Modes of the device (M2-106 §2).
    #[text("ModeList")]
    ModeList,
    /// `CurrentMode`: the Mode in use (M2-106 §3).
    #[text("CurrentMode")]
    CurrentMode,
    /// `ChannelMode`: the Omni and Poly/Mono mode of a one-channel device
    /// (M2-108 §2).
    #[text("ChannelMode")]
    ChannelMode,
    /// `BasicChannelRx`: the Channel received on (M2-108 §3).
    #[text("BasicChannelRx")]
    BasicChannelRx,
    /// `BasicChannelTx`: the Channel sent on (M2-108 §4).
    #[text("BasicChannelTx")]
    BasicChannelTx,
    /// `ProgramList`: the Programs of a Program Collection (M2-107 §2).
    #[text("ProgramList")]
    ProgramList,
    /// `LocalOn`: whether the local input drives the tone generator (M2-109 §2).
    #[text("LocalOn")]
    LocalOn,
    /// `ExternalSync`: whether the clock follows external MIDI sync (M2-112 §2).
    #[text("ExternalSync")]
    ExternalSync,
    /// `AllCtrlList`: the controllers of every Channel (M2-117 §2).
    #[text("AllCtrlList")]
    AllCtrlList,
    /// `ChCtrlList`: the controllers of one Channel of the ChannelList (M2-117 §3).
    #[text("ChCtrlList")]
    ChCtrlList,
    /// `CtrlMapList`: the named values of a controller (M2-117 §4).
    #[text("CtrlMapList")]
    CtrlMapList,
    /// `StateList`: the states of the device (M2-111 §2).
    #[text("StateList")]
    StateList,
    /// `State`: one state of the device, to save and to restore (M2-111 §3).
    #[text("State")]
    State,
}

/// What the spec says of one standard Resource besides its data type
/// (M2-103 §8.5, §14.3): the one row of it.
struct Row {
    requires_res_id: bool,
    can_set: CanSet,
    can_paginate: bool,
}

impl Row {
    /// A read only Resource that needs no `resId` and has no pages: the
    /// default row.
    const READ_ONLY: Self = Self {
        requires_res_id: false,
        can_set: CanSet::None,
        can_paginate: false,
    };

    const fn res_id(self) -> Self {
        Self {
            requires_res_id: true,
            ..self
        }
    }

    const fn settable(self) -> Self {
        Self {
            can_set: CanSet::Full,
            ..self
        }
    }

    const fn paginated(self) -> Self {
        Self {
            can_paginate: true,
            ..self
        }
    }
}

impl Defined {
    const fn row(self) -> Row {
        use Defined as R;
        let read_only = Row::READ_ONLY;
        match self {
            R::ResourceList
            | R::DeviceInfo
            | R::ChannelList
            | R::ModeList
            | R::ChannelMode
            | R::AllCtrlList
            | R::StateList => read_only,
            R::JsonSchema | R::ChCtrlList | R::CtrlMapList => read_only.res_id(),
            R::CurrentMode
            | R::BasicChannelRx
            | R::BasicChannelTx
            | R::LocalOn
            | R::ExternalSync => read_only.settable(),
            R::ProgramList => read_only.res_id().paginated(),
            R::State => read_only.res_id().settable(),
        }
    }

    /// Returns whether the Resource is a List Resource, one whose name ends in `List` (M2-103
    /// §8.6).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Defined;
    ///
    /// assert!(Defined::ProgramList.is_list());
    /// assert!(!Defined::DeviceInfo.is_list());
    /// ```
    #[must_use]
    pub fn is_list(self) -> bool {
        names_a_list(self.as_str())
    }

    /// Returns whether a request for this Resource must say which entry it means, with a `resId`.
    ///
    /// `ProgramList`, `ChCtrlList`, `CtrlMapList`, `JSONSchema` and `State` each have several
    /// entries. The other standard Resources have none.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Defined;
    ///
    /// assert!(Defined::State.requires_res_id());
    /// assert!(!Defined::LocalOn.requires_res_id());
    /// ```
    #[must_use]
    pub const fn requires_res_id(self) -> bool {
        self.row().requires_res_id
    }

    /// Returns what the Resource allows when its ResourceList entry says nothing.
    ///
    /// # Examples
    ///
    /// `LocalOn` can be read and set, and `DeviceInfo` can only be read:
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::resource_list::CanSet;
    ///
    /// assert_eq!(Defined::LocalOn.defaults().can_set, CanSet::Full);
    /// assert_eq!(Defined::DeviceInfo.defaults().can_set, CanSet::None);
    /// assert!(!Defined::LocalOn.defaults().can_subscribe);
    /// ```
    #[must_use]
    pub const fn defaults(self) -> Defaults {
        let row = self.row();
        Defaults {
            can_get: true,
            can_set: row.can_set,
            can_subscribe: false,
            can_paginate: row.can_paginate,
            require_res_id: row.requires_res_id,
        }
    }
}

/// Whether a Resource name is a List Resource's: it ends `List` (M2-103 §8.6).
fn names_a_list(name: &str) -> bool {
    name.ends_with("List")
}

/// The name of a Resource that is neither standard nor a manufacturer's own.
///
/// Another specification may define it, so its ResourceList entry says for itself how it can be
/// used (M2-103 §8.3).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::Unrecognized;
///
/// assert_eq!(Unrecognized::new("Tempo").unwrap().as_str(), "Tempo");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Unrecognized(ResourceName);

impl Unrecognized {
    /// Returns the Resource `text` names, or `None` if it has another kind of name.
    ///
    /// # Examples
    ///
    /// Standard names, `X-` names and names with bad characters are all refused:
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Unrecognized;
    ///
    /// assert!(Unrecognized::new("Tempo").is_some());
    /// assert!(Unrecognized::new("LocalOn").is_none());
    /// assert!(Unrecognized::new("X-Tempo").is_none());
    /// assert!(Unrecognized::new("a b").is_none());
    /// ```
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        if Defined::new(text).is_some() || text.starts_with("X-") {
            return None;
        }
        ResourceName::new(text).map(Self)
    }

    /// Returns the name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// A Resource this crate has no Rust type for.
///
/// It is a manufacturer's own, or one that another specification defines. Its data is kept as JSON
/// or bytes ([`OtherData`](crate::property::OtherData)), and its ResourceList entry says how it can
/// be used.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::{Custom, Other};
///
/// let other = Other::from(Custom::new("X-Drawbars").unwrap());
/// assert_eq!(other.to_string(), "X-Drawbars");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Other {
    /// A manufacturer's Resource. Its ResourceList entry carries a schema (M2-103 §14.4).
    Custom(Custom),
    /// A name that is neither standard nor a manufacturer's.
    Unrecognized(Unrecognized),
}

impl Other {
    /// Returns the name as text, as it is written in JSON.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Custom(custom) => custom.as_str(),
            Self::Unrecognized(name) => name.as_str(),
        }
    }

    /// What such a Resource allows when its ResourceList entry says nothing (M2-103 §14.3).
    pub const DEFAULTS: Defaults = Defaults {
        can_get: true,
        can_set: CanSet::None,
        can_subscribe: false,
        can_paginate: false,
        require_res_id: false,
    };
}

impl From<Custom> for Other {
    fn from(custom: Custom) -> Self {
        Self::Custom(custom)
    }
}

impl fmt::Display for Other {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A Resource of either kind: standard, or one this crate has no type for (M2-103 §8).
///
/// A [`Defined`] converts into it with `From`, and methods that take a Resource by value accept
/// `impl Into<Resource>`.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::{Defined, Resource};
///
/// let resource = Resource::from(Defined::ModeList);
/// assert_eq!(resource, Defined::ModeList);
/// assert_eq!(resource.to_string(), "ModeList");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Resource {
    /// A standard Resource.
    Defined(Defined),
    /// A Resource this crate has no type for.
    Other(Other),
}

impl fmt::Display for Resource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<Defined> for Resource {
    fn from(resource: Defined) -> Self {
        Self::Defined(resource)
    }
}

impl From<Other> for Resource {
    fn from(resource: Other) -> Self {
        Self::Other(resource)
    }
}

impl From<Custom> for Resource {
    fn from(resource: Custom) -> Self {
        Self::Other(resource.into())
    }
}

impl From<&Self> for Resource {
    fn from(resource: &Self) -> Self {
        resource.clone()
    }
}

impl PartialEq<Defined> for Resource {
    fn eq(&self, other: &Defined) -> bool {
        *self == Self::Defined(*other)
    }
}

impl Resource {
    /// Returns the Resource that a name on the wire stands for.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::ResourceName;
    /// use tutti_midi_ci_pe::resource::{Defined, Resource};
    ///
    /// let name = ResourceName::new("ChannelList").unwrap();
    /// assert_eq!(Resource::from_name(&name), Defined::ChannelList);
    /// ```
    #[must_use]
    pub fn from_name(name: &ResourceName) -> Self {
        if let Some(standard) = Defined::new(name.as_str()) {
            return Self::Defined(standard);
        }
        match Custom::new(name.as_str()) {
            Some(custom) => Self::Other(custom.into()),
            None => Self::Other(Other::Unrecognized(Unrecognized(name.clone()))),
        }
    }

    /// Returns the name as text, as it is written in JSON.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Defined(standard) => standard.as_str(),
            Self::Other(untyped) => untyped.as_str(),
        }
    }

    /// Returns whether the Resource is a List Resource, one whose name ends in `List` (M2-103
    /// §8.6).
    ///
    /// # Examples
    ///
    /// The rule reads the name, so it covers a manufacturer's Resources too:
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::{Custom, Resource};
    ///
    /// assert!(Resource::from(Custom::new("X-PatchList").unwrap()).is_list());
    /// assert!(!Resource::from(Custom::new("X-Patch").unwrap()).is_list());
    /// ```
    #[must_use]
    pub fn is_list(&self) -> bool {
        match self {
            Self::Defined(standard) => standard.is_list(),
            Self::Other(untyped) => names_a_list(untyped.as_str()),
        }
    }

    /// Returns whether a request for this Resource names one of its entries with a `resId`.
    ///
    /// # Examples
    ///
    /// A standard Resource has a fixed rule. For any other, the ResourceList entry says:
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::resource_list::ResIdUse;
    /// use tutti_midi_ci_pe::resource::{Custom, Defined, Resource};
    ///
    /// assert_eq!(Resource::from(Defined::State).res_id_use(), ResIdUse::Required);
    /// assert_eq!(Resource::from(Defined::LocalOn).res_id_use(), ResIdUse::Unused);
    /// let own = Resource::from(Custom::new("X-Patch").unwrap());
    /// assert_eq!(own.res_id_use(), ResIdUse::Declared);
    /// ```
    #[must_use]
    pub fn res_id_use(&self) -> ResIdUse {
        match self {
            Self::Defined(standard) if standard.requires_res_id() => ResIdUse::Required,
            Self::Defined(_) => ResIdUse::Unused,
            Self::Other(_) => ResIdUse::Declared,
        }
    }

    /// Returns what the Resource allows when its ResourceList entry says nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::{Custom, Other, Resource};
    ///
    /// let own = Resource::from(Custom::new("X-Patch").unwrap());
    /// assert_eq!(own.defaults(), Other::DEFAULTS);
    /// ```
    #[must_use]
    pub fn defaults(&self) -> Defaults {
        match self {
            Self::Defined(standard) => standard.defaults(),
            Self::Other(_) => Other::DEFAULTS,
        }
    }
}

/// The name of a standard Resource, as a header carries it.
impl From<Defined> for ResourceName {
    fn from(standard: Defined) -> Self {
        // Every standard name is a valid name; a test holds it.
        Self::new(standard.as_str())
            .unwrap_or_else(|| unreachable!("{standard} is a resource name"))
    }
}

/// The name of a Resource that is no standard one, as a header carries it.
impl From<&Other> for ResourceName {
    fn from(untyped: &Other) -> Self {
        match untyped {
            Other::Custom(custom) => custom.0.clone(),
            Other::Unrecognized(name) => name.0.clone(),
        }
    }
}

/// The Resource's name, as a header carries it.
impl From<&Resource> for ResourceName {
    fn from(resource: &Resource) -> Self {
        match resource {
            Resource::Other(untyped) => untyped.into(),
            Resource::Defined(standard) => (*standard).into(),
        }
    }
}

#[cfg(test)]
mod tests;
