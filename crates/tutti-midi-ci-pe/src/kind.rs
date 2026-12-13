//! The names of Resources: the standard ones, the manufacturer-specific ones,
//! and what each standard one declares by default.

use std::fmt;

use crate::header::ResourceName;
use tutti_midi_derive::TextEnum;

/// What a ResourceList entry declares for a Resource when it names nothing
/// (M2-103 §14.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResourceDefaults {
    /// Whether the Resource can be read with Get.
    pub can_get: bool,
    /// What Set does with the Resource.
    pub can_set: CanSet,
    /// Whether the Resource can be subscribed to.
    pub can_subscribe: bool,
    /// Whether the Resource, a List Resource, answers `offset` and `limit`.
    pub can_paginate: bool,
    /// Whether every inquiry names an entry of the Resource with `resId`.
    pub require_res_id: bool,
}

/// What Set Property Data may do to a Resource (M2-103 §14.2, Table 79).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum CanSet {
    /// `none`: the Resource is read only. The name is the value M2-103 section 14.2 (Table 79)
    /// gives the `canSet` property.
    #[text("none")]
    None,
    /// `full`: the whole Property Data can be set.
    #[text("full")]
    Full,
    /// `partial`: the whole Property Data or a part of it can be set.
    #[text("partial")]
    Partial,
}

/// The name of a manufacturer-specific Resource: `X-` and alphanumeric
/// characters, 36 in all (M2-103 §8.4, Table 13).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CustomResource(ResourceName);

impl CustomResource {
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
#[non_exhaustive]
pub enum StandardResource {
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

impl StandardResource {
    const fn row(self) -> Row {
        use StandardResource as R;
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

    /// Returns the name as a [`ResourceName`], as a header carries it.
    #[must_use]
    pub fn to_resource_name(self) -> ResourceName {
        // Every standard name is a valid name; a test holds it.
        ResourceName::new(self.as_str())
            .unwrap_or_else(|| unreachable!("{self} is a resource name"))
    }

    /// What a ResourceList entry says when it names nothing.
    #[must_use]
    pub const fn defaults(self) -> ResourceDefaults {
        let row = self.row();
        ResourceDefaults {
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
/// its ResourceList entry states its own flags.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct UnknownResource(ResourceName);

impl UnknownResource {
    /// The Resource `text` names, or `None` for an invalid name, a standard
    /// Resource's, and a manufacturer-specific one's (`X-`).
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        if StandardResource::new(text).is_some() || text.starts_with("X-") {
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
/// bytes ([`UntypedData`](crate::data::UntypedData)) and its entry states its own flags.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum UntypedResource {
    /// A manufacturer-specific Resource. Its entry gives a schema (M2-103
    /// §14.4).
    Custom(CustomResource),
    /// A Resource with a name that is neither a standard Resource's nor a manufacturer's own.
    Unknown(UnknownResource),
}

impl UntypedResource {
    /// Returns the name as text, as it is written in JSON.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Custom(custom) => custom.as_str(),
            Self::Unknown(name) => name.as_str(),
        }
    }

    /// Returns the name as a [`ResourceName`], as a header carries it.
    #[must_use]
    pub fn to_resource_name(&self) -> ResourceName {
        match self {
            Self::Custom(custom) => custom.0.clone(),
            Self::Unknown(name) => name.0.clone(),
        }
    }

    /// What a ResourceList entry says when it names nothing (M2-103 §14.3):
    /// the same for every Resource of this kind.
    pub const DEFAULTS: ResourceDefaults = ResourceDefaults {
        can_get: true,
        can_set: CanSet::None,
        can_subscribe: false,
        can_paginate: false,
        require_res_id: false,
    };
}

impl From<CustomResource> for UntypedResource {
    fn from(custom: CustomResource) -> Self {
        Self::Custom(custom)
    }
}

impl fmt::Display for UntypedResource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A Resource of Property Exchange: a standard one, which has a type, or one
/// this crate has no type for.
///
/// A standard Resource converts with `From`, and an API that takes a Resource
/// by value takes `impl Into<Resource>`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Resource {
    /// A Resource a specification defines and this crate types.
    Standard(StandardResource),
    /// A Resource this crate has no type for.
    Untyped(UntypedResource),
}

/// How an inquiry for a Resource names an entry of it (M2-103 §8.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResIdUse {
    /// Every inquiry carries a `resId`.
    Required,
    /// No inquiry carries a `resId`.
    Unused,
    /// The ResourceList entry says (`requireResId`).
    Declared,
}

impl fmt::Display for Resource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<StandardResource> for Resource {
    fn from(resource: StandardResource) -> Self {
        Self::Standard(resource)
    }
}

impl From<UntypedResource> for Resource {
    fn from(resource: UntypedResource) -> Self {
        Self::Untyped(resource)
    }
}

impl From<CustomResource> for Resource {
    fn from(resource: CustomResource) -> Self {
        Self::Untyped(resource.into())
    }
}

impl From<&Self> for Resource {
    fn from(resource: &Self) -> Self {
        resource.clone()
    }
}

impl PartialEq<StandardResource> for Resource {
    fn eq(&self, other: &StandardResource) -> bool {
        *self == Self::Standard(*other)
    }
}

impl Resource {
    /// The Resource a name on the wire stands for.
    #[must_use]
    pub fn from_name(name: &ResourceName) -> Self {
        if let Some(standard) = StandardResource::new(name.as_str()) {
            return Self::Standard(standard);
        }
        match CustomResource::new(name.as_str()) {
            Some(custom) => Self::Untyped(custom.into()),
            None => Self::Untyped(UntypedResource::Unknown(UnknownResource(name.clone()))),
        }
    }

    /// Returns the name as text, as it is written in JSON.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Standard(standard) => standard.as_str(),
            Self::Untyped(untyped) => untyped.as_str(),
        }
    }

    /// Returns the name as a [`ResourceName`], as a header carries it.
    #[must_use]
    pub fn to_resource_name(&self) -> ResourceName {
        match self {
            Self::Untyped(untyped) => untyped.to_resource_name(),
            Self::Standard(standard) => standard.to_resource_name(),
        }
    }

    /// Whether the Resource is a List Resource: a name that ends `List`
    /// (M2-103 §8.6).
    #[must_use]
    pub fn is_list(&self) -> bool {
        match self {
            Self::Standard(standard) => standard.is_list(),
            Self::Untyped(untyped) => names_a_list(untyped.as_str()),
        }
    }

    /// How an inquiry for the Resource names an entry: the standard Resource's
    /// own rule, and the entry's for any other.
    #[must_use]
    pub fn res_id_use(&self) -> ResIdUse {
        match self {
            Self::Standard(standard) if standard.requires_res_id() => ResIdUse::Required,
            Self::Standard(_) => ResIdUse::Unused,
            Self::Untyped(_) => ResIdUse::Declared,
        }
    }

    /// What a ResourceList entry says when it names nothing.
    #[must_use]
    pub fn defaults(&self) -> ResourceDefaults {
        match self {
            Self::Standard(standard) => standard.defaults(),
            Self::Untyped(_) => UntypedResource::DEFAULTS,
        }
    }
}

#[cfg(test)]
mod tests;
