//! The requests an Initiator can make: read a Resource, change it, or ask to hear of changes.
//!
//! The Initiator is the device that asks, and a Resource is one named thing that can be read or
//! set. You build a [`Get`] or a [`Set`] for a [`Target`], then give it to an
//! [`Initiator`](crate::Initiator). A Subscription (hearing of changes) starts from a [`Get`] too
//! (M2-103 §7.2, §8.5, §8.6.2, §10, §11).
//!
//! # Examples
//!
//! A request to read one switch, and a request to turn it off:
//!
//! ```
//! use tutti_midi_ci_pe::inquiry::{Get, Set, Target};
//! use tutti_midi_ci_pe::property::Data;
//! use tutti_midi_ci_pe::resource::Defined;
//!
//! let target = Target::try_from(Defined::LocalOn).unwrap();
//! let read = Get::new(target.clone());
//! let write = Set::full(target, Data::LocalOn(false)).unwrap();
//! assert_eq!(read.target(), write.target());
//! ```

use crate::resource;
use crate::resource::resource_list;
use alloc::borrow::Cow;
use alloc::borrow::ToOwned;
use alloc::string::String;

use crate::chunk::FlowControl;
use crate::encoding::BodyLimit;
use crate::encoding::Mutual;
use crate::property::{self, NonJson};

use crate::header;
use crate::header::Change;
use crate::header::PartialUpdate;
use crate::header::{MediaType, ResourceId};
use crate::resource::Defined;
use crate::resource::links::{self, LinkRole};
use crate::resource::resource_list::CanSet;
use crate::resource::resource_list::ResIdUse;

/// A request that the rules of Property Exchange do not allow (M2-103 §8).
///
/// A `resId` is the id that picks one entry of a Resource that has several.
/// The `ResourceList` is the device's list of its Resources and what each allows.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum RefusedError {
    /// The request names no `resId`, and the Resource or its `ResourceList` entry requires one
    /// (M2-103 §8.5).
    #[error("{0} needs a resId")]
    ResIdRequired(resource::Resource),
    /// The request names a `resId`, and the Resource takes none.
    #[error("{0} takes no resId")]
    ResIdUnused(resource::Resource),
    /// A page was asked of a Resource that is not a List Resource (M2-103 §8.6).
    #[error("{0} is not a List Resource, which pagination is for")]
    NotPaginable(resource::Resource),
    /// The data of a Set belongs to another Resource.
    #[error("the data is of {data} and the Set is for {target}")]
    WrongResource {
        /// The Resource of the data.
        data: resource::Resource,
        /// The Resource the Set is for.
        target: resource::Resource,
    },
    /// The `ResourceList` has no entry for the Resource.
    #[error("{0} is not in the ResourceList")]
    NotListed(resource::Resource),
    /// The Resource cannot be read.
    #[error("{0} cannot be got")]
    CannotGet(resource::Resource),
    /// The Resource cannot be changed, or cannot be changed in part.
    #[error("{resource} cannot be set {}", in_scope(*.scope))]
    CannotSet {
        /// The Resource.
        resource: resource::Resource,
        /// Whether the whole data or a part of it was to be set.
        scope: Change,
    },
    /// The Resource cannot be subscribed to.
    #[error("{0} cannot be subscribed to")]
    CannotSubscribe(resource::Resource),
    /// The Resource cannot be read in pages.
    #[error("{0} does not paginate")]
    CannotPaginate(resource::Resource),
    /// The Resource's entry does not list the encoding (how the data is written as MIDI bytes).
    #[error("{resource} does not take {}", encoding.as_str())]
    EncodingNotDeclared {
        /// The Resource.
        resource: resource::Resource,
        /// The encoding.
        encoding: Mutual,
    },
    /// The Resource does not offer Flow Control (an acknowledgement of each piece) on a Get.
    #[error("{0} does not use Flow Control on Get")]
    FlowControlNotDeclared(resource::Resource),
    /// The Resource's entry does not list the media type (data format) of the data.
    #[error("{resource} does not take {media_type}")]
    MediaTypeNotDeclared {
        /// The Resource.
        resource: resource::Resource,
        /// The media type.
        media_type: MediaType,
    },
}

fn in_scope(scope: Change) -> &'static str {
    match scope {
        Change::Full(()) => "in full",
        Change::Partial(()) => "in part",
    }
}

