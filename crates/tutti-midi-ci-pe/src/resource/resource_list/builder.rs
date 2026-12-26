use super::*;
use alloc::vec::Vec;

/// Builds an [`Entry`] step by step, then checks it (M2-103 §14).
///
/// `R` is [`Defined`] for a standard Resource, which offers only what the spec lets you change. It is
/// [`Other`] for any other Resource, which can set its own flags too.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::Defined;
/// use tutti_midi_ci_pe::resource::resource_list::{Entry, EntryError};
///
/// let flow = Entry::standard(Defined::DeviceInfo).fc_on_set(true).build();
/// assert!(matches!(flow, Err(EntryError::FlowControlWithoutTransaction(_))));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct EntryBuilder<R>(Entry, PhantomData<R>);

impl<R> EntryBuilder<R> {
    pub(crate) fn new(entry: Entry) -> Self {
        Self(entry, PhantomData)
    }

    /// Sets whether the Resource can be subscribed to (`canSubscribe`).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// let entry = Entry::standard(Defined::LocalOn).can_subscribe(true).build().unwrap();
    /// assert!(entry.can_subscribe());
    /// ```
    #[must_use]
    pub fn can_subscribe(mut self, subscribe: bool) -> Self {
        self.0.can_subscribe = subscribe;
        self
    }

    /// Sets whether a Get may use Flow Control (`fcOnGet`).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// let entry = Entry::standard(Defined::DeviceInfo).fc_on_get(true).build().unwrap();
    /// assert!(entry.fc_on_get());
    /// ```
    #[must_use]
    pub fn fc_on_get(mut self, flow: bool) -> Self {
        self.0.fc_on_get = flow;
        self
    }

    /// Sets whether a Set must use Flow Control (`fcOnSet`).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// let entry = Entry::standard(Defined::LocalOn).fc_on_set(true).build().unwrap();
    /// assert!(entry.fc_on_set());
    /// ```
    #[must_use]
    pub fn fc_on_set(mut self, flow: bool) -> Self {
        self.0.fc_on_set = flow;
        self
    }

    /// Sets the media types of the data (`mediaTypes`).
    ///
    /// # Examples
    ///
    /// An empty list is refused:
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::resource_list::{Entry, EntryError};
    ///
    /// let empty = Entry::device_state_builder().media_types(vec![]).build();
    /// assert_eq!(empty, Err(EntryError::Empty("media types")));
    /// ```
    #[must_use]
    pub fn media_types(mut self, media_types: Vec<MediaType>) -> Self {
        self.0.media_types = Some(media_types);
        self
    }

    /// Sets how the data may be encoded (`encodings`).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::encoding::Mutual;
    /// use tutti_midi_ci_pe::resource::resource_list::{Entry, EntryError};
    ///
    /// let twice = Entry::device_state_builder()
    ///     .encodings(vec![Mutual::Ascii, Mutual::Ascii])
    ///     .build();
    /// assert!(matches!(twice, Err(EntryError::Duplicate(_))));
    /// ```
    #[must_use]
    pub fn encodings(mut self, encodings: Vec<Mutual>) -> Self {
        self.0.encodings = Some(encodings);
        self
    }

    /// Sets the columns of a List Resource (`columns`).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::PropertyName;
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::links::{Column, ColumnSource};
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// let name = PropertyName::new("title").unwrap();
    /// let column = Column { source: ColumnSource::Property(name), title: None };
    /// let entry = Entry::standard(Defined::ModeList).columns(vec![column]).build().unwrap();
    /// assert_eq!(entry.columns().len(), 1);
    /// ```
    #[must_use]
    pub fn columns(mut self, columns: Vec<links::Column>) -> Self {
        self.0.columns = columns;
        self
    }

    /// Sets the manufacturer's own properties.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::{Json, PropertyName};
    /// use tutti_midi_ci_pe::property::ManufacturerSpecific;
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// let mut own = ManufacturerSpecific::default();
    /// own.insert(PropertyName::new("x-color").unwrap(), Json::from("red")).unwrap();
    /// let entry = Entry::standard(Defined::LocalOn).manufacturer_specific(own).build().unwrap();
    /// assert!(!entry.manufacturer_specific().is_empty());
    /// ```
    #[must_use]
    pub fn manufacturer_specific(mut self, manufacturer_specific: ManufacturerSpecific) -> Self {
        self.0.manufacturer_specific = manufacturer_specific;
        self
    }
}

impl EntryBuilder<Defined> {
    /// Checks the entry and returns it.
    ///
    /// # Errors
    ///
    /// Returns the first rule broken:
    ///
    /// - [`EntryError::ListsItself`] for `ResourceList`.
    /// - [`EntryError::NotAList`] for columns on a Resource that is not a List Resource.
    /// - [`EntryError::FlowControlWithoutTransaction`] for Flow Control on a Get or Set the Resource does
    ///   not take.
    /// - [`EntryError::Empty`] for no encoding or no media type, and [`EntryError::Duplicate`] for one
    ///   listed twice.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// assert!(Entry::standard(Defined::ModeList).build().is_ok());
    /// assert!(Entry::standard(Defined::ResourceList).build().is_err());
    /// ```
    pub fn build(self) -> Result<Entry, EntryError> {
        let entry = self.0;
        if entry.resource == Defined::ResourceList {
            return Err(EntryError::ListsItself);
        }
        entry.checked().map_err(|(error, _)| error)?;
        Ok(entry)
    }
}

