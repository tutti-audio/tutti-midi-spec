//! The number of Member Channels of a zone (M1-100 section 2.2.1).

use tutti_midi1::U7;
use tutti_units::Unit;

/// The number of Member Channels in an MPE zone, from 1 to 15 (M1-100 section 2.2.1: "Number of
/// Member MIDI Channels in the Zone").
///
/// The zone's Manager Channel is not counted. (The MPE Profile of MIDI-CI, M2-120, counts it;
/// do not add one here.) A count of 0 is not a zone: in an MPE Configuration Message it
/// deactivates one ([`mcm::Message::Deactivate`](crate::mcm::Message::Deactivate)).
///
/// # Examples
///
/// ```
/// use tutti_mpe::zone::MemberCount;
///
/// assert_eq!(MemberCount::new(15).map(MemberCount::get), Some(15));
/// assert_eq!(MemberCount::new(0), None);
/// assert_eq!(MemberCount::new(16), None);
/// ```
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
