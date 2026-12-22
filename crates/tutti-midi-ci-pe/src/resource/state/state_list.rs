use super::{StateId, StateRev, StateSize, UnixSeconds, integer_json, unix_seconds};
use crate::property::ExpectedJson;
use crate::resource::list::{EntryList, ListEntry};
use alloc::borrow::ToOwned;
use alloc::string::String;
use tutti_midi_derive::TextEnum;

use crate::header;
use crate::property;
use crate::property::Fields;
use crate::property::ManufacturerSpecific;
use crate::property::integer;
use crate::property::required_text;
use crate::property::text;
use crate::resource::Defined;

/// The states M2-111 Appendix A suggests for an instrument. A device is not
/// limited to them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum CommonStateId {
    /// `fullState`: everything, including every other state.
    #[text("fullState")]
    FullState,
    /// `allNonSystem`: everything but the system settings.
    #[text("allNonSystem")]
    AllNonSystem,
    /// `buffer`: the working settings, the edit buffer.
    #[text("buffer")]
    Buffer,
    /// `system`: the system, global and utility settings.
    #[text("system")]
    System,
    /// `programs`: every Program.
    #[text("programs")]
    Programs,
    /// `sequences`: the sequences, loops and MIDI files.
    #[text("sequences")]
    Sequences,
    /// `arpeggios`: the arpeggiator algorithms.
    #[text("arpeggios")]
    Arpeggios,
    /// `samples`: the audio samples.
    #[text("samples")]
    Samples,
    /// `effects`: every effect Program.
    #[text("effects")]
    Effects,
}

/// One state a device lists (M2-111 §2.3).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The id the State Resource takes as `resId`.
    pub state_id: StateId,
    /// The name of the state.
    pub title: property::Text,
    /// The device's mark of its content.
    pub state_rev: Option<StateRev>,
    /// When the device last changed it.
    pub timestamp: Option<UnixSeconds>,
    /// A description, in CommonMark (M2-103 §6.1.3).
    pub description: Option<String>,
    /// The size of the state in bytes.
    pub size: Option<StateSize>,
    /// The manufacturer-specific properties.
    pub manufacturer_specific: ManufacturerSpecific,
}

impl Entry {
    /// Creates an entry with an id and a title, and nothing else.
    #[must_use]
    pub fn new(state_id: StateId, title: property::Text) -> Self {
        Self {
            state_id,
            title,
            state_rev: None,
            timestamp: None,
            description: None,
            size: None,
            manufacturer_specific: ManufacturerSpecific::default(),
        }
    }
}

impl ListEntry for Entry {
    const RESOURCE: Defined = Defined::StateList;

    fn wrap(list: EntryList<Self>) -> property::Data {
        property::Data::StateList(list)
    }

    fn to_json(&self) -> header::Json {
        let mut o = header::Object::new();
        o.insert("title", self.title.as_str().into());
        o.insert("stateId", self.state_id.as_str().into());
        if let Some(state_rev) = &self.state_rev {
            o.insert("stateRev", state_rev.as_str().into());
        }
        if let Some(t) = self.timestamp {
            o.insert("timestamp", integer_json(t.get()));
        }
        if let Some(d) = &self.description {
            o.insert("description", d.as_str().into());
        }
        if let Some(s) = self.size {
            o.insert("size", integer_json(s.get()));
        }
        self.manufacturer_specific.write(&mut o);
        header::Json::Object(o)
    }

    fn from_json(json: &header::Json) -> Result<Self, property::Error> {
        let mut f = Fields::new(json, "StateList entry")?;
        let title = required_text(&mut f, "title")?;
        let id = f
            .required("stateId", ExpectedJson::String, text)?
            .to_owned();
        let state_id = StateId::try_from(id).map_err(|e| f.invalid("stateId", e))?;
        let state_rev = f.optional("stateRev", ExpectedJson::String, |j| {
            text(j).map(StateRev::from)
        })?;
        let timestamp = f.optional("timestamp", ExpectedJson::Integer, unix_seconds)?;
        let description = f.optional("description", ExpectedJson::String, |j| {
            text(j).map(str::to_owned)
        })?;
        let size = f.optional("size", ExpectedJson::Integer, |j| {
            u64::try_from(integer(j)?).ok().and_then(StateSize::new)
        })?;
        Ok(Self {
            state_id,
            title,
            state_rev,
            timestamp,
            description,
            size,
            manufacturer_specific: f.finish()?,
        })
    }
}

/// The Property Data of StateList: the states a device has (M2-111 §2.3).
impl EntryList<Entry> {
    /// The entry of the state `id`.
    #[must_use]
    pub fn entry(&self, id: &StateId) -> Option<&Entry> {
        self.as_slice().iter().find(|e| e.state_id == *id)
    }
}
