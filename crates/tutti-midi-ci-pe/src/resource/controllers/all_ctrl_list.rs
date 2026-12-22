use super::{ActiveControllerMessage, ControllerListError, check_unique};
use crate::resource::channels;
use alloc::vec::Vec;

use crate::header;
use crate::property;
use crate::property::Fields;
use crate::resource::Defined;
use crate::resource::channels::channel;
use crate::resource::list::{EntryList, ListEntry};
use tutti_ump::{Group, Message};

/// An entry of AllCtrlList: a controller of one Channel (M2-117 Table 5).
#[derive(Clone, Debug, PartialEq)]
pub struct AllCtrlEntry {
    /// The Channel of the Function Block it is on.
    pub channel: channels::Channel,
    /// The controller.
    pub ctrl: ActiveControllerMessage,
}

impl AllCtrlEntry {
    fn check_unique(entries: &[Self]) -> Result<(), ControllerListError> {
        check_unique(
            entries
                .iter()
                .map(|e| (e.ctrl.controller, Some(e.channel), &e.ctrl)),
        )
    }
}

/// The Property Data of AllCtrlList (M2-117 §2).
impl TryFrom<Vec<AllCtrlEntry>> for EntryList<AllCtrlEntry> {
    type Error = ControllerListError;

    /// The list of `entries`.
    ///
    /// # Errors
    ///
    /// [`ControllerListError`] for a controller listed twice, other than once for what it
    /// sends and once for what it recognizes.
    fn try_from(entries: Vec<AllCtrlEntry>) -> Result<Self, ControllerListError> {
        AllCtrlEntry::check_unique(&entries)?;
        Ok(Self::new(entries))
    }
}

impl EntryList<AllCtrlEntry> {
    /// The entries a message of a MIDI Message Report is a message of: those of its
    /// Channel and of its controller by `ctrlType` and `ctrlIndex` (M2-117 §2.3). An
    /// entry for what the controller sends and one for what it recognizes both match.
    ///
    /// `first_group` is the Group the Function Block starts on, which numbers its
    /// Channels (M2-105 Table 10). A message of no Channel, or of a Group before the
    /// block's, matches nothing.
    pub fn matching<'a>(
        &'a self,
        first_group: Group,
        message: &'a Message,
    ) -> impl Iterator<Item = &'a AllCtrlEntry> + 'a {
        let channel = match message {
            Message::Midi1ChannelVoice(address, _) | Message::Midi2ChannelVoice(address, _) => {
                channels::Channel::from_address(first_group, *address)
            }
            _ => None,
        };
        self.as_slice()
            .iter()
            .filter(move |e| Some(e.channel) == channel && e.ctrl.controller.covers(message))
    }
}

impl ListEntry for AllCtrlEntry {
    const RESOURCE: Defined = Defined::AllCtrlList;

    fn wrap(list: EntryList<Self>) -> property::Data {
        property::Data::AllCtrlList(list)
    }

    fn to_json(&self) -> header::Json {
        let mut o = header::Object::new();
        o.insert("channel", i64::from(self.channel.get()).into());
        self.ctrl.write(&mut o);
        header::Json::Object(o)
    }

    fn from_json(json: &header::Json) -> Result<Self, property::Error> {
        let mut f = Fields::new(json, "AllCtrlList entry")?;
        let channel = channel(&mut f, "channel")?
            .ok_or_else(|| f.fail("channel", property::ValueError::Missing))?;
        let mut ctrl = ActiveControllerMessage::read(&mut f)?;
        ctrl.manufacturer_specific = f.finish()?;
        Ok(Self { channel, ctrl })
    }

    fn check_list(entries: &[Self]) -> Result<(), property::Error> {
        Self::check_unique(entries).map_err(|e| {
            property::Error::new("AllCtrlList", property::ValueError::NotValid(e.into()))
        })
    }
}
