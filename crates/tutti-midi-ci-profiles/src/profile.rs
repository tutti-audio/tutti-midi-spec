//! The two shapes a Profile's identity takes here, one for a Profile of one Profile Id and one
//! for a Profile whose Level is part of its Id.
//!
//! A Profile Id (M2-102 §2.1) is a bank, a number, a version and a level, and every Profile
//! here is Version 1. A Profile whose specification defines one Level is a [`Spec`]: its
//! type holds the Id. One that defines several (Default Control Change Mapping, Drawbar Organ,
//! Default Drum Note Map) is a [`Levels`]: the Level enum is the type and each Level
//! has its own Id.

use tutti_midi_ci::{
    ProfileId, StandardProfile, header::DeviceId, profile as ci_profile,
    profile_initiator as ci_profile_initiator,
};
use tutti_midi1::{MidiChannel, U7};

/// The Profile Version of every Profile Id here (Table 4 of each Profile's specification).
const VERSION_ONE: U7 = U7::new(0x01).unwrap();

/// The Level of a Profile that defines one (Table 4 of its specification).
const LEVEL_ONE: U7 = U7::new(0x01).unwrap();

/// The Version 1 Profile Id of `bank` and `number` at `level`.
pub(crate) const fn standard(bank: U7, number: U7, level: U7) -> ProfileId {
    ProfileId::Standard(StandardProfile::new(bank, number, VERSION_ONE, level))
}

/// The Version 1, Level 1 Profile Id of `bank` and `number`.
pub(crate) const fn level_one(bank: U7, number: U7) -> ProfileId {
    standard(bank, number, LEVEL_ONE)
}

/// Whether `profile` is enabled at `address` in `table`.
fn enabled(table: &ci_profile_initiator::Table, address: DeviceId, profile: ProfileId) -> bool {
    table
        .get(address, profile)
        .is_some_and(|entry| entry.state() == ci_profile::State::Enabled)
}

/// A Profile whose specification defines one Profile Id.
pub trait Spec {
    /// The Profile Id (Table 4 of the Profile's specification).
    const PROFILE: ProfileId;

    /// Whether the Profile is enabled at `address` in `table`.
    #[must_use]
    fn enabled_at(table: &ci_profile_initiator::Table, address: DeviceId) -> bool {
        enabled(table, address, Self::PROFILE)
    }

    /// Whether the Profile is enabled on `channel` in `table`: a Profile that works on a Channel
    /// counts only a Channel address.
    #[must_use]
    fn enabled_on(table: &ci_profile_initiator::Table, channel: MidiChannel) -> bool {
        Self::enabled_at(table, DeviceId::Channel(channel))
    }
}

/// The Levels of a Profile whose Profile Id carries its Level.
pub trait Levels: Copy + Sized + 'static {
    /// Every Level, the most complete first.
    const LEVELS: &'static [Self];

    /// The Profile Id of the Profile at this Level.
    #[must_use]
    fn profile(self) -> ProfileId;

    /// The Level `profile` is the Id of, or `None` for any other Profile.
    #[must_use]
    fn of_profile(profile: ProfileId) -> Option<Self> {
        Self::LEVELS
            .iter()
            .copied()
            .find(|level| level.profile() == profile)
    }

    /// The most complete Level of the Profile enabled at `address` in `table`, or `None` when no
    /// Level is.
    #[must_use]
    fn enabled_at(table: &ci_profile_initiator::Table, address: DeviceId) -> Option<Self> {
        Self::LEVELS
            .iter()
            .copied()
            .find(|level| enabled(table, address, level.profile()))
    }

    /// The most complete Level of the Profile enabled on `channel` in `table`, or `None` when no
    /// Level is.
    #[must_use]
    fn enabled_on(table: &ci_profile_initiator::Table, channel: MidiChannel) -> Option<Self> {
        Self::enabled_at(table, DeviceId::Channel(channel))
    }
}
