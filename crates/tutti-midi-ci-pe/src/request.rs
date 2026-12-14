//! The inquiries of a Resource as types that refuse what the spec forbids:
//! Get, Set and Start Subscription for one Resource, with the entry of it, its
//! page and its encoding (M2-103 §7.2, §8.5, §8.6.2, §10, §11).

use std::borrow::Cow;

use crate::chunk::FlowControl;
use crate::data::{self, Binary};
use crate::encoding::BodyLimit;
use crate::encoding::Mutual;
use crate::fields;
use crate::header;
use crate::header::Change;
use crate::header::PartialUpdate;
use crate::header::{MediaType, ResourceId};
use crate::kind::{self, CanSet, ResIdUse, StandardResource};
use crate::resource::links::{self, LinkRole};
use crate::resource::resource_list::ResourceEntry;

/// An inquiry that the rules of Property Exchange refuse.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RequestRefusedError {
    /// The Resource has entries, or its ResourceList entry says `requireResId`,
    /// and an inquiry for it names none with `resId` (M2-103 §8.5).
    #[error("{0} needs a resId")]
    ResIdRequired(kind::Resource),
    /// The Resource has no entries, or its ResourceList entry says `requireResId`
    /// is false, so an inquiry for it carries no `resId`.
    #[error("{0} takes no resId")]
    ResIdUnused(kind::Resource),
    /// Only a List Resource is paginated (M2-103 §8.6).
    #[error("{0} is not a List Resource, which pagination is for")]
    NotPaginable(kind::Resource),
    /// The Property Data of a Set belongs to another Resource.
    #[error("the data is of {data} and the Set is for {target}")]
    WrongResource {
        /// The Resource of the data.
        data: kind::Resource,
        /// The Resource the Set is for.
        target: kind::Resource,
    },
    /// The ResourceList has no entry for the Resource.
    #[error("{0} is not in the ResourceList")]
    NotListed(kind::Resource),
    /// The entry of the ResourceList does not let the Resource be got.
    #[error("{0} cannot be got")]
    CannotGet(kind::Resource),
    /// The entry does not let the Resource be set, or set in part.
    #[error("{resource} cannot be set {}", in_scope(*.scope))]
    CannotSet {
        /// The Resource.
        resource: kind::Resource,
        /// What was asked: the whole Property Data or a part of it.
        scope: Change,
    },
    /// The entry does not let the Resource be subscribed to.
    #[error("{0} cannot be subscribed to")]
    CannotSubscribe(kind::Resource),
    /// The entry does not declare pagination.
    #[error("{0} does not paginate")]
    CannotPaginate(kind::Resource),
    /// The entry does not declare the encoding.
    #[error("{resource} does not take {}", encoding.as_str())]
    EncodingNotDeclared {
        /// The Resource.
        resource: kind::Resource,
        /// The encoding.
        encoding: Mutual,
    },
    /// The entry does not declare Flow Control for Get.
    #[error("{0} does not use Flow Control on Get")]
    FlowControlNotDeclared(kind::Resource),
    /// The entry does not list the media type of the data.
    #[error("{resource} does not take {media_type}")]
    MediaTypeNotDeclared {
        /// The Resource.
        resource: kind::Resource,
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

/// A Resource, and the entry of it an inquiry names, as the rules of the
/// Resource have them (M2-103 §8.5): a Resource that has entries is named with
/// one, and one that has none is named without.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ResourceTarget {
    resource: kind::Resource,
    res_id: Option<ResourceId>,
}

impl TryFrom<kind::Resource> for ResourceTarget {
    type Error = RequestRefusedError;

    /// The Resource without an entry.
    ///
    /// # Errors
    ///
    /// [`RequestRefusedError::ResIdRequired`] for a Resource that has entries.
    fn try_from(resource: kind::Resource) -> Result<Self, RequestRefusedError> {
        if resource.res_id_use() == ResIdUse::Required {
            return Err(RequestRefusedError::ResIdRequired(resource));
        }
        Ok(Self {
            resource,
            res_id: None,
        })
    }
}

impl TryFrom<StandardResource> for ResourceTarget {
    type Error = RequestRefusedError;

    /// The Resource without an entry.
    ///
    /// # Errors
    ///
    /// [`RequestRefusedError::ResIdRequired`] for a Resource that has entries.
    fn try_from(resource: StandardResource) -> Result<Self, RequestRefusedError> {
        Self::try_from(kind::Resource::from(resource))
    }
}

