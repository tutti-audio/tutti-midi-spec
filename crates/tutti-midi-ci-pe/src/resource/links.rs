//! Links from one piece of data to another, and the columns of a list on screen (M2-103 §13,
//! §14.5).
//!
//! A *Link* names another Resource that says more about an object. A *Column* says what one column
//! of a table made from a List Resource shows.
//!
//! # Examples
//!
//! A Link to the Programs of a device:
//!
//! ```
//! use tutti_midi_ci_pe::header::ResourceId;
//! use tutti_midi_ci_pe::resource::Defined;
//! use tutti_midi_ci_pe::resource::links::Link;
//!
//! let link = Link::entry(Defined::ProgramList, ResourceId::new("drums").unwrap());
//! assert_eq!(link.res_id.as_ref().map(|id| id.as_str()), Some("drums"));
//! ```

use crate::header;
use crate::header::{PropertyName, ResourceId, ResourceName};
use crate::property;
use crate::property::Conflict;
use crate::property::ExpectedJson;
use crate::property::Fields;
use crate::property::InvalidValueError;
use crate::property::ManufacturerSpecific;
use crate::property::boolean;
use crate::property::text;
use crate::resource;
use alloc::borrow::ToOwned;
use alloc::string::String;

use tutti_midi_derive::{CheckedText, TextEnum};

/// A manufacturer's own Link role: `x-` and a name, at most 32 characters (M2-103 §13).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::links::CustomRole;
///
/// assert!(CustomRole::new("x-preview").is_some());
/// assert!(CustomRole::new("preview").is_none());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = header::TextError, check = check_custom_role)]
pub struct CustomRole(String);

fn check_custom_role(text: &str) -> Result<(), header::TextError> {
    crate::property::chars_between(text, 32)?;
    match text.strip_prefix("x-") {
        Some(rest) if !rest.is_empty() => Ok(()),
        _ => Err(header::TextError::NotPrefixed { prefix: "x-" }),
    }
}

/// A role a peer sent that is neither one of this crate's nor a manufacturer's, such as one from a
/// later version.
///
/// Only what is received holds one, so you cannot write a role of your own without `x-`.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::header::Json;
/// use tutti_midi_ci_pe::property::Data;
/// use tutti_midi_ci_pe::resource::Defined;
/// use tutti_midi_ci_pe::resource::links::LinkRole;
///
/// let text = r#"[{"title":"T","channel":1,"links":[{"resource":"X-A","role":"later"}]}]"#;
/// let json = Json::try_from(text.as_bytes()).unwrap();
/// let Ok(Data::ChannelList(list)) = Data::decode(Defined::ChannelList, &json) else {
///     panic!("a ChannelList");
/// };
/// let role = list.as_slice()[0].links[0].role.as_ref();
/// assert!(matches!(role, Some(LinkRole::Unrecognized(r)) if r.as_str() == "later"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct UnrecognizedRole(String);

impl UnrecognizedRole {
    /// Returns the role's name as it was sent.
    ///
    /// See [`UnrecognizedRole`] for an example.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// How a Link is used (`role`, M2-103 §13.1, M2-117 §3.4.1).
#[derive(Clone, Debug, PartialEq)]
pub enum LinkRole {
    /// `cluster`: the Resource is for the Channels of a Cluster, not only its Basic Channel
    /// (M2-117 §3.4.1).
    Cluster,
    /// `simpleAction`: a button that sends fixed data to a Resource (§13.1.1).
    SimpleAction(SimpleAction),
    /// `selectorAction`: a choice from a List Resource that sets another Resource (§13.1.2).
    SelectorAction(SelectorAction),
    /// The manufacturer's own role (§13).
    Custom(CustomRole),
    /// A role from a peer that this crate does not know.
    Unrecognized(UnrecognizedRole),
}

/// Which buttons a confirmation box has (`confirmType`, M2-103 Table 68).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum ConfirmType {
    /// `okcancel`: OK and Cancel.
    #[text("okcancel")]
    OkCancel,
    /// `yesno`: Yes and No.
    #[text("yesno")]
    YesNo,
}

/// The icon of a confirmation box (`confirmIcon`, M2-103 Table 68).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum ConfirmIcon {
    /// `exclamation`: an exclamation mark.
    #[text("exclamation")]
    Exclamation,
    /// `warning`: a warning sign.
    #[text("warning")]
    Warning,
    /// `information`: an information sign.
    #[text("information")]
    Information,
    /// `question`: a question mark.
    #[text("question")]
    Question,
}

