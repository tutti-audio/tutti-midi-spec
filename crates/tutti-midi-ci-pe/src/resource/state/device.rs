use super::{Body, Entry, StateId, StateSize, StateStamp};
use crate::inquiry;
use crate::resource::list::EntryList;
use crate::resource::resource_list;
use crate::store;
use alloc::vec::Vec;

use tutti_midi1::device_inquiry::IdentityReply;

use crate::property;

/// How much of an incoming state a [`StateDevice`] is looking at (M2-111 §3.1.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arrival<'a> {
    /// The start of the decoded data, while more is still coming.
    ///
    /// An encoding that cannot be read in part (zlib) gives no prefix, and the device sees only the
    /// whole.
    Prefix(&'a [u8]),
    /// The whole data, decoded.
    Whole(&'a Body),
}

/// What a [`StateDevice`] thinks of a state's data (M2-111 §3.1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StateCheck {
    /// Not enough data to tell yet.
    Undecided,
    /// The data is correct.
    Valid,
    /// The data is wrong.
    ///
    /// While it is still arriving, the Responder ends the transfer (M2-103 §12.1.1) and drops the
    /// rest. Once it is all in, it answers 400 (bad request).
    Invalid,
}

/// Your device's say over the states an Initiator sends it.
///
/// Implement it to check a state before it is accepted, and to give each accepted one a revision
/// and a time (M2-111 §3.3). Give it to a [`Responder`](crate::responder::Responder) with
/// [`state_device`](crate::responder::Responder::state_device). It is [`Send`] so the Responder can
/// move between threads.
///
/// # Examples
///
/// A device that accepts only data starting with `SYN`:
///
/// ```
/// use tutti_midi_ci_pe::resource::state::{
///     Arrival, Body, StateCheck, StateDevice, StateId, StateRev, StateStamp,
/// };
///
/// #[derive(Debug)]
/// struct Synth;
///
/// impl StateDevice for Synth {
///     fn check(&mut self, _: &StateId, arrival: Arrival<'_>) -> StateCheck {
///         let bytes = match arrival {
///             Arrival::Prefix(bytes) => bytes.to_vec(),
///             Arrival::Whole(body) => body.to_wire().1,
///         };
///         match bytes.get(..3) {
///             Some(b"SYN") => StateCheck::Valid,
///             Some(_) => StateCheck::Invalid,
///             None => StateCheck::Undecided,
///         }
///     }
///
///     fn stamp(&mut self, _: &StateId, _: &Body) -> StateStamp {
///         StateStamp { state_rev: Some(StateRev::from("1")), timestamp: None }
///     }
/// }
///
/// let id = StateId::FULL_STATE;
/// assert_eq!(Synth.check(&id, Arrival::Prefix(b"S")), StateCheck::Undecided);
/// assert_eq!(Synth.check(&id, Arrival::Prefix(b"XYZ")), StateCheck::Invalid);
/// ```
pub trait StateDevice: core::fmt::Debug + Send {
    /// Checks the data of the state `id` that an Initiator is setting.
    ///
    /// It is called with the growing prefix until you return [`Valid`](StateCheck::Valid) or
    /// [`Invalid`](StateCheck::Invalid), and once more with the whole data.
    /// [`Undecided`](StateCheck::Undecided) at the end accepts it.
    fn check(&mut self, id: &StateId, arrival: Arrival<'_>) -> StateCheck;

    /// Returns the revision and time of the state `id` just accepted.
    ///
    /// The reply carries them, and the StateList then lists them.
    fn stamp(&mut self, id: &StateId, state: &Body) -> StateStamp;
}

/// When a state was refused (M2-111 §3.1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefusedAt {
    /// Before all the data arrived, so the Responder ended the transfer.
    Midway,
    /// After all the data arrived, so the Responder answered 400.
    End,
}

