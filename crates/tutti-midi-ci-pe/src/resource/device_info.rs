//! The `DeviceInfo` Resource: who made a device and what it is (M2-105 §3).
//!
//! # Examples
//!
//! Reading what a device says about itself:
//!
//! ```
//! use tutti_midi_ci_pe::header::Json;
//! use tutti_midi_ci_pe::property::Data;
//! use tutti_midi_ci_pe::resource::Defined;
//!
//! let text = br#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[48,0],
//!     "versionId":[0,0,1,0],"manufacturer":"Acme","family":"Synths","model":"One",
//!     "version":"1.0"}"#;
//! let json = Json::try_from(text.as_slice()).unwrap();
//! let Data::DeviceInfo(info) = Data::decode(Defined::DeviceInfo, &json).unwrap() else {
//!     unreachable!()
//! };
//! assert_eq!(info.model.as_str(), "One");
//! assert_eq!(info.serial_number, None);
//! ```

use crate::property;
use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;
use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{U7, U14};

use tutti_midi1::{device_inquiry::IdentityReply, device_inquiry::SoftwareRevisionLevel};

use crate::header;
use crate::property::ExpectedJson;
use crate::property::Fields;
use crate::property::ManufacturerSpecific;
use crate::property::ints;
use crate::property::list;
use crate::property::required_text;
use crate::property::text;
use crate::property::u7_array;
use crate::resource::links;

/// Who a device is: the data of `DeviceInfo` (M2-105 Table 5).
///
/// The number ids are the ones MIDI-CI Discovery sends, and they shall match them (§3.2). Compare
/// [`identity`](Self::identity) with the Discovery Reply to check. See the
/// [module example](self) for reading one.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    /// The manufacturer, family, model and version numbers.
    pub identity: IdentityReply,
    /// The name of the manufacturer (`manufacturer`).
    pub manufacturer: property::Text,
    /// The name of the product family (`family`).
    pub family: property::Text,
    /// The name of the model (`model`).
    pub model: property::Text,
    /// The version, a string the manufacturer chooses (`version`).
    pub version: property::Text,
    /// A unique serial number, if the device has one (`serialNumber`).
    pub serial_number: Option<String>,
    /// Links to Resources that affect the whole device (`links`, §3.3).
    pub links: Vec<links::Link>,
    /// The manufacturer's own properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl Info {
    /// Creates the required Properties, with no serial number and no Links.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::device_info::Info;
    /// # use tutti_midi1::device_inquiry::{IdentityReply, SoftwareRevisionLevel};
    /// # use tutti_midi1::sysex::ManufacturerId;
    /// # use tutti_midi1::{U7, U14};
    /// # let zero = U7::MIN;
    /// # let identity = IdentityReply {
    /// #     manufacturer: ManufacturerId::try_from([U7::new(0x7D).unwrap(), zero, zero]).unwrap(),
    /// #     family_code: U14::MIN,
    /// #     family_member_code: U14::MIN,
    /// #     software_revision_level: SoftwareRevisionLevel::from([zero; 4]),
    /// # };
    ///
    /// let text = |text: &str| Text::try_from(text).unwrap();
    /// let info = Info::new(identity, text("Acme"), text("Organs"), text("One"), text("1.0"));
    /// assert_eq!(info.identity, identity);
    /// assert!(info.serial_number.is_none());
    /// ```
    #[must_use]
    pub fn new(
        identity: IdentityReply,
        manufacturer: property::Text,
        family: property::Text,
        model: property::Text,
        version: property::Text,
    ) -> Self {
        Self {
            identity,
            manufacturer,
            family,
            model,
            version,
            serial_number: None,
            links: Vec::new(),
            manufacturer_specific: ManufacturerSpecific::default(),
        }
    }

    pub(crate) fn to_json(&self) -> header::Json {
        let id = &self.identity;
        let mut o = header::Object::new();
        o.insert(
            "manufacturerId",
            ints(&id.manufacturer.to_bytes().map(U7::get)),
        );
        o.insert("manufacturer", self.manufacturer.as_str().into());
        o.insert("familyId", ints(&id.family_code.to_le_bytes()));
        o.insert("family", self.family.as_str().into());
        o.insert("modelId", ints(&id.family_member_code.to_le_bytes()));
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

    pub(crate) fn from_json(json: &header::Json) -> Result<Self, property::Error> {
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
                family_code: U14::from_msb_lsb(family[1], family[0]),
                family_member_code: U14::from_msb_lsb(model[1], model[0]),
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

#[cfg(test)]
mod tests;