/// What a request is about: a Resource, and one of its entries if it has several (M2-103 §8.5).
///
/// A Resource with entries is always named with one, by its `resId`. A Resource without entries
/// takes none.
///
/// # Examples
///
/// `LocalOn` is a single switch, and `ProgramList` has several lists:
///
/// ```
/// use tutti_midi_ci_pe::header::ResourceId;
/// use tutti_midi_ci_pe::inquiry::Target;
/// use tutti_midi_ci_pe::resource::Defined;
///
/// assert!(Target::try_from(Defined::LocalOn).is_ok());
/// assert!(Target::try_from(Defined::ProgramList).is_err());
///
/// let bank = ResourceId::new("bank1").unwrap();
/// assert!(Target::entry(Defined::ProgramList, bank).is_ok());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    resource: resource::Resource,
    res_id: Option<ResourceId>,
}

impl TryFrom<resource::Resource> for Target {
    type Error = RefusedError;

    /// Creates the target of a Resource as a whole.
    ///
    /// # Errors
    ///
    /// Returns [`RefusedError::ResIdRequired`] if the Resource has entries.
    fn try_from(resource: resource::Resource) -> Result<Self, RefusedError> {
        if resource.res_id_use() == ResIdUse::Required {
            return Err(RefusedError::ResIdRequired(resource));
        }
        Ok(Self {
            resource,
            res_id: None,
        })
    }
}

impl TryFrom<Defined> for Target {
    type Error = RefusedError;

    /// Creates the target of a Resource as a whole.
    ///
    /// # Errors
    ///
    /// Returns [`RefusedError::ResIdRequired`] if the Resource has entries.
    fn try_from(resource: Defined) -> Result<Self, RefusedError> {
        Self::try_from(resource::Resource::from(resource))
    }
}

impl Target {
    /// The State list, a Resource with no entry.
    pub(super) fn state_list() -> Self {
        Self {
            resource: Defined::StateList.into(),
            res_id: None,
        }
    }

    /// Creates the target of the entry `res_id` of a Resource.
    ///
    /// A Resource with no Rust type may or may not have entries, so both this and `try_from` accept
    /// it.
    ///
    /// # Errors
    ///
    /// Returns [`RefusedError::ResIdUnused`] if the Resource has no entries.
    ///
    /// # Examples
    ///
    /// A single switch has no entries to name:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::ResourceId;
    /// use tutti_midi_ci_pe::inquiry::{RefusedError, Target};
    /// use tutti_midi_ci_pe::resource::{Defined, Resource};
    ///
    /// let id = ResourceId::new("one").unwrap();
    /// let refused = Target::entry(Defined::LocalOn, id);
    /// let local_on = Resource::from(Defined::LocalOn);
    /// assert_eq!(refused, Err(RefusedError::ResIdUnused(local_on)));
    /// ```
    pub fn entry(
        resource: impl Into<resource::Resource>,
        res_id: ResourceId,
    ) -> Result<Self, RefusedError> {
        let resource = resource.into();
        if resource.res_id_use() == ResIdUse::Unused {
            return Err(RefusedError::ResIdUnused(resource));
        }
        Ok(Self {
            resource,
            res_id: Some(res_id),
        })
    }

    /// Returns the Resource.
    #[must_use]
    pub fn resource(&self) -> &resource::Resource {
        &self.resource
    }

    /// Returns the id of the entry, or `None` for the Resource as a whole.
    #[must_use]
    pub fn res_id(&self) -> Option<&ResourceId> {
        self.res_id.as_ref()
    }

    /// Whether the target follows what the ResourceList entry says of `resId`.
    fn agrees_with(&self, entry: &resource_list::Entry) -> Result<(), RefusedError> {
        match (entry.require_res_id(), self.res_id.is_some()) {
            (true, false) => Err(RefusedError::ResIdRequired(self.resource.clone())),
            (false, true) => Err(RefusedError::ResIdUnused(self.resource.clone())),
            _ => Ok(()),
        }
    }
}

/// A request to read a Resource, or to start a Subscription to it (M2-103 §7.2, §11.1).
///
/// The two requests have the same header, so one type serves both.
///
/// # Examples
///
/// A plain read asks for the whole data as ASCII text, with no extras:
///
/// ```
/// use tutti_midi_ci_pe::chunk::FlowControl;
/// use tutti_midi_ci_pe::encoding::Mutual;
/// use tutti_midi_ci_pe::inquiry::{Get, Target};
/// use tutti_midi_ci_pe::resource::Defined;
///
/// let get = Get::new(Target::try_from(Defined::DeviceInfo).unwrap());
/// assert_eq!(get.encoding(), Mutual::Ascii);
/// assert_eq!(get.flow_control(), FlowControl::Off);
/// assert_eq!(get.page(), None);
/// assert_eq!(get.body_limit(), None);
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Get {
    target: Target,
    page: Option<header::Page>,
    encoding: Mutual,
    flow: FlowControl,
    limit: Option<BodyLimit>,
}

