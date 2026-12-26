use alloc::borrow::ToOwned;
use alloc::string::String;
use core::fmt;
use tutti_midi_derive::CheckedText;

use tutti_ump::unicode::BoundedText;
use tutti_units::Unit;

use crate::header::{self, ResourceId};
use crate::property::integer;

/// A time in seconds since 1 January 1970 UTC, not counting leap seconds (M2-111 §2.3).
///
/// It is the `timestamp` of a state. The largest value is the largest JSON integer the crate reads.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::state::UnixSeconds;
///
/// assert_eq!(UnixSeconds::new(1_700_000_000).unwrap().get(), 1_700_000_000);
/// assert_eq!(UnixSeconds::new(u64::MAX), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(bits = 63))]
pub struct UnixSeconds(u64);

/// The size of a state in bytes, the `size` of a StateList entry (M2-111 §2.3).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::state::StateSize;
///
/// assert_eq!(StateSize::new(512).unwrap().get(), 512);
/// assert_eq!(StateSize::new(u64::MAX), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a state size (below 2^63)",
    valid = |raw| raw <= 0x7FFF_FFFF_FFFF_FFFF
))]
pub struct StateSize(u64);

/// The id of a state: 1 to 36 ASCII letters, digits or `_` (M2-111 §2.3).
///
/// The spec says lowercase only, but its own examples such as `fullState` have capitals. So
/// capitals are accepted, and the characters are those of a Resource ID.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::state::StateId;
///
/// assert!(StateId::new("buffer").is_some());
/// assert!(StateId::new("full state").is_none());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = header::TextError, check = |t| ResourceId::try_from(t).map(drop))]
pub struct StateId(BoundedText<1, 36>);

/// A mark the device gives to the content of a state, the `stateRev` (M2-111 §2.3, §3.1.1).
///
/// It can be any text. It changes when the content does.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::state::StateRev;
///
/// assert_eq!(StateRev::from("r7").as_str(), "r7");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(from = "String", into = "String"))]
pub struct StateRev(String);

impl StateRev {
    /// Returns the text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for StateRev {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl From<String> for StateRev {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl From<StateRev> for String {
    fn from(state_rev: StateRev) -> String {
        state_rev.0
    }
}

impl fmt::Display for StateRev {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl StateId {
    /// `fullState`: the state with all of a device's settings (M2-111 Appendix A).
    pub const FULL_STATE: Self = {
        let Ok(text) = BoundedText::new("fullState") else {
            panic!("fullState fits the bounds");
        };
        Self(text)
    };

    /// Returns the `resId` that a request for this state names.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_pe::resource::state::StateId;
    ///
    /// assert_eq!(StateId::FULL_STATE.resource_id().as_str(), "fullState");
    /// ```
    #[must_use]
    pub fn resource_id(&self) -> ResourceId {
        // A state id is a subset of a Resource ID, which a test holds.
        ResourceId::new(self.as_str()).unwrap_or_else(|| unreachable!("a state id is a resId"))
    }
}

pub(super) fn integer_json(value: u64) -> header::Json {
    // Both ranged types stop at `i64::MAX`.
    header::Json::Integer(i64::try_from(value).unwrap_or(i64::MAX))
}

pub(super) fn unix_seconds(json: &header::Json) -> Option<UnixSeconds> {
    UnixSeconds::new(u64::try_from(integer(json)?).ok()?)
}
