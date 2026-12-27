//! The MPE Profile: playing each finger on its own Channel.
//!
//! *MPE* (MIDI Polyphonic Expression) lets a player bend and press each note separately, by giving
//! each note a Channel of its own. A *zone* is one Channel that controls everything, the *Manager*,
//! and the Channels above it that carry the notes, the *Members*. This module is the MIDI-CI MPE
//! Profile (M2-120), by which two devices agree on zones.
//!
//! [`Zone`] is one zone and [`ZoneSet`] the zones of a Group. [`Features`] is what a receiver says
//! it supports, and [`ExpressionController`] the expression controls it names. The rules make
//! [`ZoneSet`] the [`Layout`](tutti_mpe::Layout) of a receiver (`tutti_general_midi::mpe::Receiver`)
//! and of a [`Sender`](tutti_mpe::sender::Sender). The zone layout of MPE 1.1 and its Configuration
//! Message are in `tutti-mpe`.
//!
//! [`enabled_zones`] reads the zones another device has on. [`OverlappingChannels`] refuses zones
//! that share a Channel. [`MessagesUsed`] says what the Profile asks for each kind of message, and
//! [`ControlTracker`] remembers the values a new note starts from.

mod expression;
mod layout;
mod overlapping_channels;
mod profile;
mod profile_zone;
mod response;
mod routing;
mod span;
mod tracker;
mod zone_set;

pub use expression::ExpressionController;
pub use overlapping_channels::{
    EnabledZones, OverlappingChannels, TableError, enabled_zones, strict_enabled_zones,
};
pub use profile::{ControllerSupport, Features, PitchBendSupport};
pub use profile_zone::Zone;
pub use response::{ChannelResponse, NoteStart};
pub use routing::{Direction, Message, MessagesUsed, Reach, Requirement, Role};
pub use span::{number_of_channels, reset_on_enter_or_leave, zone_from_number_of_channels};
pub use tracker::{ControlTracker, ControlValues, NoteControls};
pub use zone_set::{OverlapError, ZoneSet, ZoneSetError, Zoned};
