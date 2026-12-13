#![doc = include_str!("../README.md")]
//! A fixed-size set of small numbered values, such as the 16 MIDI channels or the 128 note
//! numbers, stored in one integer with one bit for each member.
//!
//! [`Set`] is the set. A type becomes a member type by implementing [`Slot`]; `tutti-midi1` and
//! `tutti-ump` do this for channels, groups, note numbers, Function Block numbers and SysEx 8
//! Stream IDs, and a type of another crate implements it in its own. [`Bits`] is the sealed
//! storage trait that [`Slot`] names. No MIDI specification defines this set, and the crate
//! depends on no MIDI crate.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

mod bits;
mod iter;
mod set;
mod slot;

pub use bits::Bits;
pub use iter::Iter;
pub use set::Set;
pub use slot::Slot;