impl Get {
    /// Creates a read of the whole data of `target`, as ASCII, with no Flow Control.
    ///
    /// See [`Get`] for an example.
    #[must_use]
    pub fn new(target: Target) -> Self {
        Self {
            target,
            page: None,
            encoding: Mutual::Ascii,
            flow: FlowControl::Off,
            limit: None,
        }
    }

    /// Gives up on the Get if the data of the reply grows past `limit` bytes.
    ///
    /// The Responder (the device that answers) is told to stop.
    ///
    /// # Examples
    ///
    /// Accepting at most 64 KiB:
    ///
    /// ```
    /// use tutti_midi_ci_pe::encoding::BodyLimit;
    /// use tutti_midi_ci_pe::inquiry::{Get, Target};
    /// use tutti_midi_ci_pe::resource::Defined;
    ///
    /// let target = Target::try_from(Defined::DeviceInfo).unwrap();
    /// let limit = BodyLimit::new(1 << 16).unwrap();
    /// let get = Get::new(target).with_body_limit(limit);
    /// assert_eq!(get.body_limit(), Some(limit));
    /// ```
    #[must_use]
    pub fn with_body_limit(mut self, limit: BodyLimit) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Returns the largest reply accepted, if a limit was set.
    #[must_use]
    pub fn body_limit(&self) -> Option<BodyLimit> {
        self.limit
    }

    /// Asks for one page of a List Resource, as `offset` and `limit` (M2-103 §8.6.2).
    ///
    /// [`check_get`](Self::check_get) refuses a page of a Resource that is not a List Resource.
    ///
    /// # Examples
    ///
    /// The first 20 sounds of a bank:
    ///
    /// ```
    /// use core::num::NonZeroU32;
    /// use tutti_midi_ci_pe::header::{Page, ResourceId};
    /// use tutti_midi_ci_pe::inquiry::{Get, Target};
    /// use tutti_midi_ci_pe::resource::Defined;
    ///
    /// let bank = ResourceId::new("bank1").unwrap();
    /// let target = Target::entry(Defined::ProgramList, bank).unwrap();
    /// let page = Page { offset: 0, limit: NonZeroU32::new(20).unwrap() };
    /// assert_eq!(Get::new(target).with_page(page).page(), Some(page));
    /// ```
    #[must_use]
    pub fn with_page(mut self, page: header::Page) -> Self {
        self.page = Some(page);
        self
    }

    /// Asks for the reply in `encoding`, the way the data is written as MIDI bytes.
    ///
    /// # Examples
    ///
    /// Asking for a compressed reply:
    ///
    /// ```
    /// use tutti_midi_ci_pe::encoding::Mutual;
    /// use tutti_midi_ci_pe::inquiry::{Get, Target};
    /// use tutti_midi_ci_pe::resource::Defined;
    ///
    /// let target = Target::try_from(Defined::ResourceList).unwrap();
    /// let get = Get::new(target).with_mutual_encoding(Mutual::ZlibMcoded7);
    /// assert_eq!(get.encoding(), Mutual::ZlibMcoded7);
    /// ```
    #[must_use]
    pub fn with_mutual_encoding(mut self, encoding: Mutual) -> Self {
        self.encoding = encoding;
        self
    }

    /// Asks for Flow Control: an acknowledgement of each piece of the reply.
    ///
    /// [`check_get`](Self::check_get) refuses it unless the Resource offers it.
    ///
    /// # Examples
    ///
    /// The entry of `DeviceInfo` offers none unless it says so:
    ///
    /// ```
    /// use tutti_midi_ci_pe::chunk::FlowControl;
    /// use tutti_midi_ci_pe::inquiry::{Get, Target};
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    ///
    /// let target = Target::try_from(Defined::DeviceInfo).unwrap();
    /// let get = Get::new(target).with_flow_control(FlowControl::On);
    ///
    /// let entry = Entry::standard(Defined::DeviceInfo).build().unwrap();
    /// assert!(get.check_get(&entry).is_err());
    ///
    /// let entry = Entry::standard(Defined::DeviceInfo).fc_on_get(true).build().unwrap();
    /// assert!(get.check_get(&entry).is_ok());
    /// ```
    #[must_use]
    pub fn with_flow_control(mut self, flow: FlowControl) -> Self {
        self.flow = flow;
        self
    }

