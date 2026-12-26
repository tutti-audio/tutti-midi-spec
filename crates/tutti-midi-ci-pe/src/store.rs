//! Where a Responder (the device that answers) keeps its Resources and their data: [`Store`].
//!
//! You declare each Resource (one named thing that can be read or set), then put its data.
//! A [`Responder`](crate::Responder) answers from the store.
//!
//! # Examples
//!
//! A store with one switch:
//!
//! ```
//! use tutti_midi_ci_pe::Store;
//! use tutti_midi_ci_pe::property::Data;
//! use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
//!
//! # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
//! # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
//! # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
//! let mut store = Store::new(device_info);
//! store.declare(Entry::standard(Defined::LocalOn).build().unwrap()).unwrap();
//! store.put(None, Data::LocalOn(true)).unwrap();
//! // DeviceInfo, which every store has, and the switch.
//! assert_eq!(store.resource_list().as_slice().len(), 2);
//! ```

use crate::header;
use crate::header::ResourceId;
use crate::inquiry;
use crate::property;
use crate::resource;
use crate::resource::device_info;
use crate::resource::links::LinkRole;
use crate::resource::mode_list;
use crate::resource::mode_list::ModeId;
use crate::resource::resource_list;
use crate::resource::resource_list::CanSet;
use crate::resource::{Defined, Other, Resource};
use alloc::vec::Vec;
use tutti_midi1::device_inquiry::IdentityReply;

/// Why the store refused data (M2-103 §8).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum Error {
    /// The Resource was never declared.
    #[error("{0} has no entry declared")]
    NotDeclared(resource::Resource),
    /// A `resId` (the id of one entry) was given where none is taken, or left out where one is
    /// required.
    #[error("the entry of {resource} says requireResId is {required}")]
    ResIdDisagrees {
        /// The Resource.
        resource: resource::Resource,
        /// Whether the declared entry requires a `resId`.
        required: bool,
    },
    /// A button or choice in the data would set a Resource that was never declared (M2-103
    /// §13.1.1).
    #[error("an action Link names {0}, which has no entry declared")]
    ActionNotDeclared(resource::Resource),
    /// A `selectorAction` Link (a choice) takes its options from a Resource that is not a List
    /// Resource (M2-103 §13.1.2).
    #[error("the options Resource {0} of a selector is not a List Resource")]
    OptionsNotAList(resource::Resource),
    /// An action Link sets a Resource whose entry does not allow Set (M2-103 §13.1).
    #[error("an action Link sets {0}, which cannot be set")]
    ActionNotSettable(resource::Resource),
    /// A selector sends its choice to a Resource whose data is not one value (M2-103 §13.1.2).
    #[error("a selector sets {0}, which is not a Simple Property Resource")]
    ActionNotSimple(resource::Resource),
    /// The DeviceInfo ids differ from those the store was made with (M2-105 §3.2).
    #[error("the DeviceInfo ids differ from the device's")]
    IdentityDisagrees,
    /// A schema points at JSONSchema, and no JSONSchema is declared (M2-105 §5).
    #[error("the schema of {0} points at JSONSchema, which is not declared")]
    SchemaResourceNotDeclared(resource::Resource),
    /// `ModeList` and `CurrentMode` are declared by [`Store::declare_modes`] (M2-106 §2.1).
    #[error("{0} is declared by declare_modes")]
    ModesNotDeclared(resource::Resource),
    /// There are fewer than two Modes (M2-106 §2.1, §3.1).
    #[error("a device with Modes has at least two")]
    TooFewModes,
    /// The current Mode is not in the `ModeList` (M2-106 §3.1).
    #[error("{0:?} is not a Mode of the ModeList")]
    UnknownMode(ModeId),
}

#[derive(Clone, Debug)]
struct Stored {
    entry: resource_list::Entry,
    values: Vec<(Option<ResourceId>, property::Data)>,
}

