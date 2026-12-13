#![doc = include_str!("../README.md")]
//! This crate holds [`MidiSet`], [`MidiSlot`] and the sealed [`Word`] storage they name, and nothing else: a generic bit set that no MIDI
//! specification defines. `tutti-ump`'s slot types implement [`MidiSlot`] here; a type of another
//! crate (a Request ID, a drum instrument) implements it in its own.
//!
//! A [`MidiSet`] is a set of the members of one small, numbered range (the sixteen channels or
//! groups, the thirty-two Function Blocks, the 128 notes, the 256 Stream IDs), one bit each,
//! over the [`MidiSlot`] its members implement.

#![cfg_attr(docsrs, feature(doc_cfg))]
#![forbid(unsafe_code)]
#![cfg_attr(not(test), no_std)]

mod iter;
mod set;
mod slot;
mod word;

pub use iter::MidiSetIter;
pub use set::MidiSet;
pub use slot::MidiSlot;
pub use word::Word;