impl ResourceTarget {
    /// The State list, a Resource with no entry.
    pub(super) fn state_list() -> Self {
        Self {
            resource: StandardResource::StateList.into(),
            res_id: None,
        }
    }

    /// Targets the entry `res_id` of a Resource that has several entries.
    ///
    /// # Errors
    ///
    /// [`RequestRefusedError::ResIdUnused`] for a Resource that has no entries.
    pub fn entry(
        resource: impl Into<kind::Resource>,
        res_id: ResourceId,
    ) -> Result<Self, RequestRefusedError> {
        let resource = resource.into();
        if resource.res_id_use() == ResIdUse::Unused {
            return Err(RequestRefusedError::ResIdUnused(resource));
        }
        Ok(Self {
            resource,
            res_id: Some(res_id),
        })
    }

    /// The Resource.
    #[must_use]
    pub fn resource(&self) -> &kind::Resource {
        &self.resource
    }

    /// The entry of the Resource.
    #[must_use]
    pub fn res_id(&self) -> Option<&ResourceId> {
        self.res_id.as_ref()
    }

    /// Whether the target follows what the ResourceList entry says of `resId`.
    fn agrees_with(&self, entry: &ResourceEntry) -> Result<(), RequestRefusedError> {
        match (entry.require_res_id(), self.res_id.is_some()) {
            (true, false) => Err(RequestRefusedError::ResIdRequired(self.resource.clone())),
            (false, true) => Err(RequestRefusedError::ResIdUnused(self.resource.clone())),
            _ => Ok(()),
        }
    }
}

/// Get Property Data for a Resource, or the Start of a Subscription to it, which
/// has the same header (M2-103 §7.2, §11.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ResourceGet {
    target: ResourceTarget,
    page: Option<header::Page>,
    encoding: Mutual,
    flow: FlowControl,
    limit: Option<BodyLimit>,
}

impl ResourceGet {
    /// Creates a Get of the whole Property Data of `target`, in ASCII, with no Flow Control.
    #[must_use]
    pub fn new(target: ResourceTarget) -> Self {
        Self {
            target,
            page: None,
            encoding: Mutual::Ascii,
            flow: FlowControl::Off,
            limit: None,
        }
    }

    /// Ends the Get, telling the Responder to stop, if the reply's Property Data
    /// grows past `limit`.
    #[must_use]
    pub fn with_body_limit(mut self, limit: BodyLimit) -> Self {
        self.limit = Some(limit);
        self
    }

    /// The most the reply may be.
    #[must_use]
    pub fn limit(&self) -> Option<BodyLimit> {
        self.limit
    }

    /// Asks for a page of a List Resource: `offset` and `limit` together
    /// (M2-103 §8.6.2). [`check_get`](Self::check_get) refuses a page of a
    /// Resource that is no List Resource.
    #[must_use]
    pub fn with_page(mut self, page: header::Page) -> Self {
        self.page = Some(page);
        self
    }

    /// Asks for the reply in `encoding`.
    #[must_use]
    pub fn with_mutual_encoding(mut self, encoding: Mutual) -> Self {
        self.encoding = encoding;
        self
    }

    /// Asks for the reply under `flow`: [`On`](FlowControl::On) needs the Resource to declare
    /// Flow Control ([`check_get`](Self::check_get) refuses it otherwise).
    #[must_use]
    pub fn with_flow_control(mut self, flow: FlowControl) -> Self {
        self.flow = flow;
        self
    }

    /// Returns the Resource and entry this request is for.
    #[must_use]
    pub fn target(&self) -> &ResourceTarget {
        &self.target
    }

    /// The page asked for.
    #[must_use]
    pub fn page(&self) -> Option<header::Page> {
        self.page
    }

    /// The encoding asked for.
    #[must_use]
    pub fn encoding(&self) -> Mutual {
        self.encoding
    }

    /// Whether the reply is asked for under Flow Control.
    #[must_use]
    pub fn flow(&self) -> FlowControl {
        self.flow
    }

    /// Checks the inquiry against the entry of the ResourceList.
    ///
    /// # Errors
    ///
    /// The [`RequestRefusedError`] that names what the entry does not allow.
    pub fn check_get(&self, entry: &ResourceEntry) -> Result<(), RequestRefusedError> {
        let name = || self.target.resource.clone();
        if !entry.can_get() {
            return Err(RequestRefusedError::CannotGet(name()));
        }
        self.check_header(entry)
    }