    /// Returns the Resource and entry to read.
    #[must_use]
    pub fn target(&self) -> &Target {
        &self.target
    }

    /// Returns the page asked for, if any.
    #[must_use]
    pub fn page(&self) -> Option<header::Page> {
        self.page
    }

    /// Returns the encoding asked for.
    #[must_use]
    pub fn encoding(&self) -> Mutual {
        self.encoding
    }

    /// Returns whether Flow Control is asked for.
    #[must_use]
    pub fn flow_control(&self) -> FlowControl {
        self.flow
    }

    /// Checks this read against the Resource's `ResourceList` entry.
    ///
    /// # Errors
    ///
    /// Returns the [`RefusedError`] that says what the entry does not allow.
    ///
    /// # Examples
    ///
    /// A page of a Resource that is not a list:
    ///
    /// ```
    /// use core::num::NonZeroU32;
    /// use tutti_midi_ci_pe::header::Page;
    /// use tutti_midi_ci_pe::inquiry::{Get, RefusedError, Target};
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    ///
    /// let entry = Entry::standard(Defined::DeviceInfo).build().unwrap();
    /// let get = Get::new(Target::try_from(Defined::DeviceInfo).unwrap());
    /// assert_eq!(get.check_get(&entry), Ok(()));
    ///
    /// let page = Page { offset: 0, limit: NonZeroU32::new(5).unwrap() };
    /// let refused = get.with_page(page).check_get(&entry);
    /// assert!(matches!(refused, Err(RefusedError::NotPaginable(_))));
    /// ```
    pub fn check_get(&self, entry: &resource_list::Entry) -> Result<(), RefusedError> {
        let name = || self.target.resource.clone();
        if !entry.can_get() {
            return Err(RefusedError::CannotGet(name()));
        }
        self.check_header(entry)
    }

    /// Checks the start of a Subscription against the Resource's `ResourceList` entry.
    ///
    /// # Errors
    ///
    /// Returns the [`RefusedError`] that says what the entry does not allow.
    ///
    /// # Examples
    ///
    /// A Resource can be subscribed to only if its entry says so:
    ///
    /// ```
    /// use tutti_midi_ci_pe::inquiry::{Get, Target};
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    ///
    /// let get = Get::new(Target::try_from(Defined::LocalOn).unwrap());
    ///
    /// let entry = Entry::standard(Defined::LocalOn).build().unwrap();
    /// assert!(get.check_subscribe(&entry).is_err());
    ///
    /// let entry = Entry::standard(Defined::LocalOn).can_subscribe(true).build().unwrap();
    /// assert!(get.check_subscribe(&entry).is_ok());
    /// ```
    pub fn check_subscribe(&self, entry: &resource_list::Entry) -> Result<(), RefusedError> {
        if !entry.can_subscribe() {
            return Err(RefusedError::CannotSubscribe(self.target.resource.clone()));
        }
        self.check_header(entry)
    }

    /// Refuses a page of a Resource that is no List Resource, which needs no
    /// entry of the ResourceList (M2-103 §8.6.2).
    pub(super) fn check_page_target(&self) -> Result<(), RefusedError> {
        if self.page.is_some() && !self.target.resource.is_list() {
            return Err(RefusedError::NotPaginable(self.target.resource.clone()));
        }
        Ok(())
    }

    fn check_header(&self, entry: &resource_list::Entry) -> Result<(), RefusedError> {
        let name = || self.target.resource.clone();
        self.target.agrees_with(entry)?;
        self.check_page_target()?;
        if self.page.is_some() && !entry.can_paginate() {
            return Err(RefusedError::CannotPaginate(name()));
        }
        if !entry.encodings().contains(&self.encoding) {
            return Err(RefusedError::EncodingNotDeclared {
                resource: name(),
                encoding: self.encoding,
            });
        }
        if self.flow == FlowControl::On && !entry.fc_on_get() {
            return Err(RefusedError::FlowControlNotDeclared(name()));
        }
        Ok(())
    }
}

