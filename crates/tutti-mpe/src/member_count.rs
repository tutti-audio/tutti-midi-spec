//! The number of Member Channels of a zone.

use tutti_midi1::U7;
use tutti_units::Unit;

/// How many Member Channels an MPE zone claims: `1..=15`, the sixteen channels less the zone's own
/// Manager Channel (M1-100 section 2.2.1). A count of `0` is not a zone: in an MPE Configuration
/// Message it disables one ([`Mcm::Disable`](crate::Mcm::Disable)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(what = "within 1..=15", valid = |raw| raw >= 1 && raw <= 15))]
pub struct MemberCount(u8);

impl From<MemberCount> for U7 {
    /// The count as the data an MPE Configuration Message carries.
    fn from(count: MemberCount) -> Self {
        Self::masked(count.get())
    }
}
