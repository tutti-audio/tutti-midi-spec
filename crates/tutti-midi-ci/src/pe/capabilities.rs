//! The Property Exchange Capabilities exchange (M2-101 §8.5, §8.6) and the
//! sub-ID#2 messages Property Exchange travels in (M2-101 §8.1).
//!
//! The two devices report how many requests each takes at once and which
//! version of the Common Rules for Property Exchange it follows. The reply
//! to the Inquiry holds the same two fields as the Inquiry.

use std::fmt;
use tutti_units::Unit;

use tutti_midi1::U7;

/// The sub-ID#2 byte of the Inquiry: Property Exchange Capabilities message, `0x30` (M2-101 §8.5). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_PE_CAPABILITIES_INQUIRY: U7 = U7::new(0x30).unwrap();
/// The sub-ID#2 byte of the Reply to Property Exchange Capabilities message, `0x31` (M2-101 §8.6). It names the message type inside a MIDI-CI payload.
pub const SUB_ID2_PE_CAPABILITIES_REPLY: U7 = U7::new(0x31).unwrap();
/// The sub-ID#2 byte of the Notify message, `0x3F` (M2-101 §8.13, Table 39). It names the message type inside a MIDI-CI payload.
/// Notify is superseded by ACK and NAK but is still read (M2-103 §12).
pub const SUB_ID2_PE_NOTIFY: U7 = U7::new(0x3F).unwrap();

/// The Number of Simultaneous Property Exchange Requests Supported: 1 to 127.
///
/// The field is one 7-bit byte, so the count stops at 127 although there are 128
/// Request IDs (M2-101 Tables 30 and 32, M2-103 §5.3); a device that supports one
/// request, the default (§8.4), reports 1. A device uses no more requests than
/// the other reports (M2-103 §5.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a simultaneous request count (1 to 127)",
    valid = |raw| raw >= 1 && raw <= 127
))]
pub struct SimultaneousRequests(u8);

impl SimultaneousRequests {
    /// The fewest, 1.
    pub const MIN: u8 = 1;
    /// The most a 7-bit field reports, 127.
    pub const MAX: u8 = 127;
    /// One request at a time, the default of a device (M2-101 §8.4).
    pub const ONE: Self = Self::new(1).unwrap();
}

impl fmt::Display for SimultaneousRequests {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.get().fmt(f)
    }
}

/// The version of the Common Rules for MIDI-CI Property Exchange a device
/// follows: the Property Exchange Major and Minor Version fields (M2-101 §8.5,
/// Table 31). Both are 7-bit bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Version {
    /// The Major Version.
    pub major: U7,
    /// The Minor Version.
    pub minor: U7,
}

impl Version {
    /// Common Rules versions 1.0 and 1.1, which Table 31 gives `0x00` and `0x00`.
    pub const COMMON_RULES_1_1: Self = Self {
        major: U7::MIN,
        minor: U7::MIN,
    };
}

/// The fields of a Property Exchange Capabilities message, an Inquiry or its
/// Reply (M2-101 Tables 30 and 32).
///
/// A device whose Message Format Version is 1 stops after the request count: the
/// version fields were added in Message Format Version 2, so `version` is
/// `None` for such a device, and a device writes the fields it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Capabilities {
    /// How many requests the sender takes at once.
    pub requests: SimultaneousRequests,
    /// The Property Exchange version the sender follows, absent from a Message
    /// Format Version 1 message.
    pub version: Option<Version>,
}

impl Capabilities {
    /// A device that takes `requests` at once and follows Common Rules 1.1,
    /// in the form of Message Format Version 2.
    #[must_use]
    pub const fn new(requests: SimultaneousRequests) -> Self {
        Self {
            requests,
            version: Some(Version::COMMON_RULES_1_1),
        }
    }

    pub(crate) fn encode_body(&self, out: &mut impl Extend<u8>) {
        out.extend([self.requests.get()]);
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
            requests: SimultaneousRequests::new(requests)?,
            version,
        })
    }
}

#[cfg(test)]
mod tests;
