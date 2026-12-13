//! [`StandardMidiFile`]: a Standard MIDI File, lossless, with a tempo map.
//!
//! `.mid` is worn by a Standard MIDI File and a MIDI 2.0 Clip File alike, so
//! which decoder runs is decided by the leading bytes ([`MidiFileKind::from_bytes`](crate::MidiFileKind::from_bytes)),
//! never by the name ([`MidiFile::from_bytes`](crate::MidiFile::from_bytes)). A Standard
//! MIDI File is [`Track`]s of `(Tick, SmfEvent)`, the file's division, and the
//! [`TempoMap`](tutti_tempo::TempoMap) its tempo events declare. Ticks are integers, so a file read
//! and written holds the same events with no rounding;
//! [`Sequence::events`] is where they become [`Beat`](tutti_units::Beat)s.
//!
//! The file layer does not translate. An SMF channel message is a MIDI 1.0
//! [`tutti_midi1::channel_voice::ChannelVoice`] on a channel, with no Group, and a MIDI 1.0 Note On at velocity 0 stays
//! one (it is a note-off by the MIDI 1.0 rule, which [`Track::notes`] applies).
//! Translation runs where a clip is loaded for playback. A file allocates and
//! never reaches the audio thread.

mod check;
mod defaults;
mod event;
mod format;
mod layout;
mod lead;
mod meta;
mod meta_kind;
mod meter;
mod notes;
mod sequence;
mod standard;
mod sysex_run;
mod tick;
mod timebase;
mod timeline;
mod to_clip;
mod track;

pub use event::{SmfEvent, SysEx};
pub use format::{OtherSmfFormat, SmfFormat};
pub use layout::{Layout, LeadTrack, Pattern};
pub use lead::{Lead, LeadRepair, ReadRepair};
pub use meta::{Meta, TextKind};
pub use meta_kind::{
    MalformedMeta, MicrosPerQuarter, OtherMetaKind, SmpteFractionalFrames, SmpteOffset,
};
pub use meter::RefusedTimeSignature;
pub use notes::PairedNote;
pub use sequence::{Clock, Metrical, Sequence, Shared, Smpte};
pub use standard::StandardMidiFile;
pub use tick::Tick;
pub use timebase::Timebase;
pub use timeline::{SmfTimeline, TimelineDrop};
pub use to_clip::{
    Altered, Converted, DropReason, Dropped, LyricChange, Moved, SmfPart, ToClipError,
};
pub use track::Track;

pub(crate) use check::{check_run, check_smf};
pub(crate) use defaults::{specify_tempo_and_meter, tempo_map, tempo_map_of};
pub(crate) use event::channel_packet;
pub(crate) use layout::leads;
pub(crate) use lead::Opening;
pub(crate) use meta_kind::{split_extra, with_extra};
pub(crate) use meter::{Stated, meter_of, stated_of};
pub(crate) use notes::pair_notes;
pub(crate) use sequence::{Timing, Timings};
pub(crate) use sysex_run::{Part, SysexRun, Then};