    /// Checks the Start of a Subscription against the entry of the ResourceList.
    ///
    /// # Errors
    ///
    /// The [`RequestRefusedError`] that names what the entry does not allow.
    pub fn check_subscribe(&self, entry: &ResourceEntry) -> Result<(), RequestRefusedError> {
        if !entry.can_subscribe() {
            return Err(RequestRefusedError::CannotSubscribe(
                self.target.resource.clone(),
            ));
        }
        self.check_header(entry)
    }

    /// Refuses a page of a Resource that is no List Resource, which needs no
    /// entry of the ResourceList (M2-103 §8.6.2).
    pub(super) fn check_page_target(&self) -> Result<(), RequestRefusedError> {
        if self.page.is_some() && !self.target.resource.is_list() {
            return Err(RequestRefusedError::NotPaginable(
                self.target.resource.clone(),
            ));
        }
        Ok(())
    }

    fn check_header(&self, entry: &ResourceEntry) -> Result<(), RequestRefusedError> {
        let name = || self.target.resource.clone();
        self.target.agrees_with(entry)?;
        self.check_page_target()?;
        if self.page.is_some() && !entry.can_paginate() {
            return Err(RequestRefusedError::CannotPaginate(name()));
        }
        if !entry.encodings().contains(&self.encoding) {
            return Err(RequestRefusedError::EncodingNotDeclared {
                resource: name(),
                encoding: self.encoding,
            });
        }
        if self.flow == FlowControl::On && !entry.fc_on_get() {
            return Err(RequestRefusedError::FlowControlNotDeclared(name()));
        }
        Ok(())
    }
}

/// What a Set sends: the whole Property Data, or the changes of a Partial Set
/// (M2-103 §10).
#[derive(Clone, Debug, PartialEq)]
pub enum SetBody {
    /// The whole Property Data, as a Get would return it.
    Full(data::Property),
    /// A Partial Set (`setPartial`): a list of changes, each a JSON Pointer and a new value.
    Partial(PartialUpdate),
}

/// Set Property Data for a Resource (M2-103 §10).
#[derive(Clone, Debug, PartialEq)]
pub struct ResourceSet {
    target: ResourceTarget,
    body: SetBody,
    encoding: Mutual,
}

impl TryFrom<&links::Link> for ResourceSet {
    type Error = ActionError;

    /// The Set a `simpleAction` Link asks for: its Resource and entry, and its
    /// `propData` as the Property Data (M2-103 §13.1.1).
    ///
    /// # Errors
    ///
    /// [`ActionError`] for a Link that is no `simpleAction` and for `propData`
    /// that is not the Resource's.
    fn try_from(link: &links::Link) -> Result<Self, ActionError> {
        let Some(LinkRole::SimpleAction(action)) = &link.role else {
            return Err(ActionError::NotThatAction("simpleAction"));
        };
        let data = data::Property::decode(&link.resource, &action.prop_data)?;
        Ok(Self::full(
            link_target(&link.resource, link.res_id.as_ref())?,
            data,
        )?)
    }
}

