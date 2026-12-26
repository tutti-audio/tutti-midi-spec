//! What two devices tell each other before Property Exchange (M2-101 §8.5, §8.6).

use core::fmt;
use tutti_units::Unit;

use tutti_midi1::U7;

/// How many requests a device takes at once: 1 to 127 (M2-101 Tables 30 and 32, M2-103 §5.3).
///
/// A device that takes one, the default (§8.4), says 1. The other side asks no more than that
/// many at once (M2-103 §5.3). There are 128 Request IDs, but this field stops at 127.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::property_exchange::SimultaneousRequests;
///
/// assert_eq!(SimultaneousRequests::ONE.get(), 1);
/// assert!(SimultaneousRequests::new(0).is_none());
/// assert!(SimultaneousRequests::new(128).is_none());
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a simultaneous request count (1 to 127)",
    valid = |raw| raw >= 1 && raw <= 127
))]
pub struct SimultaneousRequests(u8);

impl SimultaneousRequests {
    /// The fewest, 1.
    pub const MIN: u8 = 1;
    /// The most, 127.
    pub const MAX: u8 = 127;
    /// One at a time, the default (M2-101 §8.4).
    pub const ONE: Self = Self::new(1).unwrap();
}

impl fmt::Display for SimultaneousRequests {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.get().fmt(f)
    }
}

/// The version of the Property Exchange rules a device follows (M2-101 §8.5, Table 31).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Version {
    /// The Major Version.
    pub major: U7,
    /// The Minor Version.
    pub minor: U7,
}

impl Version {
    /// Versions 1.0 and 1.1 of the Common Rules, both sent as `0x00`, `0x00` (Table 31).
    pub const COMMON_RULES_1_1: Self = Self {
        major: U7::MIN,
        minor: U7::MIN,
    };
}

/// The fields of a Property Exchange Capabilities message (M2-101 Tables 30 and 32).
///
/// A device on Message Format Version 1 stops after the request count, so `version` is `None`.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci::property_exchange::{Capabilities, SimultaneousRequests, Version};
///
/// let ours = Capabilities::new(SimultaneousRequests::new(4).unwrap());
/// assert_eq!(ours.version, Some(Version::COMMON_RULES_1_1));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Capabilities {
    /// How many requests the sender takes at once.
    pub simultaneous_requests: SimultaneousRequests,
    /// The rules version, `None` from a Message Format Version 1 device.
    pub version: Option<Version>,
}

impl Capabilities {
    /// Creates the capabilities of a device that takes `requests` at once and follows Common Rules
    /// 1.1.
    ///
    /// See the [`Capabilities`] example.
    #[must_use]
    pub const fn new(requests: SimultaneousRequests) -> Self {
        Self {
            simultaneous_requests: requests,
            version: Some(Version::COMMON_RULES_1_1),
        }
    }

    pub(crate) fn encode_body(&self, out: &mut impl Extend<u8>) {
        out.extend([self.simultaneous_requests.get()]);
        if let Some(version) = self.version {
            out.extend([version.major.get(), version.minor.get()]);
        }
    }

    /// The fields of a body, or `None` for a count of 0, a byte with its top bit
    /// set, or one version byte without the other. Bytes after the version are
    /// the fields of a later Message Format Version and are ignored (M2-101 §5.3).
    pub(crate) fn decode_body(body: &[u8]) -> Option<Self> {
        let (requests, version) = match body {
            [requests] => (*requests, None),
            [requests, major, minor, ..] => (
                *requests,
                Some(Version {
                    major: U7::new(*major)?,
                    minor: U7::new(*minor)?,
                }),
            ),
            _ => return None,
        };
        Some(Self {
            simultaneous_requests: SimultaneousRequests::new(requests)?,
            version,
        })
    }
}

#[cfg(test)]
mod tests;
