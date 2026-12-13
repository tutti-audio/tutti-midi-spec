use super::{ControllerListError, PeCtrl, check_unique};

use crate::data::PeData;
use crate::fields::{Fields, PeChannel, PeDataError, PeDataValueError};
use crate::kind::StandardResource;
use crate::resource::channels::channel;
use crate::resource::list::{EntryList, ListEntry};
use tutti_midi_ci::{PeJson, PeObject};
use tutti_ump::{Message, MidiGroup};

/// An entry of AllCtrlList: a controller of one Channel (M2-117 Table 5).
#[derive(Clone, Debug, PartialEq)]
pub struct PeAllCtrlEntry {
    /// The Channel of the Function Block it is on.
    pub channel: PeChannel,
    /// The controller.
    pub ctrl: PeCtrl,
}

impl PeAllCtrlEntry {
    fn check_unique(entries: &[Self]) -> Result<(), ControllerListError> {
        check_unique(
            entries
                .iter()
                .map(|e| (e.ctrl.controller, Some(e.channel), &e.ctrl)),
        )
    }
}

/// The Property Data of AllCtrlList (M2-117 §2).
impl TryFrom<Vec<PeAllCtrlEntry>> for EntryList<PeAllCtrlEntry> {
    type Error = ControllerListError;

    /// The list of `entries`.
    ///
    /// # Errors
    ///
    /// [`ControllerListError`] for a controller listed twice, other than once for what it
    /// sends and once for what it recognizes.
    fn try_from(entries: Vec<PeAllCtrlEntry>) -> Result<Self, ControllerListError> {
        PeAllCtrlEntry::check_unique(&entries)?;
        Ok(Self::new(entries))
    }
}

impl EntryList<PeAllCtrlEntry> {
    /// The entries a message of a MIDI Message Report is a message of: those of its
    /// Channel and of its controller by `ctrlType` and `ctrlIndex` (M2-117 §2.3). An
    /// entry for what the controller sends and one for what it recognizes both match.
    ///
    /// `first_group` is the Group the Function Block starts on, which numbers its
    /// Channels (M2-105 Table 10). A message of no Channel, or of a Group before the
    /// block's, matches nothing.
    pub fn matching<'a>(
        &'a self,
        first_group: MidiGroup,
        message: &'a Message,
    ) -> impl Iterator<Item = &'a PeAllCtrlEntry> + 'a {
        let channel = match message {
            Message::Midi1ChannelVoice(address, _) | Message::Midi2ChannelVoice(address, _) => {
                PeChannel::of(first_group, *address)
            }
            _ => None,
        };
        self.as_slice()
            .iter()
            .filter(move |e| Some(e.channel) == channel && e.ctrl.controller.covers(message))
    }
}

impl ListEntry for PeAllCtrlEntry {
    const RESOURCE: StandardResource = StandardResource::AllCtrlList;

    fn wrap(list: EntryList<Self>) -> PeData {
        PeData::AllCtrlList(list)
    }

    fn to_json(&self) -> PeJson {
        let mut o = PeObject::new();
        o.insert("channel", i64::from(self.channel.get()).into());
        self.ctrl.write(&mut o);
        PeJson::Object(o)
    }

    fn from_json(json: &PeJson) -> Result<Self, PeDataError> {
        let mut f = Fields::new(json, "AllCtrlList entry")?;
        let channel = channel(&mut f, "channel")?
            .ok_or_else(|| f.fail("channel", PeDataValueError::Missing))?;
        let mut ctrl = PeCtrl::read(&mut f)?;
        ctrl.extensions = f.finish()?;
        Ok(Self { channel, ctrl })
    }

    fn check_list(entries: &[Self]) -> Result<(), PeDataError> {
        Self::check_unique(entries)
            .map_err(|e| PeDataError::new("AllCtrlList", PeDataValueError::NotValid(e.into())))
    }
}