impl EntryBuilder<Other> {
    /// Sets whether the Resource can be read with Get (`canGet`).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Unrecognized;
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// let name = Unrecognized::new("Reset").unwrap();
    /// let entry = Entry::untyped(name).can_get(false).build().unwrap();
    /// assert!(!entry.can_get());
    /// ```
    #[must_use]
    pub fn can_get(mut self, can_get: bool) -> Self {
        self.0.can_get = can_get;
        self
    }

    /// Sets what Set may do to the Resource (`canSet`).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Unrecognized;
    /// use tutti_midi_ci_pe::resource::resource_list::{CanSet, Entry};
    ///
    /// let name = Unrecognized::new("Tempo").unwrap();
    /// let entry = Entry::untyped(name).can_set(CanSet::Partial).build().unwrap();
    /// assert_eq!(entry.can_set(), CanSet::Partial);
    /// ```
    #[must_use]
    pub fn can_set(mut self, can_set: CanSet) -> Self {
        self.0.can_set = can_set;
        self
    }

    /// Sets whether a request must name an entry with `resId` (`requireResId`).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Unrecognized;
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// let name = Unrecognized::new("Zone").unwrap();
    /// let entry = Entry::untyped(name).require_res_id(true).build().unwrap();
    /// assert!(entry.require_res_id());
    /// ```
    #[must_use]
    pub fn require_res_id(mut self, require: bool) -> Self {
        self.0.require_res_id = require;
        self
    }

    /// Sets whether a Get may ask for the list one page at a time (`canPaginate`).
    ///
    /// # Examples
    ///
    /// Only a Resource whose name ends in `List` can:
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Unrecognized;
    /// use tutti_midi_ci_pe::resource::resource_list::{Entry, EntryError};
    ///
    /// let name = |n| Unrecognized::new(n).unwrap();
    /// assert!(Entry::untyped(name("ZoneList")).can_paginate(true).build().is_ok());
    /// let not_list = Entry::untyped(name("Zone")).can_paginate(true).build();
    /// assert!(matches!(not_list, Err(EntryError::NotAList(_))));
    /// ```
    #[must_use]
    pub fn can_paginate(mut self, paginate: bool) -> Self {
        self.0.can_paginate = paginate;
        self
    }

    /// Sets the JSON Schema of the Resource's data (`schema`).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Json;
    /// use tutti_midi_ci_pe::resource::Unrecognized;
    /// use tutti_midi_ci_pe::resource::resource_list::Entry;
    ///
    /// let name = Unrecognized::new("Tempo").unwrap();
    /// let schema = Json::try_from(br#"{"title":"Tempo","type":"number"}"#.as_slice()).unwrap();
    /// let entry = Entry::untyped(name).schema(schema.clone()).build().unwrap();
    /// assert_eq!(entry.schema(), Some(&schema));
    /// ```
    #[must_use]
    pub fn schema(mut self, schema: header::Json) -> Self {
        self.0.schema = Some(schema);
        self
    }

    /// Checks the entry and returns it.
    ///
    /// # Errors
    ///
    /// Returns the first rule broken:
    ///
    /// - [`EntryError::NotAList`] for pages or columns on a Resource that is not a List Resource.
    /// - [`EntryError::FlowControlWithoutTransaction`] for Flow Control on a Get or Set the Resource does
    ///   not take.
    /// - [`EntryError::Empty`] for no encoding or no media type, and [`EntryError::Duplicate`] for one
    ///   listed twice.
    /// - [`EntryError::SchemaIncomplete`] for a schema with no `title`, or a JSON one with no `type` (a
    ///   string or an array).
    /// - [`EntryError::SchemaTypedNonJson`] for a `type` when the media types leave out
    ///   `application/json`. An empty array counts as no `type`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::Json;
    /// use tutti_midi_ci_pe::resource::Custom;
    /// use tutti_midi_ci_pe::resource::resource_list::{Entry, EntryError};
    ///
    /// let name = Custom::new("X-Patch").unwrap();
    /// let untitled = Json::try_from(br#"{"type":"object"}"#.as_slice()).unwrap();
    /// let built = Entry::custom(name, untitled).build();
    /// assert!(matches!(built, Err(EntryError::SchemaIncomplete(_))));
    /// ```
    pub fn build(self) -> Result<Entry, EntryError> {
        let entry = self.0;
        entry.checked().map_err(|(error, _)| error)?;
        entry.schema_authored()?;
        Ok(entry)
    }
}
