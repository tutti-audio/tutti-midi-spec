//! Read and change another instrument's settings over a MIDI cable.
//!
//! Two instruments are connected and introduce themselves. One can then ask the other what it has,
//! such as its name, its list of sounds or its whole set of knob positions, and change some of it.
//!
//! The introduction is *MIDI-CI* (MIDI Capability Inquiry), and the reading and writing is its
//! *Property Exchange* (M2-101 and M2-103). Settings travel as JSON.
//!
//! # Words
//!
//! - The **Initiator** is the device that asks, and the **Responder** is the device that answers.
//! - A **MUID** is the 28-bit random address a device gives itself.
//! - A **Resource** is one named thing that can be read or set, such as `DeviceInfo` or `LocalOn`.
//! - A **Subscription** asks the Responder to say when a Resource changes.
//!
//! This crate sends nothing and reads no clock: you carry its messages and pass it the time.
//! MIDI-CI Discovery, the introduction itself, is in [`tutti_midi_ci`].
//!
//! # Quick start
//!
//! A keyboard reads one setting of a synth and turns it off. The two devices are in one program
//! here, so `talk` stands in for the cable:
//!
//! ```
//! use tutti_midi_ci_pe::chunk::{BufferLimit, MessageLimit, ReassemblyLimits};
//! use tutti_midi_ci_pe::encoding::BodyLimit;
//! use tutti_midi_ci_pe::property::Data;
//! use tutti_midi_ci_pe::resource::{Defined, resource_list};
//! use tutti_midi_ci_pe::tutti_midi_ci::Muid;
//! use tutti_midi_ci_pe::tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize;
//! use tutti_midi_ci_pe::tutti_midi_ci::message::{Decoded, Message};
//! use tutti_midi_ci_pe::tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests};
//! use tutti_midi_ci_pe::tutti_ump::Instant;
//! use tutti_midi_ci_pe::{Initiator, Responder, Store, initiator, inquiry, responder, transaction};
//!
//! // Carries messages between the two devices until neither has more to say.
//! // Returns what the keyboard learned on the way.
//! fn talk(
//!     keyboard: &mut Initiator,
//!     synth: &mut Responder,
//!     store: &mut Store,
//!     mut from_keyboard: Vec<initiator::Action>,
//! ) -> Vec<initiator::Event> {
//!     let now = Instant::from_micros(0);
//!     let mut heard = Vec::new();
//!     while !from_keyboard.is_empty() {
//!         let mut from_synth: Vec<responder::Action> = Vec::new();
//!         for action in from_keyboard.drain(..) {
//!             match action {
//!                 initiator::Action::Send(message) => {
//!                     synth.on_message(store, &Decoded::Message(message), now, &mut from_synth)
//!                 }
//!                 initiator::Action::Event(event) => heard.push(*event),
//!                 _ => {}
//!             }
//!         }
//!         for action in from_synth {
//!             if let responder::Action::Send(message) = action {
//!                 keyboard.on_message(&Decoded::Message(message), now, &mut from_keyboard);
//!             }
//!         }
//!     }
//!     heard
//! }
//!
//! // The synth has one setting: whether its own keys play its own sounds.
//! # let device_info = r#"{"manufacturerId":[125,0,0],"familyId":[0,0],"modelId":[0,0],"versionId":[0,0,0,0],"manufacturer":"Acme","family":"Organs","model":"One","version":"1.0"}"#;
//! # let device_info = tutti_midi_ci_pe::header::Json::try_from(device_info.as_bytes()).unwrap();
//! # let Ok(tutti_midi_ci_pe::property::Data::DeviceInfo(device_info)) = tutti_midi_ci_pe::property::Data::decode(tutti_midi_ci_pe::resource::Defined::DeviceInfo, &device_info) else { panic!() };
//! let mut store = Store::new(device_info);
//! store.declare(resource_list::Entry::standard(Defined::LocalOn).build().unwrap()).unwrap();
//! store.put(None, Data::LocalOn(true)).unwrap();
//!
//! // Each device picked a random address, its MUID.
//! let (keyboard_muid, synth_muid) = (Muid::new(1).unwrap(), Muid::new(2).unwrap());
//! let size = ReceivableMaximumSysExMessageSize::new(512).unwrap();
//! let capabilities = Capabilities::new(SimultaneousRequests::new(4).unwrap());
//! let reassembly = ReassemblyLimits {
//!     streams: MessageLimit::new(8).unwrap(),
//!     bytes: BufferLimit::new(1 << 16).unwrap(),
//! };
//! let body_limit = BodyLimit::new(1 << 16).unwrap();
//!
//! let mut synth = Responder::new(
//!     synth_muid,
//!     responder::Settings { capabilities, reassembly, body_limit, max_subscriptions: 16 },
//! );
//! // MIDI-CI Discovery told the synth who the keyboard is.
//! synth.add_peer(keyboard_muid, size);
//!
//! // The keyboard introduces itself and asks what the synth has.
//! let now = Instant::from_micros(0);
//! let mut out = Vec::new();
//! let mut keyboard = Initiator::new(
//!     keyboard_muid,
//!     synth_muid,
//!     transaction::Settings {
//!         capabilities,
//!         receivable_maximum_sysex_message_size: size,
//!         reassembly,
//!         body_limit,
//!     },
//!     now,
//!     &mut out,
//! );
//! talk(&mut keyboard, &mut synth, &mut store, out);
//! let list = keyboard.resource_list().expect("the synth sent its list");
//! assert!(list.entry(&Defined::LocalOn).is_some());
//!
//! // "Is local control on?"
//! let target = inquiry::Target::try_from(Defined::LocalOn).unwrap();
//! let mut out = Vec::new();
//! keyboard.get(&inquiry::Get::new(target.clone()), now, &mut out).unwrap();
//! let heard = talk(&mut keyboard, &mut synth, &mut store, out);
//! assert!(matches!(
//!     &heard[..],
//!     [initiator::Event::Get { result: Ok(Data::LocalOn(true)), .. }]
//! ));
//!
//! // "Turn it off."
//! let mut out = Vec::new();
//! let off = inquiry::Set::full(target.clone(), Data::LocalOn(false)).unwrap();
//! keyboard.set(&off, now, &mut out).unwrap();
//! talk(&mut keyboard, &mut synth, &mut store, out);
//! assert_eq!(store.get(&target), Some(&Data::LocalOn(false)));
//! ```
//!
//! # What do you want to do?
//!
//! **To ask a device**, use an [`Initiator`]. It checks each request against the device's list of
//! Resources before sending it.
//!
//! **To answer as a device**, declare your Resources in a [`Store`] and answer from it with a
//! [`Responder`].
//!
//! **To say what a request is**, build an [`inquiry::Get`] or an [`inquiry::Set`].
//!
//! **To read what comes back**, match on [`property::Data`]. It has one variant per Resource.
//!
//! **To describe a Resource you offer**, build a
//! [`resource_list::Entry`](resource::resource_list::Entry). Each family of Resources has a module
//! under [`resource`].
//!
//! **To save and restore a device's sound**, see [`Initiator::get_state`].
//!
//! # Lower down
//!
//! Most programs never need these. They are the steps under [`Initiator`] and [`Responder`]:
//!
//! - [`transaction`]: requests and replies, with their headers as raw fields and their bodies as
//!   bytes.
//! - [`header`]: the small JSON header each message starts with.
//! - [`chunk`]: a long message is sent in pieces; these cut it up and join it again.
//! - [`encoding`]: how bytes that are not plain text are packed into 7-bit MIDI data.
//! - [`status`]: the numbered answers, such as 404, and the signals that go with them.
//! - [`cache`]: how long a reply may be reused without asking again.
//!
//! # Which documents
//!
//! The Resources are in M2-103 sections 8 to 14, and in M2-105 to M2-109, M2-111, M2-112 and
//! M2-117.
//!
//! # Crate features
//!
//! - `serde` (off by default): `Serialize` and `Deserialize` for
//!   [`SavedState`](resource::state::SavedState). Reading checks the value.
//!
//! The other crates whose types appear here are re-exported, such as [`tutti_units`], so your
//! `Cargo.toml` does not have to list them.
//!
//! The crate is `no_std`, needs `alloc` and has no `unsafe` code.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod cache;
pub mod chunk;
pub mod encoding;
pub mod header;
pub mod initiator;
pub mod inquiry;
pub mod property;
pub mod resource;
pub mod responder;
pub mod status;
pub mod store;
pub mod transaction;

pub use initiator::Initiator;
pub use responder::Responder;
pub use store::Store;

/// The MIDI 1.0 numbers and messages this crate takes and returns, re-exported.
pub use tutti_midi1;

/// The MIDI-CI messages and transactions that property exchange runs on, re-exported.
pub use tutti_midi_ci;

/// The groups, addresses and values this crate takes and returns, re-exported.
pub use tutti_ump;

/// The units this crate's methods take and return, re-exported.
pub use tutti_units;

#[cfg(test)]
mod testing;

// The README's examples are compiled as tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
