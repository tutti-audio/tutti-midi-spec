//! The MIDI-CI MPE Profile (M2-120): a zone per enabled Profile, [`ProfileZone`] and
//! [`ZoneSet`], with the Profile's Specific Data value ([`MpeFeatures`]) and the
//! expression controllers it names ([`MpeExpression`]).
//!
//! The MPE 1.1 zone layout, the Configuration Message and the bend ranges are
//! `tutti-midi-mpe`'s.

mod channels;
mod expression;
mod profile;
mod profile_zone;
mod response;
mod routing;
mod tracker;
mod zone_set;
mod zone_span;

pub use channels::MpeChannels;
pub use expression::MpeExpression;
pub use profile::{ControllerSupport, MpeFeatures, PitchBendSupport};
pub use profile_zone::ProfileZone;
pub use response::{ChannelResponse, NoteStart};
pub use routing::{MpeDirection, MpeMessage, MpeReach, MpeRole, MpeRouting, Requirement};
pub use tracker::{MpeControlTracker, MpeControlValues, MpeNoteControls};
pub use zone_set::{MpeOverlapError, ZoneSet, ZoneSetError, Zoned};
pub use zone_span::{MpeZoneSpan, MpeZoneSpanError};
