//! A small set of numbered things, such as the MIDI channels or notes that are in use.
//!
//! MIDI numbers many things from 0: 16 channels, 128 notes. A [`Set`] records which of them are in
//! it, one bit for each, so it is as cheap to copy as an integer.
//!
//! # Quick start
//!
//! Say what the members are by implementing [`Slot`], then use the set much as you would a
//! `BTreeSet`:
//!
//! ```
//! use tutti_midi_set::{Set, Slot};
//!
//! /// A drum pad, numbered 0 to 7.
//! #[derive(Clone, Copy, Debug, PartialEq, Eq)]
//! struct Pad(u8);
//!
//! impl Slot for Pad {
//!     type Bits = u16;
//!     const SLOTS: u16 = 0x00FF;
//!     fn position(self) -> u8 {
//!         self.0
//!     }
//!     fn from_position(slot: u8) -> Option<Self> {
//!         (slot < 8).then_some(Pad(slot))
//!     }
//! }
//!
//! let mut hit = Set::<Pad>::EMPTY;
//! hit.insert(Pad(3));
//! hit.insert(Pad(1));
//!
//! // Members come out lowest first.
//! assert_eq!(hit.iter().collect::<Vec<_>>(), [Pad(1), Pad(3)]);
//! ```
//!
//! # Which member types exist?
//!
//! This crate implements [`Slot`] for no type. The `tutti-midi1` crate does for channels and note
//! numbers.
//!
//! The `tutti-ump` crate does for groups, Function Block numbers and SysEx 8 Stream IDs. No MIDI
//! specification defines the set itself.
//!
//! # Crate features
//!
//! - `serde`: `Serialize` and `Deserialize` for [`Set`], as its bits.
//!
//! The crate is `no_std` and never allocates.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

// The README's examples are compiled as tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

mod bits;
mod iter;
mod set;
mod slot;

pub use bits::Bits;
pub use iter::Iter;
pub use set::Set;
pub use slot::Slot;