/// A question to ask the user before an action is done (M2-103 Table 68).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Confirmation {
    /// The message to show (`confirmMsg`).
    pub confirm_msg: String,
    /// Its buttons (`confirmType`).
    pub confirm_type: Option<ConfirmType>,
    /// Its icon (`confirmIcon`).
    pub confirm_icon: Option<ConfirmIcon>,
}

/// A button: the user presses it, and the Initiator sets the linked Resource to `propData`
/// (M2-103 §13.1.1, Table 68).
///
/// # Examples
///
/// A Program with a button that turns local control off:
///
/// ```
/// use tutti_midi_ci_pe::header::Json;
/// use tutti_midi_ci_pe::property::Data;
/// use tutti_midi_ci_pe::resource::Defined;
/// use tutti_midi_ci_pe::resource::links::LinkRole;
///
/// let text = br#"[{"title":"Solo","bankPC":[0,0,0],"links":[
///     {"resource":"LocalOn","role":"simpleAction","propData":false}]}]"#;
/// let json = Json::try_from(text.as_slice()).unwrap();
/// let Data::ProgramList(list) = Data::decode(Defined::ProgramList, &json).unwrap() else {
///     unreachable!()
/// };
/// let Some(LinkRole::SimpleAction(button)) = &list.as_slice()[0].links[0].role else {
///     unreachable!()
/// };
/// assert_eq!(button.prop_data, Json::Bool(false));
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct SimpleAction {
    /// The data to set, shaped as the Resource's schema says (`propData`, required).
    pub prop_data: header::Json,
    /// The question to ask first, if any.
    pub confirmation: Option<Confirmation>,
}

/// A chooser: the user picks an entry of the linked list, and the Initiator sets another Resource
/// with one of that entry's properties (M2-103 §13.1.2, Table 72).
#[derive(Clone, Debug, PartialEq)]
pub struct SelectorAction {
    /// The Resource to set (`actionResource`, required).
    pub action_resource: resource::Resource,
    /// Which entry of it (`actionResId`).
    pub action_res_id: Option<ResourceId>,
    /// The property of the chosen entry whose value is the data to set (`selectedProperty`,
    /// required).
    pub selected_property: PropertyName,
}

impl SelectorAction {
    /// Returns the data to set for the chosen list entry, or `None` if it lacks the property.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::{Json, Object, PropertyName};
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::links::SelectorAction;
    ///
    /// let action = SelectorAction {
    ///     action_resource: Defined::CurrentMode.into(),
    ///     action_res_id: None,
    ///     selected_property: PropertyName::new("modeId").unwrap(),
    /// };
    /// let mut entry = Object::new();
    /// entry.insert("modeId", "multi".into());
    /// assert_eq!(action.selection(&entry), Some(&Json::from("multi")));
    /// assert_eq!(action.selection(&Object::new()), None);
    /// ```
    #[must_use]
    pub fn selection<'a>(&self, entry: &'a header::Object) -> Option<&'a header::Json> {
        entry.get(self.selected_property.as_str())
    }
}

