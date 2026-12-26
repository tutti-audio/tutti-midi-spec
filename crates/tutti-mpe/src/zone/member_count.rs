//! [`MemberCount`], how many Member Channels a zone has (M1-100 section 2.2.1).

use tutti_midi1::U7;
use tutti_units::Unit;

/// How many Member Channels a zone has, from 1 to 15.
///
/// This is the number of notes that can each move on their own. The Manager Channel is not
/// counted. The MPE Profile of MIDI-CI (M2-120) does count it, so do not add one here.
///
/// A count of 0 is not a zone. In an MPE Configuration Message it turns a zone off
/// ([`mcm::Message::Deactivate`](crate::mcm::Message::Deactivate)).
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
///
/// Specification: M1-100 section 2.2.1, "Number of Member MIDI Channels in the Zone".
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(what = "within 1..=15", valid = |raw| raw >= 1 && raw <= 15))]
pub struct MemberCount(u8);

impl From<MemberCount> for U7 {
    /// The count as the data byte of an MPE Configuration Message.
    fn from(count: MemberCount) -> Self {
        Self::masked(count.get())
    }
}