/// The Resources of a device, each with its entry and its data.
///
/// The entry says what the Resource allows, such as whether it can be set.
/// The `ResourceList` Resource is not stored: it is made from the entries (M2-103 §14).
///
/// # Examples
///
/// Declare a Resource, put its data, and read it back:
///
/// ```
/// use tutti_midi_ci_pe::Store;
/// use tutti_midi_ci_pe::inquiry::Target;
/// use tutti_midi_ci_pe::property::Data;
/// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
///
/// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
/// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
/// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
/// let mut store = Store::new(device_info);
/// store.declare(Entry::standard(Defined::LocalOn).build().unwrap()).unwrap();
/// let target = Target::try_from(Defined::LocalOn).unwrap();
/// assert_eq!(store.get(&target), None); // declared, with no data yet
///
/// store.put(None, Data::LocalOn(true)).unwrap();
/// assert_eq!(store.get(&target), Some(&Data::LocalOn(true)));
/// ```
#[derive(Clone, Debug)]
pub struct Store {
    resources: Vec<Stored>,
    identity: IdentityReply,
}

impl Store {
    /// Creates a store with the `DeviceInfo` Resource, which every device that offers Property
    /// Exchange has (M2-105 §2).
    ///
    /// Take `info.identity` from the device's own Discovery, since the two must agree (§3.2).
    /// [`Device::identity`](tutti_midi_ci::device::Device::identity) returns it.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::resource::Defined;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci_pe::property::Text;
    /// # use tutti_midi_ci_pe::resource::device_info::Info;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let text = |text: &str| Text::try_from(text).unwrap();
    ///
    /// let info = Info::new(identity, text("Acme"), text("Organs"), text("One"), text("1.0"));
    /// let store = Store::new(info);
    /// assert!(store.entry(&Defined::DeviceInfo).is_some());
    /// ```
    #[must_use]
    pub fn new(info: device_info::Info) -> Self {
        let identity = info.identity;
        let entry = resource_list::Entry::with_defaults(Defined::DeviceInfo.into());
        Self {
            resources: alloc::vec![Stored {
                entry,
                values: alloc::vec![(None, property::Data::DeviceInfo(info))],
            }],
            identity,
        }
    }

    /// Declares `ModeList` and `CurrentMode` together, with their data (M2-106 §2, §3).
    ///
    /// A device with one way to work offers neither Resource, so this takes two or more Modes.
    ///
    /// # Errors
    ///
    /// - [`Error::TooFewModes`] with fewer than two different Modes.
    /// - [`Error::UnknownMode`] if `current` is not one of them.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::mode_list::{Entry, ModeId};
    /// use tutti_midi_ci_pe::store::Error;
    /// # use tutti_midi_ci_pe::Store;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # use tutti_midi_ci_pe::resource::device_info::Info;
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    /// # let text = |text: &str| Text::try_from(text).unwrap();
    /// # let info = Info::new(identity, text("Acme"), text("Organs"), text("One"), text("1.0"));
    /// # let mut store = Store::new(info);
    ///
    /// let mode = |id: &str| Entry::new(ModeId::try_from(id).unwrap(), text(id));
    /// let single = ModeId::try_from("single").unwrap();
    /// let refused = store.declare_modes(vec![mode("single")], single.clone());
    /// assert_eq!(refused, Err(Error::TooFewModes));
    ///
    /// store.declare_modes(vec![mode("single"), mode("multi")], single).unwrap();
    /// assert!(store.entry(&Defined::CurrentMode).is_some());
    /// ```
    pub fn declare_modes(
        &mut self,
        modes: Vec<mode_list::Entry>,
        current: ModeId,
    ) -> Result<(), Error> {
        check_modes(&modes, Some(&current))?;
        for defined in [Defined::ModeList, Defined::CurrentMode] {
            if self.entry(&defined).is_none() {
                self.resources.push(Stored {
                    entry: resource_list::Entry::with_defaults(defined.into()),
                    values: Vec::new(),
                });
            }
        }
        let list = property::Data::ModeList(modes.into());
        for data in [list, property::Data::CurrentMode(current)] {
            self.replace(None, data);
        }
        Ok(())
    }