/// What a Set sends: all of the data, or only some changes to it (M2-103 §10).
#[derive(Clone, Debug, PartialEq)]
pub enum SetBody {
    /// The whole data, in the form a Get returns it.
    Full(property::Data),
    /// Changes only (a Partial Set, `setPartial`): each a JSON Pointer (a path into the data) and a
    /// new value.
    Partial(PartialUpdate),
}

/// A request to change a Resource (M2-103 §10).
///
/// Use [`full`](Self::full) to replace all of its data, or [`partial`](Self::partial) to change
/// parts.
///
/// # Examples
///
/// Choosing which Mode the device is in:
///
/// ```
/// use tutti_midi_ci_pe::inquiry::{Set, SetBody, Target};
/// use tutti_midi_ci_pe::property::Data;
/// use tutti_midi_ci_pe::resource::{Defined, mode_list::ModeId};
///
/// let target = Target::try_from(Defined::CurrentMode).unwrap();
/// let mode = ModeId::new("multi").unwrap();
/// let set = Set::full(target, Data::CurrentMode(mode.clone())).unwrap();
/// assert_eq!(set.body(), &SetBody::Full(Data::CurrentMode(mode)));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    target: Target,
    body: SetBody,
    encoding: Mutual,
}

impl TryFrom<&links::Link> for Set {
    type Error = ActionError;

    /// Creates the Set that a `simpleAction` Link asks for (M2-103 §13.1.1).
    ///
    /// A Link in a device's data points at another Resource. A `simpleAction` Link is a button:
    /// pressing it sets that Resource to the Link's `propData`.
    ///
    /// # Errors
    ///
    /// Returns [`ActionError`] if the Link is not a `simpleAction`, if its `propData` does not fit
    /// the Resource, or if its `resId` does not fit.
    ///
    /// # Examples
    ///
    /// A button that turns local control off:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Json;
    /// use tutti_midi_ci_pe::inquiry::{Set, SetBody};
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::links::{Link, LinkRole, SimpleAction};
    ///
    /// let mut link = Link::new(Defined::LocalOn);
    /// assert!(Set::try_from(&link).is_err()); // no role yet
    ///
    /// link.role = Some(LinkRole::SimpleAction(SimpleAction {
    ///     prop_data: Json::Bool(false),
    ///     confirmation: None,
    /// }));
    /// let set = Set::try_from(&link).unwrap();
    /// assert_eq!(set.body(), &SetBody::Full(Data::LocalOn(false)));
    /// ```
    fn try_from(link: &links::Link) -> Result<Self, ActionError> {
        let Some(LinkRole::SimpleAction(action)) = &link.role else {
            return Err(ActionError::NotThatAction("simpleAction"));
        };
        let data = property::Data::decode(&link.resource, &action.prop_data)?;
        Ok(Self::full(
            link_target(&link.resource, link.res_id.as_ref())?,
            data,
        )?)
    }
}

impl Set {
    /// Creates a Set that replaces all the data of `target`, sent as ASCII.
    ///
    /// # Errors
    ///
    /// Returns [`RefusedError::WrongResource`] if `data` belongs to another Resource.
    ///
    /// # Examples
    ///
    /// A switch value cannot be sent to another switch:
    ///
    /// ```
    /// use tutti_midi_ci_pe::inquiry::{RefusedError, Set, Target};
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::resource::Defined;
    ///
    /// let sync = Target::try_from(Defined::ExternalSync).unwrap();
    /// let refused = Set::full(sync, Data::LocalOn(true));
    /// assert!(matches!(refused, Err(RefusedError::WrongResource { .. })));
    /// ```
    pub fn full(target: Target, data: property::Data) -> Result<Self, RefusedError> {
        if data.resource() != *target.resource() {
            return Err(RefusedError::WrongResource {
                data: data.resource(),
                target: target.resource().clone(),
            });
        }
        Ok(Self {
            target,
            body: SetBody::Full(data),
            encoding: Mutual::Ascii,
        })
    }

