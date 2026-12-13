use super::{CcIndex, ControllerListError, PeController, PeCtrl, check_unique};

use crate::ExpectedJson;
use crate::data::PeData;
use crate::fields::{Fields, InvalidValueError, PeDataError, PeDataValueError, Place, boolean};
use crate::kind::StandardResource;
use crate::resource::list::{EntryList, ListEntry};
use tutti_midi_ci::{PeJson, PeObject};
use tutti_ump::Message;

/// An entry of ChCtrlList: a controller of the Channel the list was asked for
/// (M2-117 Table 11).
#[derive(Clone, Debug, PartialEq)]
pub struct PeChCtrlEntry {
    ctrl: PeCtrl,
    default_cc_map: bool,
}

impl PeChCtrlEntry {
    /// An entry with `defaultCCMap` false.
    #[must_use]
    pub fn new(ctrl: PeCtrl) -> Self {
        Self {
            ctrl,
            default_cc_map: false,
        }
    }

    /// An entry whose Control Change follows the Default Control Change Mapping
    /// Profile, Level 1 (`defaultCCMap`): `ctrl` with its controller set to the
    /// Control Change `index`.
    #[must_use]
    pub fn with_default_cc_map(mut ctrl: PeCtrl, index: CcIndex) -> Self {
        ctrl.controller = PeController::ControlChange(index);
        Self {
            ctrl,
            default_cc_map: true,
        }
    }

    /// The controller.
    #[must_use]
    pub fn ctrl(&self) -> &PeCtrl {
        &self.ctrl
    }

    /// Whether the Control Change follows the Default Control Change Mapping
    /// Profile.
    #[must_use]
    pub fn default_cc_map(&self) -> bool {
        self.default_cc_map
    }
}

impl PeChCtrlEntry {
    fn check_unique(entries: &[Self]) -> Result<(), ControllerListError> {
        check_unique(entries.iter().map(|e| (e.ctrl.controller, None, &e.ctrl)))
    }
}

/// The Property Data of ChCtrlList (M2-117 §3).
impl TryFrom<Vec<PeChCtrlEntry>> for EntryList<PeChCtrlEntry> {
    type Error = ControllerListError;

    /// The list of `entries`.
    ///
    /// # Errors
    ///
    /// [`ControllerListError`] as for [`EntryList<PeAllCtrlEntry>`](EntryList)'s `TryFrom`.
    fn try_from(entries: Vec<PeChCtrlEntry>) -> Result<Self, ControllerListError> {
        PeChCtrlEntry::check_unique(&entries)?;
        Ok(Self::new(entries))
    }
}

impl EntryList<PeChCtrlEntry> {
    /// The entries a message of a MIDI Message Report is a message of, by `ctrlType`
    /// and `ctrlIndex` (M2-117 §3.3). The list is the controllers of one Channel, so
    /// the caller has taken only that Channel's messages.
    pub fn matching<'a>(
        &'a self,
        message: &'a Message,
    ) -> impl Iterator<Item = &'a PeChCtrlEntry> + 'a {
        self.as_slice()
            .iter()
            .filter(move |e| e.ctrl.controller.covers(message))
    }
}

impl ListEntry for PeChCtrlEntry {
    const RESOURCE: StandardResource = StandardResource::ChCtrlList;

    fn wrap(list: EntryList<Self>) -> PeData {
        PeData::ChCtrlList(list)
    }

    fn to_json(&self) -> PeJson {
        let mut o = PeObject::new();
        self.ctrl.write(&mut o);
        if self.default_cc_map {
            o.insert("defaultCCMap", true.into());
        }
        PeJson::Object(o)
    }

    fn from_json(json: &PeJson) -> Result<Self, PeDataError> {
        let mut f = Fields::new(json, "ChCtrlList entry")?;
        let mut ctrl = PeCtrl::read(&mut f)?;
        let map = f
            .optional("defaultCCMap", ExpectedJson::Boolean, boolean)?
            .unwrap_or(false);
        ctrl.extensions = f.finish()?;
        if !map {
            return Ok(Self::new(ctrl));
        }
        match ctrl.controller {
            PeController::ControlChange(index) => Ok(Self::with_default_cc_map(ctrl, index)),
            _ => Err(PeDataError::new(
                Place::of("ChCtrlList entry").property("defaultCCMap"),
                PeDataValueError::NotValid(InvalidValueError::NotControlChange),
            )),
        }
    }

    fn check_list(entries: &[Self]) -> Result<(), PeDataError> {
        Self::check_unique(entries)
            .map_err(|e| PeDataError::new("ChCtrlList", PeDataValueError::NotValid(e.into())))
    }
}