    /// Adds a Resource, or replaces the entry of one already there and keeps its data.
    ///
    /// # Errors
    ///
    /// - [`Error::ModesNotDeclared`] for `ModeList` or `CurrentMode` before
    ///   [`declare_modes`](Self::declare_modes).
    /// - [`Error::SchemaResourceNotDeclared`] for a manufacturer's schema that points at a
    ///   JSONSchema while `JSONSchema` is not declared.
    ///
    /// # Examples
    ///
    /// Declaring again changes what the Resource allows:
    ///
    /// ```
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    ///
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// let mut store = Store::new(device_info);
    /// store.declare(Entry::standard(Defined::LocalOn).build().unwrap()).unwrap();
    /// store.put(None, Data::LocalOn(true)).unwrap();
    ///
    /// let entry = Entry::standard(Defined::LocalOn).can_subscribe(true).build().unwrap();
    /// store.declare(entry.clone()).unwrap();
    /// assert_eq!(store.entry(&Defined::LocalOn), Some(&entry));
    /// assert_eq!(store.resource_list().as_slice().len(), 2); // with DeviceInfo
    /// ```
    pub fn declare(&mut self, entry: resource_list::Entry) -> Result<(), Error> {
        let resource = entry.resource();
        let mode = *resource == Defined::ModeList || *resource == Defined::CurrentMode;
        if mode && self.entry(resource).is_none() {
            return Err(Error::ModesNotDeclared(resource.clone()));
        }
        let custom = matches!(resource, Resource::Other(Other::Custom(_)));
        if custom
            && entry
                .schema()
                .is_some_and(header::Json::points_at_json_schema)
            && self.entry(&Defined::JsonSchema).is_none()
        {
            return Err(Error::SchemaResourceNotDeclared(resource.clone()));
        }
        self.insert(entry);
        Ok(())
    }

    /// Adds or replaces an entry that has no rule to meet.
    pub(crate) fn insert(&mut self, entry: resource_list::Entry) {
        match self
            .resources
            .iter_mut()
            .find(|s| s.entry.resource() == entry.resource())
        {
            Some(stored) => stored.entry = entry,
            None => self.resources.push(Stored {
                entry,
                values: Vec::new(),
            }),
        }
    }