impl store::Store {
    /// Lists the state `id` as `state` is: its revision, time and size, with the
    /// title, description and manufacturer_specific of an entry already there. A state the
    /// list lacks is listed with its id as the title.
    pub(crate) fn note_state(&mut self, id: &StateId, state: &Body) -> Result<(), store::Error> {
        let target = inquiry::Target::state_list();
        let mut entries = match self.get(&target) {
            Some(property::Data::StateList(list)) => list.clone().into_vec(),
            _ => Vec::new(),
        };
        let (_, bytes) = state.to_wire();
        let size = StateSize::new(bytes.len() as u64);
        match entries.iter_mut().find(|e| e.state_id == *id) {
            Some(entry) => {
                entry.state_rev = state.state_rev.clone();
                entry.timestamp = state.timestamp;
                entry.size = size;
            }
            None => {
                let title = property::Text::new(id.as_str())
                    .unwrap_or_else(|| unreachable!("a state id is not empty"));
                let mut entry = Entry::new(id.clone(), title);
                entry.state_rev = state.state_rev.clone();
                entry.timestamp = state.timestamp;
                entry.size = size;
                entries.push(entry);
            }
        }
        self.put(None, property::Data::StateList(EntryList::new(entries)))
    }
}

impl store::Store {
    /// Adds `StateList` and `State` to the store, so that it can answer for states.
    ///
    /// The list starts empty.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::resource::Defined;
    ///
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// let mut store = Store::new(device_info);
    /// store.declare_states();
    /// assert!(store.entry(&Defined::State).is_some());
    /// assert!(store.entry(&Defined::StateList).is_some());
    /// ```
    pub fn declare_states(&mut self) {
        // Neither entry is one `declare` can refuse.
        self.insert(resource_list::Entry::state_list());
        self.insert(resource_list::Entry::device_state());
        // An empty list answers a Get before any state is put.
        let _ = self.put(None, property::Data::StateList(EntryList::default()));
    }

    /// Puts a state in the store and in the StateList, replacing one with the same id.
    ///
    /// A size, revision or time that `entry` leaves empty is taken from `state`. One that `entry`
    /// gives is kept.
    ///
    /// # Errors
    ///
    /// Returns [`store::Error::NotDeclared`] unless [`declare_states`](Self::declare_states) was
    /// called.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::Store;
    /// use tutti_midi_ci_pe::property::Text;
    /// use tutti_midi_ci_pe::resource::state::{Body, Entry, StateId};
    ///
    /// let entry = Entry::new(StateId::FULL_STATE, Text::new("All").unwrap());
    /// let body = Body::octet_stream(vec![1, 2, 3]);
    /// # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
    /// # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
    /// # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
    /// let mut store = Store::new(device_info);
    /// assert!(store.put_state(entry.clone(), body.clone()).is_err());
    /// store.declare_states();
    /// assert!(store.put_state(entry, body).is_ok());
    /// ```
    pub fn put_state(&mut self, mut entry: Entry, state: Body) -> Result<(), store::Error> {
        let list_target = inquiry::Target::state_list();
        let mut entries = match self.get(&list_target) {
            Some(property::Data::StateList(list)) => list.clone().into_vec(),
            _ => Vec::new(),
        };
        entry.state_rev = entry.state_rev.or_else(|| state.state_rev.clone());
        entry.timestamp = entry.timestamp.or(state.timestamp);
        if entry.size.is_none() {
            let (_, bytes) = state.to_wire();
            entry.size = StateSize::new(bytes.len() as u64);
        }
        let id = entry.state_id.resource_id();
        match entries.iter_mut().find(|e| e.state_id == entry.state_id) {
            Some(old) => *old = entry,
            None => entries.push(entry),
        }
        self.put(Some(id), property::Data::State(state))?;
        self.put(None, property::Data::StateList(EntryList::new(entries)))
    }
}

/// A saved state being restored to a different device from the one it came from (M2-111 §3.1.1).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error("the state was saved from another device than the one it is restored to")]
#[non_exhaustive]
pub struct StateDeviceError {
    /// The identity saved with the state.
    pub saved: IdentityReply,
    /// The identity of the device it was to go to.
    pub peer: IdentityReply,
}
