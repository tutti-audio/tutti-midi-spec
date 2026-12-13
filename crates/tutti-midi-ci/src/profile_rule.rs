//! The rule a device applies before it enables a Profile, supplied by the Profile's own
//! specification.
//!
//! M2-102 leaves to a Profile's specification what may be enabled alongside what already is: the
//! MPE Profile's zones share no Channel (M2-120 §3.4), for one. The Responder asks a
//! [`Rule`] before it enables a Profile and takes the answer; the rules of the Profiles
//! are the crates of those Profiles'.

use std::fmt;

use {
    super::ProfileId,
    crate::{header::DeviceId, profile, profile_initiator},
};

/// What a Responder asks before it enables a Profile for a Set Profile On or an offer.
pub trait Rule: fmt::Debug + Send + Sync {
    /// Whether `profile` may be enabled at `address` for `channels` Channels, while the Profiles
    /// `enabled` are. `enabled` is the device's table as it is: the entry of `profile` at
    /// `address`, if it has one, is the one being replaced and does not count.
    fn admit(
        &self,
        enabled: &profile_initiator::Table,
        address: DeviceId,
        profile: ProfileId,
        channels: profile::Channels,
    ) -> bool;
}

/// The rule that admits every Profile: what a Responder applies until it is given another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AdmitAll;

impl Rule for AdmitAll {
    fn admit(
        &self,
        _: &profile_initiator::Table,
        _: DeviceId,
        _: ProfileId,
        _: profile::Channels,
    ) -> bool {
        true
    }
}
