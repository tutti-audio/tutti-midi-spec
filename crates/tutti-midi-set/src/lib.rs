#![doc = include_str!("../README.md")]
//! This crate holds [`Set`], [`Slot`] and the sealed [`Bits`] storage they name, and nothing else: a generic bit set that no MIDI
//! specification defines. It depends on no MIDI crate: `tutti-midi1` and `tutti-ump` depend on it and implement [`Slot`] beside
//! each slot type they own (channel, group, note number, Function Block number, SysEx 8 Stream ID); a type of another
//! crate (a Request ID, a drum instrument) implements it in its own.
//!
//! A [`Set`] is a set of the members of one small, numbered range (the sixteen channels or
//! groups, the thirty-two Function Blocks, the 128 notes, the 256 Stream IDs), one bit each,
//! over the [`Slot`] its members implement.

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
