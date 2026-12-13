//! The MIDI-CI MPE Profile (M2-120): a zone per enabled Profile, [`Zone`] and
//! [`ZoneSet`], with the Profile's Specific Data value ([`Features`]) and the
//! expression controllers it names ([`Expression`]).
//!
//! The MPE 1.1 zone layout and the Configuration Message are
//! `tutti-mpe`'s.

mod channels;
mod expression;
mod profile;
mod profile_zone;
mod response;
mod routing;
mod tracker;
mod zone_set;
mod zone_span;

pub use channels::Channels;
pub use expression::Expression;
pub use profile::{ControllerSupport, Features, PitchBendSupport};
pub use profile_zone::Zone;
pub use response::{ChannelResponse, NoteStart};
pub use routing::{Direction, Message, Reach, Requirement, Role, Routing};
pub use tracker::{ControlTracker, ControlValues, NoteControls};
pub use zone_set::{OverlapError, ZoneSet, ZoneSetError, Zoned};
pub use zone_span::{ZoneSpan, ZoneSpanError};