/// A pointer to a Resource, and maybe one entry of it, that says more about an object
/// (M2-103 Table 64).
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// The Resource linked to (`resource`).
    pub resource: resource::Resource,
    /// The entry of the Resource (`resId`).
    pub res_id: Option<ResourceId>,
    /// The heading of the column.
    pub title: Option<String>,
    /// How the Link is used (`role`).
    pub role: Option<LinkRole>,
    /// The manufacturer's own properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl Link {
    /// Creates a Link to `resource` with nothing else set.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::links::Link;
    ///
    /// let link = Link::new(Defined::ChCtrlList);
    /// assert_eq!(link.resource, Defined::ChCtrlList);
    /// assert!(link.res_id.is_none() && link.role.is_none());
    /// ```
    #[must_use]
    pub fn new(resource: impl Into<resource::Resource>) -> Self {
        Self {
            resource: resource.into(),
            res_id: None,
            title: None,
            role: None,
            manufacturer_specific: ManufacturerSpecific::default(),
        }
    }

    /// Creates a Link to the entry `res_id` of `resource`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::header::ResourceId;
    /// use tutti_midi_ci_pe::resource::Defined;
    /// use tutti_midi_ci_pe::resource::links::Link;
    ///
    /// let id = ResourceId::new("fullState").unwrap();
    /// let link = Link::entry(Defined::State, id.clone());
    /// assert_eq!(link.res_id, Some(id));
    /// ```
    #[must_use]
    pub fn entry(resource: impl Into<resource::Resource>, res_id: ResourceId) -> Self {
        Self {
            res_id: Some(res_id),
            ..Self::new(resource)
        }
    }

    pub(crate) fn to_json(&self) -> header::Json {
        let mut object = header::Object::new();
        object.insert("resource", self.resource.as_str().into());
        if let Some(id) = &self.res_id {
            object.insert("resId", id.as_str().into());
        }
        if let Some(title) = &self.title {
            object.insert("title", title.as_str().into());
        }
        match &self.role {
            None => {}
            Some(LinkRole::Cluster) => object.insert("role", "cluster".into()),
            Some(LinkRole::Custom(name)) => object.insert("role", name.as_str().into()),
            Some(LinkRole::Unrecognized(name)) => object.insert("role", name.as_str().into()),
            Some(LinkRole::SimpleAction(action)) => {
                object.insert("role", "simpleAction".into());
                object.insert("propData", action.prop_data.clone());
                if let Some(c) = &action.confirmation {
                    object.insert("confirmMsg", c.confirm_msg.as_str().into());
                    if let Some(kind) = c.confirm_type {
                        object.insert("confirmType", kind.as_str().into());
                    }
                    if let Some(icon) = c.confirm_icon {
                        object.insert("confirmIcon", icon.as_str().into());
                    }
                }
            }
            Some(LinkRole::SelectorAction(action)) => {
                object.insert("role", "selectorAction".into());
                object.insert("actionResource", action.action_resource.as_str().into());
                if let Some(id) = &action.action_res_id {
                    object.insert("actionResId", id.as_str().into());
                }
                object.insert("selectedProperty", action.selected_property.as_str().into());
            }
        }
        self.manufacturer_specific.write(&mut object);
        header::Json::Object(object)
    }

    pub(crate) fn from_json(json: &header::Json) -> Result<Self, property::Error> {
        let mut f = Fields::new(json, "link")?;
        let name = f
            .required("resource", ExpectedJson::String, text)?
            .to_owned();
        let resource = ResourceName::try_from(name)
            .map(|n| resource::Resource::from_name(&n))
            .map_err(|e| f.invalid("resource", e))?;
        let res_id = f
            .optional("resId", ExpectedJson::String, text)?
            .map(|t| ResourceId::try_from(t).map_err(|e| f.invalid("resId", e)))
            .transpose()?;
        let title = f.optional("title", ExpectedJson::String, |j| {
            text(j).map(str::to_owned)
        })?;
        let role_text = f.optional("role", ExpectedJson::String, |j| text(j).map(str::to_owned))?;
        let role = match role_text.as_deref() {
            None => None,
            Some("cluster") => Some(LinkRole::Cluster),
            Some("simpleAction") => Some(LinkRole::SimpleAction(read_simple(&mut f)?)),
            Some("selectorAction") => {
                // The options of a selector are a List Resource (§13.1.2).
                if !resource.is_list() {
                    return Err(f.invalid("resource", InvalidValueError::NotAListResource));
                }
                Some(LinkRole::SelectorAction(read_selector(&mut f)?))
            }
            Some(other) if other.starts_with("x-") => Some(LinkRole::Custom(
                CustomRole::try_from(other).map_err(|error| f.invalid("role", error))?,
            )),
            Some(other) => {
                crate::property::chars_between(other, 32)
                    .map_err(|error| f.invalid("role", error))?;
                Some(LinkRole::Unrecognized(UnrecognizedRole(other.to_owned())))
            }
        };
        Ok(Self {
            resource,
            res_id,
            title,
            role,
            manufacturer_specific: f.finish()?,
        })
    }
}

fn read_simple(f: &mut Fields<'_>) -> Result<SimpleAction, property::Error> {
    let prop_data = f.required("propData", ExpectedJson::Any, |j| Some(j.clone()))?;
    let message = f.optional("confirmMsg", ExpectedJson::String, |j| {
        text(j).map(str::to_owned)
    })?;
    let kind = f
        .optional("confirmType", ExpectedJson::String, text)?
        .map(|t| ConfirmType::try_from(t).map_err(|e| f.invalid("confirmType", e)))
        .transpose()?;
    let icon = f
        .optional("confirmIcon", ExpectedJson::String, text)?
        .map(|t| ConfirmIcon::try_from(t).map_err(|e| f.invalid("confirmIcon", e)))
        .transpose()?;
    let confirmation = match (message, kind, icon) {
        (Some(message), kind, icon) => Some(Confirmation {
            confirm_msg: message,
            confirm_type: kind,
            confirm_icon: icon,
        }),
        (None, None, None) => None,
        (None, _, _) => return Err(f.fail("confirmMsg", property::ValueError::Missing)),
    };
    Ok(SimpleAction {
        prop_data,
        confirmation,
    })
}

