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

/// One controller of a Channel, an entry of `ChCtrlList` (M2-117 Table 11).
///
/// The list is asked for one Channel, so an entry has no Channel of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct ChCtrlEntry {
    ctrl: ActiveControllerMessage,
    default_cc_map: bool,
}

impl ChCtrlEntry {
    /// Creates an entry for `ctrl`, with `defaultCCMap` off.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::controllers::{
    ///     ActiveControllerMessage, ChCtrlEntry, Controller,
    /// };
    ///
    /// let bend = ActiveControllerMessage::new(Text::new("Bend").unwrap(), Controller::PitchBend);
    /// let entry = ChCtrlEntry::new(bend);
    /// assert!(!entry.default_cc_map());
    /// ```
    #[must_use]
    pub fn new(ctrl: ActiveControllerMessage) -> Self {
        Self {
            ctrl,
            default_cc_map: false,
        }
    }

    /// Creates an entry for a Control Change that follows the Default Control Change Mapping
    /// Profile.
    ///
    /// The Profile is an agreed meaning for the standard controller numbers, and `defaultCCMap`
    /// says this one follows it at Level 1. The controller of `ctrl` is replaced by the Control
    /// Change `index`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::controllers::{
    ///     ActiveControllerMessage, CcIndex, ChCtrlEntry, Controller,
    /// };
    ///
    /// let any = Controller::PitchBend; // replaced
    /// let volume = ActiveControllerMessage::new(Text::new("Volume").unwrap(), any);
    /// let index = CcIndex::Single(ControllerNumber::new(7).unwrap());
    /// let entry = ChCtrlEntry::with_default_cc_map(volume, index);
    /// assert_eq!(entry.ctrl().controller, Controller::ControlChange(index));
    /// ```
    #[must_use]
    pub fn with_default_cc_map(mut ctrl: ActiveControllerMessage, index: CcIndex) -> Self {
        ctrl.controller = Controller::ControlChange(index);
        Self {
            ctrl,
            default_cc_map: true,
        }
    }

    /// Returns the controller.
    #[must_use]
    pub fn ctrl(&self) -> &ActiveControllerMessage {
        &self.ctrl
    }

    /// Returns whether the Control Change follows the Default Control Change Mapping Profile.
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

    /// Creates the list from `entries`, the most important first (M2-117 §3.1.1).
    ///
    /// Entries of the same priority keep the order given, and those with none come last.
    ///
    /// # Errors
    ///
    /// Returns [`ControllerListError`] if a controller is listed twice. It may appear twice only as
    /// one entry for what the device sends and one for what it recognizes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::controllers::{
    ///     ActiveControllerMessage, ChCtrlEntry, Controller,
    /// };
    /// use tutti_midi_ci_pe::resource::list::EntryList;
    ///
    /// let bend = ActiveControllerMessage::new(Text::new("Bend").unwrap(), Controller::PitchBend);
    /// let entry = ChCtrlEntry::new(bend);
    /// assert!(EntryList::try_from(vec![entry.clone()]).is_ok());
    /// assert!(EntryList::try_from(vec![entry.clone(), entry]).is_err());
    /// ```
    fn try_from(entries: Vec<ChCtrlEntry>) -> Result<Self, ControllerListError> {
        ChCtrlEntry::check_unique(&entries)?;
        let mut entries = entries;
        entries.sort_by_key(|entry| entry.ctrl().rank());
        Ok(Self::new(entries))
    }
}

impl EntryList<ChCtrlEntry> {
    /// Returns the entries that a message belongs to, by `ctrlType` and `ctrlIndex` (M2-117 §3.3).
    ///
    /// The list is for one Channel, so pass only that Channel's messages.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::channel_voice::Message as Voice;
    /// use tutti_midi1::{MidiChannel, U7};
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::controllers::{
    ///     ActiveControllerMessage, ChCtrlEntry, Controller,
    /// };
    /// use tutti_midi_ci_pe::resource::list::EntryList;
    /// use tutti_ump::{Address, Group, Message};
    ///
    /// let title = Text::new("Pressure").unwrap();
    /// let ctrl = ActiveControllerMessage::new(title, Controller::ChannelPressure);
    /// let list = EntryList::try_from(vec![ChCtrlEntry::new(ctrl)]).unwrap();
    ///
    /// let group = Group::new(0).unwrap();
    /// let address = Address { group, channel: MidiChannel::new(0).unwrap() };
    /// let pressure = Voice::ChannelPressure(U7::new(90).unwrap());
    /// let message = Message::Midi1ChannelVoice(address, pressure);
    /// assert_eq!(list.matching(&message).count(), 1);
    /// ```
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
