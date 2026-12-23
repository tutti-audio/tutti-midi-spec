use super::{Body, Entry, StateId, StateSize, StateStamp};
use crate::inquiry;
use crate::resource::list::EntryList;
use crate::resource::resource_list;
use crate::store;
use alloc::vec::Vec;

use tutti_midi1::device_inquiry::IdentityReply;

use crate::property;

/// How much of a state's body a [`StateDevice`] is judging (M2-111 §3.1.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arrival<'a> {
    /// The start of the body, decoded, while chunks are still coming. It is the
    /// whole of what the device can read yet: an encoding that cannot be read in
    /// part (zlib) gives no prefix, and the device judges the whole body.
    Prefix(&'a [u8]),
    /// The whole body, decoded.
    Whole(&'a Body),
}

/// What a [`StateDevice`] makes of a state's body (M2-111 §3.1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StateCheck {
    /// Not enough to tell yet.
    Undecided,
    /// The body is correct.
    Valid,
    /// The body is not correct. Mid-transfer the Responder sends a Terminate Transaction
    /// NAK (M2-103 §12.1.1) and drops the rest; at the end it answers 400.
    Invalid,
}

/// Implement this to check the states an Initiator sends to your device before they are
/// accepted, and to give each accepted state a revision and a timestamp (M2-111 section 3.3).
/// A [`responder::Responder`](crate::responder::Responder) calls it as the state arrives. A device is
/// [`Send`] so that the responder that holds it can move between threads.
pub trait StateDevice: core::fmt::Debug + Send {
    /// Checks the body of the state `id` that an Initiator is setting. It is called
    /// after each chunk with the prefix that has come, until it answers
    /// [`Sound`](StateCheck::Valid) or [`Refuse`](StateCheck::Invalid), and once more
    /// with the whole body. [`Undecided`](StateCheck::Undecided) at the end accepts.
    fn check(&mut self, id: &StateId, arrival: Arrival<'_>) -> StateCheck;

    /// The revision and time of the state `id` just accepted, which the reply
    /// carries and the StateList then lists.
    fn stamp(&mut self, id: &StateId, state: &Body) -> StateStamp;
}

/// Where a state was refused (M2-111 §3.1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefusedAt {
    /// Before the body was all in: the Responder ended the transfer.
    Midway,
    /// With the body all in: the Responder answered 400.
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
    /// Declares StateList and State, so that the store serves states.
    pub fn declare_states(&mut self) {
        self.declare(resource_list::Entry::state_list());
        self.declare(resource_list::Entry::device_state());
        // An empty list answers a Get before any state is put.
        let _ = self.put(None, property::Data::StateList(EntryList::default()));
    }

    /// Puts a state and lists it: the State under `entry.state_id` and `entry` in
    /// StateList, in place of an entry of the same id. The entry's `size` is the
    /// state's when `entry` gives none, and its revision and time are the
    /// state's.
    ///
    /// # Errors
    ///
    /// [`store::Error::NotDeclared`] when [`declare_states`](Self::declare_states)
    /// has not been called.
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

/// The error returned when a saved state is restored to a different device from the one it was
/// saved from (M2-111 §3.1.1).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error("the state was saved from another device than the one it is restored to")]
#[non_exhaustive]
pub struct StateDeviceError {
    /// The identity the state was saved with.
    pub saved: IdentityReply,
    /// The identity of the device it was to be restored to.
    pub peer: IdentityReply,
}
