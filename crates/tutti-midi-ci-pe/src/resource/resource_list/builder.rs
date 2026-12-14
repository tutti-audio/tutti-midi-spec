use super::*;

/// The properties of a [`ResourceEntry`] as a device declares them: each option
/// takes what the entry says, and `build` checks them against each other
/// (M2-103 §14). `R` is [`StandardResource`] for the entry of a standard
/// Resource, which declares only what the spec lets it, and [`UntypedResource`]
/// for any other, which also declares its own flags.
#[derive(Clone, Debug, PartialEq)]
pub struct ResourceEntryBuilder<R>(ResourceEntry, PhantomData<R>);

impl<R> ResourceEntryBuilder<R> {
    pub(crate) fn new(entry: ResourceEntry) -> Self {
        Self(entry, PhantomData)
    }

    /// Sets whether the Resource can be subscribed to (`canSubscribe`).
    #[must_use]
    pub fn can_subscribe(mut self, subscribe: bool) -> Self {
        self.0.can_subscribe = subscribe;
        self
    }

    /// Sets whether a Get may use Flow Control (`fcOnGet`).
    #[must_use]
    pub fn fc_on_get(mut self, flow: bool) -> Self {
        self.0.fc_on_get = flow;
        self
    }

    /// Sets whether a Set must use Flow Control (`fcOnSet`).
    #[must_use]
    pub fn fc_on_set(mut self, flow: bool) -> Self {
        self.0.fc_on_set = flow;
        self
    }

    /// Sets the media types of the Property Data (`mediaTypes`).
    #[must_use]
    pub fn media_types(mut self, media_types: Vec<MediaType>) -> Self {
        self.0.media_types = Some(media_types);
        self
    }

    /// Sets the encodings of the Property Data (`encodings`).
    #[must_use]
    pub fn encodings(mut self, encodings: Vec<Mutual>) -> Self {
        self.0.encodings = Some(encodings);
        self
    }

    /// Sets the columns of a List Resource (`columns`).
    #[must_use]
    pub fn columns(mut self, columns: Vec<links::Column>) -> Self {
        self.0.columns = columns;
        self
    }

    /// Takes the manufacturer-specific properties.
    #[must_use]
    pub fn manufacturer_specific(mut self, manufacturer_specific: ManufacturerSpecific) -> Self {
        self.0.manufacturer_specific = manufacturer_specific;
        self
    }
}

impl ResourceEntryBuilder<StandardResource> {
    /// Builds the entry, or returns the first rule it breaks.
    ///
    /// # Errors
    ///
    /// The [`EntryError`] that names what the Resource or the other properties
    /// refuse: [`EntryError::ListsItself`] for `ResourceList`;
    /// [`EntryError::NotAList`] for Columns of a Resource that is no List
    /// Resource; [`EntryError::FlowControlWithoutTransaction`] for Flow Control
    /// on a transaction the Resource does not take; [`EntryError::Empty`] for no
    /// encoding or no media type, and [`EntryError::Duplicate`] for one twice.
    pub fn build(self) -> Result<ResourceEntry, EntryError> {
        let entry = self.0;
        if entry.resource == StandardResource::ResourceList {
            return Err(EntryError::ListsItself);
        }
        entry.checked().map_err(|(error, _)| error)?;
        Ok(entry)
    }
}

impl ResourceEntryBuilder<UntypedResource> {
    /// Sets whether the Resource can be read with Get (`canGet`).
    #[must_use]
    pub fn can_get(mut self, can_get: bool) -> Self {
        self.0.can_get = can_get;
        self
    }

    /// Sets what Set may do to the Resource (`canSet`).
    #[must_use]
    pub fn can_set(mut self, can_set: CanSet) -> Self {
        self.0.can_set = can_set;
        self
    }

    /// Sets whether an inquiry must name an entry with `resId` (`requireResId`).
    #[must_use]
    pub fn require_res_id(mut self, require: bool) -> Self {
        self.0.require_res_id = require;
        self
    }

    /// Sets whether a Get may page the List Resource (`canPaginate`).
    #[must_use]
    pub fn can_paginate(mut self, paginate: bool) -> Self {
        self.0.can_paginate = paginate;
        self
    }

    /// Sets the JSON Schema of the Resource (`schema`).
    #[must_use]
    pub fn schema(mut self, schema: header::Json) -> Self {
        self.0.schema = Some(schema);
        self
    }

    /// Builds the entry, or returns the first rule it breaks.
    ///
    /// # Errors
    ///
    /// The [`EntryError`] that names what the other properties refuse:
    /// [`EntryError::SchemaIncomplete`] unless the schema of a
    /// manufacturer-specific Resource is an object with a `title` string and a
    /// `type` (a string or an array), or, when its media types leave out
    /// `application/json`, a `title` and no `type` (or an empty array), and for
    /// a schema with no `title` on any other;
    /// [`EntryError::SchemaTypedNonJson`] for a `type` on a schema of a Resource
    /// that is not JSON;
    /// [`EntryError::NotAList`] for pagination or Columns of a Resource that is
    /// no List Resource; [`EntryError::FlowControlWithoutTransaction`] for Flow
    /// Control on a transaction the Resource does not take;
    /// [`EntryError::Empty`] for no encoding or no media type, and
    /// [`EntryError::Duplicate`] for one twice.
    pub fn build(self) -> Result<ResourceEntry, EntryError> {
        let entry = self.0;
        entry.checked().map_err(|(error, _)| error)?;
        entry.schema_authored()?;
        Ok(entry)
    }
}