    /// Creates a Set that changes parts of the data of `target`, sent as ASCII.
    ///
    /// # Examples
    ///
    /// Renaming inside the data of a manufacturer's own Resource:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::{JsonPointer, PartialUpdate, PartialValue};
    /// use tutti_midi_ci_pe::inquiry::{Set, SetBody, Target};
    /// use tutti_midi_ci_pe::resource::{Custom, Resource};
    ///
    /// let pads = Resource::from(Custom::new("X-Pads").unwrap());
    /// let target = Target::try_from(pads).unwrap();
    /// let name = JsonPointer::new("/name").unwrap();
    /// let update = PartialUpdate::new().with(name, PartialValue::String("Kick".into()));
    ///
    /// let set = Set::partial(target, update.clone());
    /// assert_eq!(set.body(), &SetBody::Partial(update));
    /// ```
    #[must_use]
    pub fn partial(target: Target, update: PartialUpdate) -> Self {
        Self {
            target,
            body: SetBody::Partial(update),
            encoding: Mutual::Ascii,
        }
    }

    /// Sends the data in `encoding`, the way it is written as MIDI bytes.
    ///
    /// # Examples
    ///
    /// Sending a binary state, which needs the Mcoded7 encoding:
    ///
    /// ```
    /// use tutti_midi_ci_pe::encoding::Mutual;
    /// use tutti_midi_ci_pe::header::ResourceId;
    /// use tutti_midi_ci_pe::inquiry::{Set, Target};
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::resource::{Defined, state::Body};
    ///
    /// let id = ResourceId::new("fullState").unwrap();
    /// let target = Target::entry(Defined::State, id).unwrap();
    /// let data = Data::State(Body::octet_stream(vec![0xF0]));
    /// let set = Set::full(target, data).unwrap().with_mutual_encoding(Mutual::Mcoded7);
    /// assert_eq!(set.encoding(), Mutual::Mcoded7);
    /// ```
    #[must_use]
    pub fn with_mutual_encoding(mut self, encoding: Mutual) -> Self {
        self.encoding = encoding;
        self
    }

    /// Returns the Resource and entry to change.
    #[must_use]
    pub fn target(&self) -> &Target {
        &self.target
    }

    /// Returns what the Set sends.
    #[must_use]
    pub fn body(&self) -> &SetBody {
        &self.body
    }

    /// Returns the encoding the data is sent in.
    #[must_use]
    pub fn encoding(&self) -> Mutual {
        self.encoding
    }

    /// Checks this Set against the Resource's `ResourceList` entry.
    ///
    /// An entry that allows setting in part also allows setting the whole (M2-103 §14.2).
    ///
    /// # Errors
    ///
    /// Returns the [`RefusedError`] that says what the entry does not allow.
    ///
    /// # Examples
    ///
    /// `DeviceInfo` is read only:
    ///
    /// ```
    /// use tutti_midi_ci_pe::inquiry::{RefusedError, Set, Target};
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    ///
    /// let target = Target::try_from(Defined::LocalOn).unwrap();
    /// let set = Set::full(target, Data::LocalOn(true)).unwrap();
    /// let entry = Entry::standard(Defined::LocalOn).build().unwrap();
    /// assert_eq!(set.check(&entry), Ok(()));
    ///
    /// let read_only = Entry::standard(Defined::DeviceInfo).build().unwrap();
    /// assert!(matches!(set.check(&read_only), Err(RefusedError::CannotSet { .. })));
    /// ```
    pub fn check(&self, entry: &resource_list::Entry) -> Result<(), RefusedError> {
        let (scope, media_type) = match &self.body {
            SetBody::Full(data) => (
                Change::Full(()),
                data.to_json().err().map(NonJson::media_type),
            ),
            SetBody::Partial(_) => (Change::Partial(()), None),
        };
        SetHeader {
            target: &self.target,
            scope,
            encoding: self.encoding,
            media_type,
        }
        .check(entry)
    }

