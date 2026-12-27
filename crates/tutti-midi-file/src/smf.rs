//! Standard MIDI Files, the common `.mid` (SMF 1.0).
//!
//! Start with [`Smf`](crate::Smf). A file holds [`Track`](track::Track)s: lists of
//! [`Event`](track::Event)s, each at a tick.
//!
//! Its *division* says what a tick lasts. Its [`Sequence`]s turn ticks into beats and seconds.
//!
//! A note here is a MIDI 1.0 [`channel_voice`](tutti_midi1::channel_voice::Message) message with
//! 7-bit values. A Note On with velocity 0 stays as written; it means "key up", and
//! [`Track::notes`](track::Track::notes) reads it so. MIDI 2.0 data lives in a
//! [`Clip`](crate::Clip), a different format.
//!
//! A cut-off file is an error, never a shorter file ([`read::ParseError`]). A file too large to
//! write is refused when it is built ([`BuildError::TooLarge`](read::BuildError::TooLarge)).
mod check;
mod defaults;
mod divided_sysex;
mod division;
mod error;
mod fault;
mod format;
pub mod gm_lite;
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
pub(crate) use track::channel_packet;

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

pub(crate) use read::{read, read_gm_lite};
pub(crate) use write::{Measured, measure, write};
