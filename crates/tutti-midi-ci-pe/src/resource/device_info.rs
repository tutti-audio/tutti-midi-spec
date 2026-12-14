//! The Property Data of the DeviceInfo Resource, which says who made the device and what it is,
//! and of the JSONSchema Resource (M2-105 sections 3 and 5).

use tutti_midi1::U7;
use tutti_midi1::sysex::ManufacturerId;

use tutti_midi1::{device_inquiry::IdentityReply, device_inquiry::SoftwareRevisionLevel};

use crate::ExpectedJson;
use crate::fields::{
    self, Fields, ManufacturerSpecific, ints, list, required_text, text, u7_array,
};
use crate::header;
use crate::resource::links;

/// The Property Data of DeviceInfo: who the device is (M2-105 Table 5).
///
/// The ids are the ones Discovery carries, and shall match them (§3.2), which
/// [`identity`](Self::identity) lets a caller check against the Discovery Reply.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    /// The manufacturer, family, model and version ids.
    pub identity: IdentityReply,
    /// The name of the manufacturer.
    pub manufacturer: fields::Text,
    /// The name of the product family.
    pub family: fields::Text,
    /// The name of the model.
    pub model: fields::Text,
    /// The version, a string the manufacturer defines.
    pub version: fields::Text,
    /// A unique serial number, when the device has one.
    pub serial_number: Option<String>,
    /// Links to the Resources that affect the whole device (§3.3).
    pub links: Vec<links::Link>,
    /// The manufacturer-specific properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl Info {
    pub(crate) fn to_json(&self) -> header::Json {
        let id = &self.identity;
        let mut o = header::Object::new();
        o.insert(
            "manufacturerId",
            ints(&id.manufacturer.to_bytes().map(U7::get)),
        );
        o.insert("manufacturer", self.manufacturer.as_str().into());
        o.insert("familyId", ints(&id.family_code.map(U7::get)));
        o.insert("family", self.family.as_str().into());
        o.insert("modelId", ints(&id.family_member_code.map(U7::get)));
        o.insert("model", self.model.as_str().into());
        o.insert(
            "versionId",
            ints(&id.software_revision_level.get().map(U7::get)),
        );
        o.insert("version", self.version.as_str().into());
        if let Some(serial) = &self.serial_number {
            o.insert("serialNumber", serial.as_str().into());
        }
        if !self.links.is_empty() {
            o.insert(
                "links",
                header::Json::Array(self.links.iter().map(links::Link::to_json).collect()),
            );
        }
        self.manufacturer_specific.write(&mut o);
        header::Json::Object(o)
    }

    pub(crate) fn from_json(json: &header::Json) -> Result<Self, fields::DataError> {
        let mut f = Fields::new(json, "DeviceInfo")?;
        let manufacturer_id =
            f.required("manufacturerId", ExpectedJson::DataBytes(3), u7_array::<3>)?;
        let manufacturer = ManufacturerId::try_from(manufacturer_id)
            .map_err(|e| f.invalid("manufacturerId", e))?;
        let family = f.required("familyId", ExpectedJson::DataBytes(2), u7_array::<2>)?;
        let model = f.required("modelId", ExpectedJson::DataBytes(2), u7_array::<2>)?;
        let revision = f.required("versionId", ExpectedJson::DataBytes(4), u7_array::<4>)?;
        let manufacturer_name = required_text(&mut f, "manufacturer")?;
        let family_name = required_text(&mut f, "family")?;
        let model_name = required_text(&mut f, "model")?;
        let version = required_text(&mut f, "version")?;
        let serial_number = f.optional("serialNumber", ExpectedJson::String, |j| {
            text(j).map(str::to_owned)
        })?;
        let links = list(&mut f, "links", |j| {
            links::Link::from_json(j).map_err(|e| e.fault)
        })?;
        Ok(Self {
            identity: IdentityReply {
                manufacturer,
                family_code: family,
                family_member_code: model,
                software_revision_level: SoftwareRevisionLevel::from(revision),
            },
            manufacturer: manufacturer_name,
            family: family_name,
            model: model_name,
            version,
            serial_number,
            links,
            manufacturer_specific: f.finish_unrestricted()?,
        })
    }
}

/// The Property Data of JSONSchema: a JSON Schema, an object (M2-105 §5).
#[derive(Clone, Debug, PartialEq)]
pub struct Schema(header::Object);

impl Schema {
    /// The schema `json` is, or `None` unless it is an object.
    #[must_use]
    pub fn new(json: header::Json) -> Option<Self> {
        match json {
            header::Json::Object(object) => Some(Self(object)),
            _ => None,
        }
    }

    /// The schema.
    #[must_use]
    pub fn as_object(&self) -> &header::Object {
        &self.0
    }

    pub(crate) fn to_json(&self) -> header::Json {
        header::Json::Object(self.0.clone())
    }

    pub(crate) fn from_json(json: &header::Json) -> Result<Self, fields::DataError> {
        Self::new(json.clone())
            .ok_or_else(|| fields::DataError::new("JSONSchema", fields::ValueError::NotAnObject))
    }
}

#[cfg(test)]
mod tests;
