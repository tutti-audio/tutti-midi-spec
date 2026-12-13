//! The MIDI-CI MPE Profile (M2-120): a zone per enabled Profile, [`ProfileZone`] and
//! [`ProfileZones`], with the Profile's Specific Data value ([`MpeFeatures`]) and the
//! expression controllers it names ([`MpeExpression`]).
//!
//! The MPE 1.1 zone layout, the Configuration Message and the bend ranges are
//! `tutti-midi-mpe`'s.

mod channels;
mod expression;
mod profile;
mod profile_zone;
mod response;
mod span;
mod zone_span;

pub use channels::MpeChannels;
pub use expression::MpeExpression;
pub use profile::{ControllerSupport, MpeFeatures, PitchBendSupport};
pub use profile_zone::{ProfileZone, ProfileZones, ProfileZonesError};
pub use response::ChannelResponse;
pub use span::{MpeOverlapError, MpeZoneSet};
pub use zone_span::{MpeZoneSpan, MpeZoneSpanError};
