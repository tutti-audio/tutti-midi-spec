//! The `StateList` and `State` Resources: saving a device's sound and putting it back (M2-111).
//!
//! A *state* is a snapshot of a device's settings. The data is the device's own, so only that
//! device, or one of the same model and version, can use it. An Initiator lists the states, gets
//! one, and sets it again later.
//!
//! # Examples
//!
//! A device offers its states from a [`Store`](crate::Store):
//!
//! ```
//! use tutti_midi_ci_pe::Store;
//! use tutti_midi_ci_pe::property::Text;
//! use tutti_midi_ci_pe::resource::state::{Body, Entry, StateId};
//!
//! # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
//! # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
//! # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
//! let mut store = Store::new(device_info);
//! store.declare_states();
//! let entry = Entry::new(StateId::FULL_STATE, Text::new("Everything").unwrap());
//! store.put_state(entry, Body::octet_stream(vec![1, 2, 3])).unwrap();
//! ```
//!
//! An app keeps the state it got as a [`SavedState`], and [`Initiator::get_state`] shows the whole
//! round trip.
//!
//! [`Initiator::get_state`]: crate::Initiator::get_state

mod body;
mod call;
mod device;
mod ids;
mod saved;
mod state_list;

pub use body::*;
pub use call::*;
pub use device::*;
pub use ids::*;
pub use saved::*;
pub use state_list::*;

#[cfg(test)]
mod tests;
