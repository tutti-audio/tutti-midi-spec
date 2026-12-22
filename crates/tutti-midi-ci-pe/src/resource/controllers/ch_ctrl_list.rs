use super::{ActiveControllerMessage, CcIndex, Controller, ControllerListError, check_unique};
use alloc::vec::Vec;

use crate::header;
use crate::property;
use crate::property::ExpectedJson;
use crate::property::Fields;
use crate::property::InvalidValueError;
use crate::property::Path;
use crate::property::boolean;
use crate::resource::Defined;
use crate::resource::list::{EntryList, ListEntry};
use tutti_ump::Message;

/// An entry of ChCtrlList: a controller of the Channel the list was asked for
/// (M2-117 Table 11).
#[derive(Clone, Debug, PartialEq)]
pub struct ChCtrlEntry {
    ctrl: ActiveControllerMessage,
    default_cc_map: bool,
}

impl ChCtrlEntry {
    /// An entry with `defaultCCMap` false.
    #[must_use]
    pub fn new(ctrl: ActiveControllerMessage) -> Self {
        Self {
            ctrl,
            default_cc_map: false,
        }
    }

    /// An entry whose Control Change follows the Default Control Change Mapping
    /// Profile, Level 1 (`defaultCCMap`): `ctrl` with its controller set to the
    /// Control Change `index`.
    #[must_use]
    pub fn with_default_cc_map(mut ctrl: ActiveControllerMessage, index: CcIndex) -> Self {
        ctrl.controller = Controller::ControlChange(index);
        Self {
            ctrl,
            default_cc_map: true,
        }
    }

    /// The controller.
    #[must_use]
    pub fn ctrl(&self) -> &ActiveControllerMessage {
        &self.ctrl
    }

    /// Whether the Control Change follows the Default Control Change Mapping
    /// Profile.
    #[must_use]
    pub fn default_cc_map(&self) -> bool {
        self.default_cc_map
    }
}

impl ChCtrlEntry {
    fn check_unique(entries: &[Self]) -> Result<(), ControllerListError> {
        check_unique(entries.iter().map(|e| (e.ctrl.controller, None, &e.ctrl)))
    }
}

/// The Property Data of ChCtrlList (M2-117 §3).
impl TryFrom<Vec<ChCtrlEntry>> for EntryList<ChCtrlEntry> {
    type Error = ControllerListError;

    /// The list of `entries`.
    ///
    /// # Errors
    ///
    /// [`ControllerListError`] as for [`EntryList<AllCtrlEntry>`](EntryList)'s `TryFrom`.
    fn try_from(entries: Vec<ChCtrlEntry>) -> Result<Self, ControllerListError> {
        ChCtrlEntry::check_unique(&entries)?;
        Ok(Self::new(entries))
    }
}

impl EntryList<ChCtrlEntry> {
    /// The entries a message of a MIDI Message Report is a message of, by `ctrlType`
    /// and `ctrlIndex` (M2-117 §3.3). The list is the controllers of one Channel, so
    /// the caller has taken only that Channel's messages.
    pub fn matching<'a>(
        &'a self,
        message: &'a Message,
    ) -> impl Iterator<Item = &'a ChCtrlEntry> + 'a {
        self.as_slice()
            .iter()
            .filter(move |e| e.ctrl.controller.covers(message))
    }
}

impl ListEntry for ChCtrlEntry {
    const RESOURCE: Defined = Defined::ChCtrlList;

    fn wrap(list: EntryList<Self>) -> property::Data {
        property::Data::ChCtrlList(list)
    }

    fn to_json(&self) -> header::Json {
        let mut o = header::Object::new();
        self.ctrl.write(&mut o);
        if self.default_cc_map {
            o.insert("defaultCCMap", true.into());
        }
        header::Json::Object(o)
    }

    fn from_json(json: &header::Json) -> Result<Self, property::Error> {
        let mut f = Fields::new(json, "ChCtrlList entry")?;
        let mut ctrl = ActiveControllerMessage::read(&mut f)?;
        let map = f
            .optional("defaultCCMap", ExpectedJson::Boolean, boolean)?
            .unwrap_or(false);
        ctrl.manufacturer_specific = f.finish()?;
        if !map {
            return Ok(Self::new(ctrl));
        }
        match ctrl.controller {
            Controller::ControlChange(index) => Ok(Self::with_default_cc_map(ctrl, index)),
            _ => Err(property::Error::new(
                Path::new("ChCtrlList entry").property("defaultCCMap"),
                property::ValueError::NotValid(InvalidValueError::NotControlChange),
            )),
        }
    }

    fn check_list(entries: &[Self]) -> Result<(), property::Error> {
        Self::check_unique(entries).map_err(|e| {
            property::Error::new("ChCtrlList", property::ValueError::NotValid(e.into()))
        })
    }
}