    /// Sets the data of a Resource, replacing what was there.
    ///
    /// Give `res_id` for a Resource that has several entries, and `None` otherwise.
    /// Declare first any Resource that a button or choice in the data would set.
    ///
    /// # Errors
    ///
    /// - [`Error::NotDeclared`] if the Resource was not declared.
    /// - [`Error::ResIdDisagrees`] if `res_id` is given and not taken, or required and not given.
    /// - [`Error::ActionNotDeclared`] if an action Link in the data sets an undeclared Resource.
    /// - [`Error::OptionsNotAList`] if a selector Link takes options from a Resource that is not a
    ///   list.
    /// - [`Error::ActionNotSettable`] if an action Link sets a Resource that cannot be set.
    /// - [`Error::ActionNotSimple`] if a selector Link sets a Resource whose data is not one value.
    /// - [`Error::IdentityDisagrees`] for DeviceInfo with other ids than the store was made with.
    /// - [`Error::TooFewModes`] or [`Error::UnknownMode`] for a `ModeList` or `CurrentMode` that
    ///   breaks what [`declare_modes`](Self::declare_modes) keeps.
    ///
    /// # Examples
    ///
    /// Data before its declaration is refused, and so is an id on a single switch:
    ///
    /// ```
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::header::ResourceId;
    /// use tutti_midi_ci_pe::property::Data;
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    /// use tutti_midi_ci_pe::store::Error;
    ///
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// let mut store = Store::new(device_info);
    /// let refused = store.put(None, Data::LocalOn(true));
    /// assert!(matches!(refused, Err(Error::NotDeclared(_))));
    ///
    /// store.declare(Entry::standard(Defined::LocalOn).build().unwrap()).unwrap();
    /// let id = ResourceId::new("one").unwrap();
    /// let refused = store.put(Some(id), Data::LocalOn(true));
    /// assert!(matches!(refused, Err(Error::ResIdDisagrees { required: false, .. })));
    /// ```
    pub fn put(&mut self, res_id: Option<ResourceId>, data: property::Data) -> Result<(), Error> {
        let resource = data.resource();
        let entry = self
            .entry(&resource)
            .ok_or_else(|| Error::NotDeclared(resource.clone()))?;
        if entry.require_res_id() != res_id.is_some() {
            return Err(Error::ResIdDisagrees {
                resource,
                required: entry.require_res_id(),
            });
        }
        for link in data.links() {
            let (acted, selector) = match &link.role {
                Some(LinkRole::SimpleAction(_)) => (&link.resource, false),
                Some(LinkRole::SelectorAction(action)) => {
                    if !link.resource.is_list() {
                        return Err(Error::OptionsNotAList(link.resource.clone()));
                    }
                    (&action.action_resource, true)
                }
                _ => continue,
            };
            let Some(target) = self.entry(acted) else {
                return Err(Error::ActionNotDeclared(acted.clone()));
            };
            if target.can_set() == CanSet::None {
                return Err(Error::ActionNotSettable(acted.clone()));
            }
            if selector && !target.is_simple() {
                return Err(Error::ActionNotSimple(acted.clone()));
            }
        }
        match &data {
            property::Data::DeviceInfo(info) if info.identity != self.identity => {
                return Err(Error::IdentityDisagrees);
            }
            property::Data::ModeList(modes) => {
                let current = self.current_mode();
                check_modes(modes.as_slice(), current)?;
            }
            property::Data::CurrentMode(mode) => {
                if let Some(modes) = self.modes()
                    && !modes.iter().any(|entry| entry.mode_id == *mode)
                {
                    return Err(Error::UnknownMode(mode.clone()));
                }
            }
            _ => {}
        }
        self.replace(res_id, data);
        Ok(())
    }

    /// Writes `data` over what a declared Resource has at `res_id`.
    fn replace(&mut self, res_id: Option<ResourceId>, data: property::Data) {
        let resource = data.resource();
        let Some(stored) = self
            .resources
            .iter_mut()
            .find(|s| *s.entry.resource() == resource)
        else {
            return;
        };
        match stored.values.iter_mut().find(|(id, _)| *id == res_id) {
            Some((_, old)) => *old = data,
            None => stored.values.push((res_id, data)),
        }
    }

    fn data_for(&self, defined: Defined) -> Option<&property::Data> {
        let stored = self
            .resources
            .iter()
            .find(|stored| *stored.entry.resource() == defined)?;
        stored.values.first().map(|(_, data)| data)
    }

    fn current_mode(&self) -> Option<&ModeId> {
        match self.data_for(Defined::CurrentMode)? {
            property::Data::CurrentMode(mode) => Some(mode),
            _ => None,
        }
    }

    fn modes(&self) -> Option<&[mode_list::Entry]> {
        match self.data_for(Defined::ModeList)? {
            property::Data::ModeList(modes) => Some(modes.as_slice()),
            _ => None,
        }
    }

    /// Returns a copy in which no Resource can be subscribed to.
    ///
    /// Use it for a device that cannot tell anyone of a change.
    /// Its `ResourceList` offers no Subscription, and a request to start one is refused.
    ///
    /// # Examples
    ///
    /// The copy changes and the original does not:
    ///
    /// ```
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    ///
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// let mut store = Store::new(device_info);
    /// store.declare(Entry::standard(Defined::LocalOn).can_subscribe(true).build().unwrap()).unwrap();
    ///
    /// let quiet = store.without_subscriptions();
    /// assert!(!quiet.entry(&Defined::LocalOn).unwrap().can_subscribe());
    /// assert!(store.entry(&Defined::LocalOn).unwrap().can_subscribe());
    /// ```
    #[must_use]
    pub fn without_subscriptions(&self) -> Self {
        let mut store = self.clone();
        for stored in &mut store.resources {
            stored.entry = stored.entry.clone().not_subscribable();
        }
        store
    }