fn read_selector(f: &mut Fields<'_>) -> Result<SelectorAction, property::Error> {
    let action = f
        .required("actionResource", ExpectedJson::String, text)?
        .to_owned();
    let action_resource = ResourceName::try_from(action)
        .map(|n| resource::Resource::from_name(&n))
        .map_err(|e| f.invalid("actionResource", e))?;
    let action_res_id = f
        .optional("actionResId", ExpectedJson::String, text)?
        .map(|t| ResourceId::try_from(t).map_err(|e| f.invalid("actionResId", e)))
        .transpose()?;
    let selected = f
        .required("selectedProperty", ExpectedJson::String, text)?
        .to_owned();
    let selected_property =
        PropertyName::try_from(selected).map_err(|e| f.invalid("selectedProperty", e))?;
    Ok(SelectorAction {
        action_resource,
        action_res_id,
        selected_property,
    })
}

/// What a column shows (M2-103 §14.5).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ColumnSource {
    /// `property`: one property of each object in the list.
    Property(PropertyName),
    /// `link`: each object's Link to this Resource.
    Link(resource::Resource),
}

/// One column of the table made from a List Resource (`columns`, M2-103 Table 80).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::header::Json;
/// use tutti_midi_ci_pe::property::Data;
/// use tutti_midi_ci_pe::resource::Defined;
///
/// let text = br#"[{"resource":"ModeList","columns":[{"property":"title","title":"Name"}]}]"#;
/// let json = Json::try_from(text.as_slice()).unwrap();
/// let Data::ResourceList(list) = Data::decode(Defined::ResourceList, &json).unwrap() else {
///     unreachable!()
/// };
/// let column = &list.entry(&Defined::ModeList).unwrap().columns()[0];
/// assert_eq!(column.title.as_deref(), Some("Name"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Column {
    /// What the column shows.
    pub source: ColumnSource,
    /// The heading of the Column.
    pub title: Option<String>,
}

impl Column {
    pub(crate) fn to_json(&self) -> header::Json {
        let mut object = header::Object::new();
        match &self.source {
            ColumnSource::Property(name) => object.insert("property", name.as_str().into()),
            ColumnSource::Link(resource) => object.insert("link", resource.as_str().into()),
        }
        if let Some(title) = &self.title {
            object.insert("title", title.as_str().into());
        }
        header::Json::Object(object)
    }

    pub(crate) fn from_json(json: &header::Json) -> Result<Self, property::Error> {
        let mut f = Fields::new(json, "column")?;
        let property = f
            .optional("property", ExpectedJson::String, text)?
            .map(str::to_owned);
        let link = f
            .optional("link", ExpectedJson::String, text)?
            .map(str::to_owned);
        let title = f.optional("title", ExpectedJson::String, |j| {
            text(j).map(str::to_owned)
        })?;
        let source = match (property, link) {
            (Some(p), None) => PropertyName::try_from(p)
                .map(ColumnSource::Property)
                .map_err(|e| f.invalid("property", e))?,
            (None, Some(l)) => ResourceName::try_from(l)
                .map(|n| ColumnSource::Link(resource::Resource::from_name(&n)))
                .map_err(|e| f.invalid("link", e))?,
            (None, None) => return Err(f.fail("property", property::ValueError::Missing)),
            (Some(_), Some(_)) => {
                return Err(f.fail("link", property::ValueError::Conflicts(Conflict::Property)));
            }
        };
        // The properties a later version adds are dropped.
        f.finish()?;
        Ok(Self { source, title })
    }
}

/// A `bool` property that has a default, written only when it differs.
pub(crate) fn flag(
    fields: &mut Fields<'_>,
    name: &'static str,
    default: bool,
) -> Result<bool, property::Error> {
    Ok(fields
        .optional(name, ExpectedJson::Boolean, boolean)?
        .unwrap_or(default))
}

#[cfg(test)]
mod tests;
