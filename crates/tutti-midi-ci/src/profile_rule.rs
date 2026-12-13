//! A check a device makes before it enables a Profile.
//!
//! M2-102 leaves to each Profile's specification what may be enabled alongside the Profiles
//! already enabled: the zones of the MPE Profile may not share a Channel (M2-120 §3.4), for
//! one. A device asks its [`Rule`] before it enables a Profile and refuses when the rule says
//! no. The rules of the Profiles defined by the MIDI specifications are in the
//! `tutti-midi-ci-profiles` crate.

use std::fmt;

use {
    super::ProfileId,
    crate::{header::DeviceId, profile, profile_initiator},
};

/// A check made before a Profile is enabled, whether by a peer's Set Profile On or by the
/// device's own offer.
///
/// Some Profiles must not be enabled together (for example, MPE zones may not share a
/// Channel). Implement this trait to refuse such a combination, and give it to the device
/// with [`Builder::profile_rule`](crate::device::Builder::profile_rule).
///
/// # Examples
///
/// A rule that enables a Profile only at an address where no other Profile is enabled:
///
/// ```
/// use tutti_midi_ci::header::DeviceId;
/// use tutti_midi_ci::profile::Channels;
/// use tutti_midi_ci::profile_initiator::Table;
/// use tutti_midi_ci::profile_rule::Rule;
/// use tutti_midi_ci::ProfileId;
///
/// #[derive(Debug)]
/// struct OnePerAddress;
///
/// impl Rule for OnePerAddress {
///     fn admit(&self, enabled: &Table, address: DeviceId, _: ProfileId, _: Channels) -> bool {
///         enabled
///             .profiles(address)
///             .all(|(_, entry)| entry.channels().is_none())
///     }
/// }
///
/// // Nothing is enabled in an empty table, so any Profile is admitted.
/// let id = ProfileId::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
/// assert!(OnePerAddress.admit(&Table::default(), DeviceId::FunctionBlock, id, Channels::new(1).unwrap()));
/// ```
pub trait Rule: fmt::Debug + Send + Sync {
    /// Returns `true` if `profile` may be enabled at `address` for `channels` Channels.
    ///
    /// `enabled` is the device's table of Profiles. The entry for `profile` at `address`, if
    /// there is one, is the one being replaced and does not count.
    fn admit(
        &self,
        enabled: &profile_initiator::Table,
        address: DeviceId,
        profile: ProfileId,
        channels: profile::Channels,
    ) -> bool;
}

/// A [`Rule`] that allows every Profile. A device uses it until it is given another rule.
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