    /// Returns the entry declared for `resource`, or `None`.
    ///
    /// # Examples
    ///
    /// Only declared Resources have one:
    ///
    /// ```
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    ///
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// let mut store = Store::new(device_info);
    /// store.declare(Entry::standard(Defined::LocalOn).build().unwrap()).unwrap();
    /// assert!(store.entry(&Defined::LocalOn).is_some());
    /// assert!(store.entry(&Defined::ChannelList).is_none());
    /// ```
    #[must_use]
    pub fn entry<R>(&self, resource: &R) -> Option<&resource_list::Entry>
    where
        resource::Resource: PartialEq<R>,
    {
        self.resources
            .iter()
            .map(|s| &s.entry)
            .find(|e| e.resource() == resource)
    }

    /// Returns the data of a Resource or of one of its entries, or `None` if it has none.
    ///
    /// See [`Store`] for an example.
    #[must_use]
    pub fn get(&self, target: &inquiry::Target) -> Option<&property::Data> {
        self.resources
            .iter()
            .find(|s| s.entry.resource() == target.resource())?
            .values
            .iter()
            .find(|(id, _)| id.as_ref() == target.res_id())
            .map(|(_, data)| data)
    }

    /// Returns the data of `ResourceList`: every declared entry, in the order declared.
    ///
    /// # Examples
    ///
    /// Two Resources, listed in order:
    ///
    /// ```
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::resource::{Defined, resource_list::Entry};
    ///
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// let mut store = Store::new(device_info);
    /// store.declare(Entry::standard(Defined::LocalOn).build().unwrap()).unwrap();
    ///
    /// let list = store.resource_list();
    /// let names: Vec<_> = list.into_iter().map(|e| e.resource().as_str().to_string()).collect();
    /// assert_eq!(names, ["DeviceInfo", "LocalOn"]);
    /// ```
    #[must_use]
    pub fn resource_list(&self) -> resource_list::List {
        self.resources
            .iter()
            .fold(resource_list::List::new(), |list, s| {
                list.with(s.entry.clone())
            })
    }
}

/// Two or more different Modes, `current` one of them.
fn check_modes(modes: &[mode_list::Entry], current: Option<&ModeId>) -> Result<(), Error> {
    let first = modes.first().ok_or(Error::TooFewModes)?;
    if modes.iter().all(|entry| entry.mode_id == first.mode_id) {
        return Err(Error::TooFewModes);
    }
    match current {
        Some(current) if !modes.iter().any(|entry| entry.mode_id == *current) => {
            Err(Error::UnknownMode(current.clone()))
        }
        _ => Ok(()),
    }
}

impl resource_list::Entry {
    /// Whether the Resource's data is one string, number or boolean (M2-103 §8.7).
    fn is_simple(&self) -> bool {
        match self.resource() {
            Resource::Defined(defined) => matches!(
                defined,
                Defined::CurrentMode
                    | Defined::ChannelMode
                    | Defined::BasicChannelRx
                    | Defined::BasicChannelTx
                    | Defined::LocalOn
                    | Defined::ExternalSync
            ),
            Resource::Other(_) => self
                .schema()
                .and_then(header::Json::as_object)
                .and_then(|schema| schema.get("type"))
                .and_then(header::Json::as_str)
                .is_some_and(|kind| matches!(kind, "string" | "number" | "integer" | "boolean")),
        }
    }
}

impl header::Json {
    /// Whether a `$ref` anywhere in this JSON is a `midi+jsonschema://` reference.
    fn points_at_json_schema(&self) -> bool {
        match self {
            header::Json::Object(object) => object.iter().any(|(name, value)| {
                (name == "$ref"
                    && value
                        .as_str()
                        .is_some_and(|uri| uri.starts_with("midi+jsonschema://")))
                    || value.points_at_json_schema()
            }),
            header::Json::Array(items) => items.iter().any(header::Json::points_at_json_schema),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests;