    /// Creates the Set that a `selectorAction` Link asks for, once the user has chosen (M2-103
    /// §13.1.2).
    ///
    /// The Link offers the entries of a List Resource as choices. `chosen` is the entry picked.
    /// The value of its `selectedProperty` becomes the data of the Resource to set.
    ///
    /// # Errors
    ///
    /// Returns [`ActionError`] if the Link is not a `selectorAction`, if `chosen` lacks the
    /// property, or if the value or `resId` does not fit the Resource to set.
    ///
    /// # Examples
    ///
    /// Picking a Mode from the Mode list sets `CurrentMode` to its `modeId`:
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::{Json, Object, PropertyName};
    /// use tutti_midi_ci_pe::inquiry::{ActionError, Set};
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::links::{Link, LinkRole, SelectorAction};
    ///
    /// let mut link = Link::new(Defined::ModeList);
    /// link.role = Some(LinkRole::SelectorAction(SelectorAction {
    ///     action_resource: Defined::CurrentMode.into(),
    ///     action_res_id: None,
    ///     selected_property: PropertyName::new("modeId").unwrap(),
    /// }));
    ///
    /// let mut chosen = Object::new();
    /// let missing = Set::from_selection(&link, &chosen);
    /// assert!(matches!(missing, Err(ActionError::NoSelectedProperty(_))));
    ///
    /// chosen.insert("modeId", Json::from("multi"));
    /// let set = Set::from_selection(&link, &chosen).unwrap();
    /// assert!(*set.target().resource() == Defined::CurrentMode);
    /// ```
    pub fn from_selection(
        link: &links::Link,
        chosen: &header::Object,
    ) -> Result<Self, ActionError> {
        let Some(LinkRole::SelectorAction(action)) = &link.role else {
            return Err(ActionError::NotThatAction("selectorAction"));
        };
        let value = action.selection(chosen).ok_or_else(|| {
            ActionError::NoSelectedProperty(action.selected_property.as_str().to_owned())
        })?;
        let data = property::Data::decode(&action.action_resource, value)?;
        let target = link_target(&action.action_resource, action.action_res_id.as_ref())?;
        Ok(Self::full(target, data)?)
    }
}

/// What a Set says of itself before its body is read: the Resource, whether it
/// replaces the whole Property Data, the encoding and the media type of the data
/// (JSON when none). A Responder that has only this checks with it what
/// [`Set::check`] checks of a Set it holds.
pub(super) struct SetHeader<'a> {
    pub(super) target: &'a Target,
    pub(super) scope: Change,
    pub(super) encoding: Mutual,
    pub(super) media_type: Option<&'a MediaType>,
}

impl SetHeader<'_> {
    /// Checks the Set against the entry of the ResourceList.
    pub(super) fn check(&self, entry: &resource_list::Entry) -> Result<(), RefusedError> {
        let name = || self.target.resource().clone();
        // `partial` includes `full` (M2-103 §14.2).
        let allowed = matches!(
            (entry.can_set(), self.scope),
            (CanSet::Partial, _) | (CanSet::Full, Change::Full(()))
        );
        if !allowed {
            return Err(RefusedError::CannotSet {
                resource: name(),
                scope: self.scope,
            });
        }
        self.target.agrees_with(entry)?;
        if !entry.encodings().contains(&self.encoding) {
            return Err(RefusedError::EncodingNotDeclared {
                resource: name(),
                encoding: self.encoding,
            });
        }
        let media_type = self.media_type.unwrap_or(&MediaType::JSON);
        if !entry.media_types().iter().any(|t| t.same_type(media_type)) {
            return Err(RefusedError::MediaTypeNotDeclared {
                resource: name(),
                media_type: media_type.clone(),
            });
        }
        Ok(())
    }
}

/// The entry that judges an inquiry for `resource`: `kept`, the one a ResourceList
/// gives for it, or ResourceList's own, which no list holds.
///
/// # Errors
///
/// [`RefusedError::NotListed`] when `kept` is none for another Resource.
pub(super) fn judging_entry<'a>(
    kept: Option<&'a resource_list::Entry>,
    resource: &resource::Resource,
) -> Result<Cow<'a, resource_list::Entry>, RefusedError> {
    if *resource == Defined::ResourceList {
        return Ok(Cow::Owned(resource_list::Entry::resource_list()));
    }
    kept.map(Cow::Borrowed)
        .ok_or_else(|| RefusedError::NotListed(resource.clone()))
}

pub(super) fn link_target(
    resource: &resource::Resource,
    res_id: Option<&ResourceId>,
) -> Result<Target, RefusedError> {
    match res_id {
        Some(id) => Target::entry(resource.clone(), id.clone()),
        None => Target::try_from(resource.clone()),
    }
}

/// Why the button or choice of a Link could not be made into a Set (M2-103 §13).
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ActionError {
    /// The Link does not have the role named here.
    #[error("the Link is not a {0} Link")]
    NotThatAction(&'static str),
    /// The chosen entry lacks the property that `selectedProperty` names.
    #[error("the chosen entry has no {0}")]
    NoSelectedProperty(String),
    /// The value does not fit the Resource to set.
    #[error(transparent)]
    Data(#[from] property::Error),
    /// The Set breaks a rule of the Resource.
    #[error(transparent)]
    Refused(#[from] RefusedError),
}

#[cfg(test)]
mod tests;
