//! The Resources of Property Exchange (M2-103 §8): their names, and the Property Data of each, one
//! module for each family, with the JSON each reads and writes.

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

/// The name of a manufacturer-specific Resource: `X-` and alphanumeric
/// characters, 36 in all (M2-103 §8.4, Table 13).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Custom(ResourceName);

impl Custom {
    /// The Resource `text` names, or `None` unless it is a valid name that
    /// starts `X-`.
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

/// A Resource defined by an AMEI/MMA specification that this crate has a type for: the Resources
/// of M2-103 and its companions. Its ResourceList entry does not state `canGet`, `canSet`,
/// `requireResId`, `canPaginate` or `schema`: the defaults of the Resource are always used
/// (M2-103 section 14.3).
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

    /// Whether the Resource is a List Resource: a name that ends `List`
    /// (M2-103 §8.6).
    #[must_use]
    pub fn is_list(self) -> bool {
        names_a_list(self.as_str())
    }

    /// How an inquiry for the Resource names an entry. `ProgramList`,
    /// `ChCtrlList`, `CtrlMapList`, JSONSchema and `State` each have a set of
    /// entries and so need a `resId`; the others have none.
    #[must_use]
    pub const fn requires_res_id(self) -> bool {
        self.row().requires_res_id
    }

    /// What a ResourceList entry says when it names nothing.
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

/// A Resource name that is neither one of the standard Resources this crate knows nor a
/// manufacturer's own (`X-`) name. A specification this crate does not cover may define it, so
/// its ResourceList entry states its own flags (M2-103 §8.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Unrecognized(ResourceName);

impl Unrecognized {
    /// The Resource `text` names, or `None` for an invalid name, a standard
    /// Resource's, and a manufacturer-specific one's (`X-`).
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        if Defined::new(text).is_some() || text.starts_with("X-") {
            return None;
        }
        ResourceName::new(text).map(Self)
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// A Resource this crate has no Rust type for: a manufacturer's own (`X-` and a name, M2-103
/// section 8.4), or one that another specification defines. Its Property Data is kept as JSON or
/// bytes ([`OtherData`](crate::property::OtherData)) and its entry states its own flags.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Other {
    /// A manufacturer-specific Resource. Its entry gives a schema (M2-103
    /// §14.4).
    Custom(Custom),
    /// A Resource with a name that is neither a standard Resource's nor a manufacturer's own.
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

    /// What a ResourceList entry says when it names nothing (M2-103 §14.3):
    /// the same for every Resource of this kind.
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

/// A Resource of Property Exchange: a standard one, which has a type, or one
/// this crate has no type for (M2-103 §8).
///
/// A standard Resource converts with `From`, and an API that takes a Resource
/// by value takes `impl Into<Resource>`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Resource {
    /// A Resource a specification defines and this crate types.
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
    /// The Resource a name on the wire stands for.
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

    /// Whether the Resource is a List Resource: a name that ends `List`
    /// (M2-103 §8.6).
    #[must_use]
    pub fn is_list(&self) -> bool {
        match self {
            Self::Defined(standard) => standard.is_list(),
            Self::Other(untyped) => names_a_list(untyped.as_str()),
        }
    }

    /// How an inquiry for the Resource names an entry: the standard Resource's
    /// own rule, and the entry's for any other.
    #[must_use]
    pub fn res_id_use(&self) -> ResIdUse {
        match self {
            Self::Defined(standard) if standard.requires_res_id() => ResIdUse::Required,
            Self::Defined(_) => ResIdUse::Unused,
            Self::Other(_) => ResIdUse::Declared,
        }
    }

    /// What a ResourceList entry says when it names nothing.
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