impl ResourceSet {
    /// A Full Set of `data`, in ASCII, to the Resource the data is of.
    ///
    /// # Errors
    ///
    /// [`RequestRefusedError::WrongResource`] when `target` is another
    /// Resource.
    pub fn full(target: ResourceTarget, data: data::Property) -> Result<Self, RequestRefusedError> {
        if data.resource() != *target.resource() {
            return Err(RequestRefusedError::WrongResource {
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

    /// A Partial Set of `update`, in ASCII.
    #[must_use]
    pub fn partial(target: ResourceTarget, update: PartialUpdate) -> Self {
        Self {
            target,
            body: SetBody::Partial(update),
            encoding: Mutual::Ascii,
        }
    }

    /// Sends the Property Data in `encoding`.
    #[must_use]
    pub fn with_mutual_encoding(mut self, encoding: Mutual) -> Self {
        self.encoding = encoding;
        self
    }

    /// The Resource and its entry.
    #[must_use]
    pub fn target(&self) -> &ResourceTarget {
        &self.target
    }

    /// Returns the Property Data this Set will send.
    #[must_use]
    pub fn body(&self) -> &SetBody {
        &self.body
    }

    /// The encoding of the Property Data.
    #[must_use]
    pub fn encoding(&self) -> Mutual {
        self.encoding
    }

    /// Checks the Set against the entry of the ResourceList.
    ///
    /// # Errors
    ///
    /// The [`RequestRefusedError`] that names what the entry does not allow.
    pub fn check(&self, entry: &ResourceEntry) -> Result<(), RequestRefusedError> {
        let (scope, media_type) = match &self.body {
            SetBody::Full(data) => (
                Change::Full(()),
                data.to_json().err().map(Binary::media_type),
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

    /// The Set a `selectorAction` Link asks for once the user chose `chosen`, an
    /// entry of the List Resource of the Link: the action Resource, with the
    /// `selectedProperty` of the entry as the Property Data (M2-103 §13.1.2).
    ///
    /// # Errors
    ///
    /// [`ActionError`] for a Link that is no `selectorAction`, an entry that lacks
    /// the property, and a value that is not the action Resource's.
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
        let data = data::Property::decode(&action.action_resource, value)?;
        let target = link_target(&action.action_resource, action.action_res_id.as_ref())?;
        Ok(Self::full(target, data)?)
    }
}

/// What a Set says of itself before its body is read: the Resource, whether it
/// replaces the whole Property Data, the encoding and the media type of the data
/// (JSON when none). A Responder that has only this checks with it what
/// [`ResourceSet::check`] checks of a Set it holds.
pub(super) struct SetHeader<'a> {
    pub(super) target: &'a ResourceTarget,
    pub(super) scope: Change,
    pub(super) encoding: Mutual,
    pub(super) media_type: Option<&'a MediaType>,
}

impl SetHeader<'_> {
    /// Checks the Set against the entry of the ResourceList.
    pub(super) fn check(&self, entry: &ResourceEntry) -> Result<(), RequestRefusedError> {
        let name = || self.target.resource().clone();
        // `partial` includes `full` (M2-103 §14.2).
        let allowed = matches!(
            (entry.can_set(), self.scope),
            (CanSet::Partial, _) | (CanSet::Full, Change::Full(()))
        );
        if !allowed {
            return Err(RequestRefusedError::CannotSet {
                resource: name(),
                scope: self.scope,
            });
        }
        self.target.agrees_with(entry)?;
        if !entry.encodings().contains(&self.encoding) {
            return Err(RequestRefusedError::EncodingNotDeclared {
                resource: name(),
                encoding: self.encoding,
            });
        }
        let media_type = self.media_type.unwrap_or(&MediaType::JSON);
        if !entry.media_types().iter().any(|t| t.same_type(media_type)) {
            return Err(RequestRefusedError::MediaTypeNotDeclared {
                resource: name(),
                media_type: media_type.clone(),
            });
        }
        Ok(())
    }
}

/// The entry that judges an inquiry for `resource`: `held`, the one a ResourceList
/// gives for it, or ResourceList's own, which no list holds.
///
/// # Errors
///
/// [`RequestRefusedError::NotListed`] when `held` is none for another Resource.
pub(super) fn judging_entry<'a>(
    held: Option<&'a ResourceEntry>,
    resource: &kind::Resource,
) -> Result<Cow<'a, ResourceEntry>, RequestRefusedError> {
    if *resource == StandardResource::ResourceList {
        return Ok(Cow::Owned(ResourceEntry::resource_list()));
    }
    held.map(Cow::Borrowed)
        .ok_or_else(|| RequestRefusedError::NotListed(resource.clone()))
}

pub(super) fn link_target(
    resource: &kind::Resource,
    res_id: Option<&ResourceId>,
) -> Result<ResourceTarget, RequestRefusedError> {
    match res_id {
        Some(id) => ResourceTarget::entry(resource.clone(), id.clone()),
        None => ResourceTarget::try_from(resource.clone()),
    }
}

/// A Link whose Action cannot be made into a Set.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ActionError {
    /// The Link does not have the role this action needs.
    #[error("the Link is not a {0} Link")]
    NotThatAction(&'static str),
    /// The chosen entry has no property `selectedProperty` names.
    #[error("the chosen entry has no {0}")]
    NoSelectedProperty(String),
    /// The data is not the Resource's.
    #[error(transparent)]
    Data(#[from] fields::DataError),
    /// The Set breaks a rule of the Resource.
    #[error(transparent)]
    Refused(#[from] RequestRefusedError),
}

#[cfg(test)]
mod tests;
