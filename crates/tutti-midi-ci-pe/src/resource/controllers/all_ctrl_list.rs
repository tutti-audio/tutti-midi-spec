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

/// One controller of one Channel, an entry of `AllCtrlList` (M2-117 Table 5).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::property::Text;
/// use tutti_midi_ci_pe::resource::channels::Channel;
/// use tutti_midi_ci_pe::resource::controllers::{
///     ActiveControllerMessage, AllCtrlEntry, Controller,
/// };
/// use tutti_midi_ci_pe::resource::list::EntryList;
///
/// let bend = ActiveControllerMessage::new(Text::new("Bend").unwrap(), Controller::PitchBend);
/// let entry = AllCtrlEntry { channel: Channel::new(1).unwrap(), ctrl: bend };
/// assert!(EntryList::try_from(vec![entry]).is_ok());
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct AllCtrlEntry {
    /// The Channel of the Function Block it is on (`channel`).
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

    /// Creates the list from `entries`, the most important first (M2-117 §2.1.1).
    ///
    /// Entries of the same priority keep the order given, and those with none come last.
    ///
    /// # Errors
    ///
    /// Returns [`ControllerListError`] if a controller is listed twice on a Channel. It may appear
    /// twice only as one entry for what the device sends and one for what it recognizes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::channels::Channel;
    /// use tutti_midi_ci_pe::resource::controllers::{
    ///     ActiveControllerMessage, AllCtrlEntry, Controller,
    /// };
    /// use tutti_midi_ci_pe::resource::list::EntryList;
    ///
    /// let bend = ActiveControllerMessage::new(Text::new("Bend").unwrap(), Controller::PitchBend);
    /// let entry = AllCtrlEntry { channel: Channel::new(1).unwrap(), ctrl: bend };
    /// assert!(EntryList::try_from(vec![entry.clone(), entry]).is_err());
    /// ```
    fn try_from(entries: Vec<AllCtrlEntry>) -> Result<Self, ControllerListError> {
        AllCtrlEntry::check_unique(&entries)?;
        let mut entries = entries;
        entries.sort_by_key(|entry| entry.ctrl.rank());
        Ok(Self::new(entries))
    }
}

impl EntryList<AllCtrlEntry> {
    /// Returns the entries that a message the device sent or received belongs to (M2-117 §2.3).
    ///
    /// Entries match by Channel and by controller, so one for what the controller sends and one for
    /// what it recognizes both match. `first_group` is the first MIDI Group of the Function Block,
    /// which numbers its Channels (M2-105 Table 10). A message with no Channel, or from an earlier
    /// Group, matches nothing.
    ///
    /// # Examples
    ///
    /// A Pitch Bend on the block's first Channel finds the Bend entry:
    ///
    /// ```
    /// use tutti_midi1::channel_voice::Message as Voice;
    /// use tutti_midi1::{MidiChannel, U14};
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::channels::Channel;
    /// use tutti_midi_ci_pe::resource::controllers::{
    ///     ActiveControllerMessage, AllCtrlEntry, Controller,
    /// };
    /// use tutti_midi_ci_pe::resource::list::EntryList;
    /// use tutti_ump::{Address, Group, Message};
    ///
    /// let bend = ActiveControllerMessage::new(Text::new("Bend").unwrap(), Controller::PitchBend);
    /// let entry = AllCtrlEntry { channel: Channel::new(1).unwrap(), ctrl: bend };
    /// let list = EntryList::try_from(vec![entry]).unwrap();
    ///
    /// let group = Group::new(0).unwrap();
    /// let address = Address { group, channel: MidiChannel::new(0).unwrap() };
    /// let centre = Voice::PitchBend(U14::from_le_bytes([0, 64]).unwrap());
    /// let message = Message::Midi1ChannelVoice(address, centre);
    /// assert_eq!(list.matching(group, &message).count(), 1);
    /// ```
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
