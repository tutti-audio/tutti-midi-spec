//! The MIDI-CI MPE Profile (M2-120): a zone per enabled Profile, [`Zone`] and
//! [`ZoneSet`], with the Profile's Specific Data value ([`Features`]) and the
//! expression controllers it names ([`ExpressionController`]), the [`Sender`] that makes
//! MPE of MIDI 2.0, and the receive rules that make [`ZoneSet`] the
//! [`Layout`](tutti_mpe::receiver::Layout) of a
//! [`Receiver`](tutti_mpe::receiver::Receiver).
//!
//! The MPE 1.1 zone layout and the Configuration Message are
//! `tutti-mpe`'s.

mod expression;
mod member_choice;
mod overlapping_channels;
mod profile;
mod profile_zone;
mod receive;
mod response;
mod routing;
mod sender;
mod span;
mod tracker;
mod zone_set;

pub use expression::ExpressionController;
pub use member_choice::{Candidate, LeastActive, MemberChoice};
pub use overlapping_channels::{
    EnabledZones, OverlappingChannels, TableError, enabled_zones, strict_enabled_zones,
};
pub use profile::{ControllerSupport, Features, PitchBendSupport};
pub use profile_zone::Zone;
pub use response::{ChannelResponse, NoteStart};
pub use routing::{Direction, Message, MessagesUsed, Reach, Requirement, Role};
pub use sender::Sender;
pub use span::{
    assign_member, from_number_of_channels, number_of_channels, reset_on_enter_or_leave,
};
pub use tracker::{ControlTracker, ControlValues, NoteControls};
pub use zone_set::{OverlapError, ZoneSet, ZoneSetError, Zoned};
