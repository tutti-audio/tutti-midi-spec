//! Standard MIDI Files (SMF 1.0, `.mid`).
//!
//! A file is a list of [`Track`](track::Track)s of timed [`Event`](track::Event)s, a division that says what
//! a tick means, and the tempo map its Set Tempo events describe. Start with
//! [`Smf`](crate::Smf). [`Sequence::events`] converts ticks to [`Beat`](tutti_units::Beat)s.
//!
//! A channel message is a MIDI 1.0
//! [`ChannelVoice`](tutti_midi1::channel_voice::Message) message with no
//! Group, and its values are 7-bit. A MIDI 1.0 Note On with velocity 0 stays as
//! it is; it is a Note Off by the MIDI 1.0 rule, which [`Track::notes`](track::Track::notes) applies.
//! MIDI 2.0 data lives in a [`Clip`](crate::Clip), which is a different
//! format rather than a wider one.
//!
//! # Truncation
//!
//! A cut-off file is an error, never a shorter file: a chunk that runs past the
//! end of the file, fewer track chunks than the header declares, or a track
//! that ends in the middle of an event is a [`ReadError::Parse`](read::ReadError::Parse) with one of the
//! cut-off [`ParseError`](read::ParseError) variants, naming the track and byte offset. A file
//! that is too large to write is refused when it is built
//! ([`BuildError::TooLarge`](read::BuildError::TooLarge)).
mod check;
mod defaults;
mod divided_sysex;
mod division;
mod error;
mod fault;
mod format;
pub mod header;
mod kind;
pub mod meta;
mod meta_kind;
mod meta_type;
pub(crate) mod meter;
pub(crate) mod notes;
mod opening;
mod parts;
pub mod read;
mod running;
mod sequence;
pub(crate) mod standard;
pub mod sysex;
pub(crate) mod tick;
pub mod timeline;
pub mod to_clip;
pub mod track;
mod write;

pub use sequence::{Metrical, Sequence, Smpte, Time};

pub(crate) use check::{check_smf, check_track};
pub(crate) use defaults::{
    default_tempo, default_time_signature, specify_tempo_and_meter, tempo_map, tempo_map_of,
};
pub(crate) use divided_sysex::{DividedSysex, Step, SysexRole};
pub(crate) use format::opening_events;
pub(crate) use kind::Kind;
pub(crate) use meta_kind::{split_extra, with_extra};
pub(crate) use meta_type::MetaType;
pub(crate) use meter::{Stated, meter_of, stated_of};
pub(crate) use notes::pair_notes;
pub(crate) use opening::OpeningFields;
pub(crate) use parts::{SmfParts, Source};
pub(crate) use running::RunningStatus;
pub(crate) use tick::Tick;
pub(crate) use track::{RELEASE_VELOCITY, channel_packet};

/// The status byte of a System Exclusive event: `F0` and a length, then the bytes
/// that follow, the last packet of a divided message ending in `F7` (SMF 1.0 section 3.2).
pub(crate) const SYSEX_STATUS: u8 = 0xF0;

/// The status byte of an escape event: `F7` and a length, then the bytes to
/// transmit (SMF 1.0 section 3.2).
pub(crate) const ESCAPE_STATUS: u8 = 0xF7;

/// The status byte of a meta event: `FF`, a type and a length (SMF 1.0 section 3.3).
pub(crate) const META_STATUS: u8 = 0xFF;

/// The widest value a variable-length quantity holds: 28 bits (SMF 1.0 section 1.1).
pub(crate) const VLQ_MAX: u64 = 0x0FFF_FFFF;

pub(crate) use read::read;
pub(crate) use write::{Measured, measure, write};
