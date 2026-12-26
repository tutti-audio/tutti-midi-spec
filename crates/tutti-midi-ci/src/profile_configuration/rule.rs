//! [`Rule`]: your say in whether a Profile may be turned on.
//!
//! Some Profiles must not be on together. The zones of the MPE Profile may not share a Channel
//! (M2-120 §3.4), for one. What may go together is up to each Profile (M2-102). The rules of the
//! Profiles in the MIDI specifications are in the `tutti-midi-ci-profiles` crate.

use core::fmt;

use super::id;
use crate::header::DeviceId;
use crate::profile_configuration;

/// A check made before a Profile is turned on, by a peer or by your own list.
///
/// Give it to a device with [`Builder::profile_rule`](crate::device::Builder::profile_rule).
/// Without one, [`AdmitAll`] is used.
///
/// See M2-101 §7.8 (Set Profile On).
///
/// # Examples
///
/// A rule that allows only one Profile on at an address:
///
/// ```
/// use tutti_midi_ci::header::DeviceId;
/// use tutti_midi_ci::profile_configuration::{id::Id, NumberOfChannels};
/// use tutti_midi_ci::profile_configuration::initiator::Table;
/// use tutti_midi_ci::profile_configuration::rule::Rule;
///
/// #[derive(Debug)]
/// struct OnePerAddress;
///
/// impl Rule for OnePerAddress {
///     fn admit(&self, enabled: &Table, address: DeviceId, _: Id, _: NumberOfChannels) -> bool {
///         enabled.profiles(address).all(|(_, entry)| entry.channels().is_none())
///     }
/// }
///
/// // Nothing is on yet, so anything is allowed.
/// let id = Id::from_bytes([0x7E, 0x31, 0x00, 0x01, 0x01]).unwrap();
/// let one = NumberOfChannels::new(1).unwrap();
/// assert!(OnePerAddress.admit(&Table::default(), DeviceId::FunctionBlock, id, one));
/// ```
pub trait Rule: fmt::Debug + Send + Sync {
    /// Returns `true` if `profile` may be turned on at `address` with `channels` Channels.
    ///
    /// `enabled` is what is on now. The entry for `profile` at `address`, if any, is being replaced
    /// and does not count.
    fn admit(
        &self,
        enabled: &profile_configuration::initiator::Table,
        address: DeviceId,
        profile: id::Id,
        channels: profile_configuration::NumberOfChannels,
    ) -> bool;
}

/// The [`Rule`] that allows every Profile. A device uses it until given another.
///
/// See M2-101 §7.8 (Set Profile On).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AdmitAll;

impl Rule for AdmitAll {
    fn admit(
        &self,
        _: &profile_configuration::initiator::Table,
        _: DeviceId,
        _: id::Id,
        _: profile_configuration::NumberOfChannels,
    ) -> bool {
        true
    }
}
