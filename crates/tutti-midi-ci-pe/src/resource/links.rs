//! The Links and the Columns of a Resource's Property Data (M2-103 §13, §14.5).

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

/// The name of a Link role this crate has no type for: 1 to 32 characters
/// (M2-103 Table 64).
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = header::TextError, check = |t| crate::property::chars_between(t, 32))]
pub struct RoleName(String);

/// How a Link is used (`role`, M2-103 §13.1, M2-117 §3.4.1).
#[derive(Clone, Debug, PartialEq)]
pub enum LinkRole {
    /// `cluster`: the linked Resource is for the Channels of a Cluster, not its
    /// Basic Channel (M2-117 §3.4.1).
    Cluster,
    /// `simpleAction`: a button that Sets a Resource with fixed data (§13.1.1).
    SimpleAction(SimpleAction),
    /// `selectorAction`: a choice from a List Resource that Sets a Resource
    /// (§13.1.2).
    SelectorAction(SelectorAction),
    /// Any other role: one a later version defines, or the manufacturer's own
    /// `x-` role (§13).
    Other(RoleName),
}

/// The kind of confirmation box of an Action (`confirmType`, M2-103 Table 68).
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
    /// `exclamation`: an exclamation mark icon.
    #[text("exclamation")]
    Exclamation,
    /// `warning`: a warning sign icon.
    #[text("warning")]
    Warning,
    /// `information`: an information sign icon.
    #[text("information")]
    Information,
    /// `question`: a question mark icon.
    #[text("question")]
    Question,
}

/// A question put to the user before an Action is done (M2-103 Table 68).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Confirmation {
    /// The message of the box (`confirmMsg`).
    pub confirm_msg: String,
    /// Its buttons (`confirmType`).
    pub confirm_type: Option<ConfirmType>,
    /// Its icon (`confirmIcon`).
    pub confirm_icon: Option<ConfirmIcon>,
}

/// A `simpleAction` Link: the user triggers it, and the Initiator Sets the
/// Resource of the Link with `propData` (M2-103 §13.1.1, Table 68).
#[derive(Clone, Debug, PartialEq)]
pub struct SimpleAction {
    /// The Property Data to Set, which matches the schema of the Resource
    /// (`propData`, required).
    pub prop_data: header::Json,
    /// The question to ask first, if any.
    pub confirmation: Option<Confirmation>,
}

/// A `selectorAction` Link: the user picks an entry of the List Resource of the
/// Link, and the Initiator Sets the action Resource with one of its properties
/// (M2-103 §13.1.2, Table 72).
#[derive(Clone, Debug, PartialEq)]
pub struct SelectorAction {
    /// The Resource to Set (`actionResource`, required).
    pub action_resource: resource::Resource,
    /// The entry of it (`actionResId`).
    pub action_res_id: Option<ResourceId>,
    /// The property of the chosen entry that is the Property Data to Set
    /// (`selectedProperty`, required).
    pub selected_property: PropertyName,
}

impl SelectorAction {
    /// The Property Data to Set for the entry of the List Resource the user chose,
    /// or `None` when the entry lacks the property.
    #[must_use]
    pub fn selection<'a>(&self, entry: &'a header::Object) -> Option<&'a header::Json> {
        entry.get(self.selected_property.as_str())
    }
}

/// A Link: the Resource, and the entry of it, that gives more about the object
/// the Link is in (M2-103 Table 64).
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// The Resource linked to.
    pub resource: resource::Resource,
    /// The entry of the Resource (`resId`).
    pub res_id: Option<ResourceId>,
    /// The text to show for the Link.
    pub title: Option<String>,
    /// How the Link is used.
    pub role: Option<LinkRole>,
    /// The manufacturer-specific properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl Link {
    /// Creates a Link to `resource` with no other property.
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

    /// The Link to the entry `res_id` of `resource`.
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
            Some(LinkRole::Other(name)) => object.insert("role", name.as_str().into()),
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
            Some(other) => Some(LinkRole::Other(
                RoleName::try_from(other).map_err(|e| f.invalid("role", e))?,
            )),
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

/// What a Column of a table shows (M2-103 §14.5).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ColumnSource {
    /// `property`: a property of each object of the List Resource.
    Property(PropertyName),
    /// `link`: the Link to this Resource of each object.
    Link(resource::Resource),
}

/// A Column of the table a List Resource describes (`columns`, M2-103 Table 80).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Column {
    /// What the Column shows.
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
