//! The two General MIDI 2 Profiles: a whole Function Block, or one Channel.
//!
//! *General MIDI 2* is a standard set of sounds and controls, so that a song plays the same on any
//! synthesizer that follows it. A *Function Block* is a part of a device with its own Channels,
//! such as one sound engine. [`FunctionBlock`] is the Profile for a whole one (M2-118) and
//! [`SingleChannel`] for one Channel (M2-119).
//!
//! The sounds, controllers and mode messages are those of the General MIDI 2 specification, which
//! both Profiles take unchanged (M2-118 section 3.1, M2-119 section 3). This crate does not play
//! them; a synthesizer does. [`tutti_general_midi`] has the role each Channel starts in
//! ([`default_role`](tutti_general_midi::channel::default_role)); M2-118 section 3.3 applies it to
//! each Group of 16 Channels.
//!
//! The older GM System On and Off messages are read by `tutti_universal_sysex`. A device that
//! switches General MIDI on or off because of one reports it with a Profile Enabled or Disabled
//! message (M2-118 section 3.2.1): [`FunctionBlock::state_after`] is the state it reports.

use tutti_ump::function_block::GroupsSpanned;

use tutti_general_midi::channel::Role;
use tutti_general_midi::system_message::Status;
use tutti_midi_ci::header::DeviceId;
use tutti_midi_ci::profile_configuration as ci_profile;
use tutti_midi_ci::profile_configuration::id;
use tutti_midi_ci::profile_configuration::initiator as ci_profile_initiator;
use tutti_midi1::{U7, U14};
use tutti_universal_sysex::gm;

use crate::common::Profile;
use crate::common::level_one;

/// The General MIDI 2 Function Block Profile (M2-118).
///
/// This type has no values; it only carries the Profile Id and the `is_enabled_on` check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FunctionBlock {}

impl Profile for FunctionBlock {
    /// The Profile Id (M2-118 §3.4, Table 4): bank `0x00`, number `0x00`, version
    /// `0x01`, level `0x01`.
    const PROFILE_ID: id::Id = level_one(U7::MIN, U7::MIN);
}

impl FunctionBlock {
    /// The Device ID of every Profile Configuration message of the Profile:
    /// `0x7F`, the Function Block (M2-118 §3.3).
    pub const DEVICE_ID: DeviceId = DeviceId::FunctionBlock;

    /// The Channels of one Group: 16 (M2-118 §3.3).
    pub const CHANNELS_PER_GROUP: ci_profile::NumberOfChannels =
        ci_profile::NumberOfChannels::new(16).unwrap();

    /// How many Channels a Function Block that spans `span` Groups gives the Profile:
    /// 16 for each Group, a multiple of 16 from 16 to 256 (M2-118 §3.3).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::gm2::FunctionBlock;
    /// use tutti_ump::function_block::GroupsSpanned;
    ///
    /// let two_groups = GroupsSpanned::new(2).unwrap();
    /// assert_eq!(FunctionBlock::channels(two_groups).get(), 32);
    /// ```
    #[must_use]
    pub fn channels(span: GroupsSpanned) -> ci_profile::NumberOfChannels {
        // At most 16 Groups of 16 Channels: within the 14 bits of the field.
        ci_profile::NumberOfChannels::from(U14::masked(
            u16::from(span.get()) * Self::CHANNELS_PER_GROUP.get(),
        ))
    }

    /// Returns the state a device reports after it has switched General MIDI on or off with a
    /// GM System On or Off message: [`ci_profile::State::Enabled`] after GM1 or GM2 System On,
    /// [`ci_profile::State::Disabled`] after GM System Off. The device sends it as a Profile
    /// Enabled or Disabled message (M2-118 §3.2.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci::profile_configuration::State;
    /// use tutti_midi_ci_profiles::gm2::FunctionBlock;
    /// use tutti_universal_sysex::gm::Mode;
    ///
    /// assert_eq!(FunctionBlock::state_after(Mode::Level2SystemOn), State::Enabled);
    /// assert_eq!(FunctionBlock::state_after(Mode::SystemOff), State::Disabled);
    /// ```
    #[must_use]
    pub const fn state_after(message: gm::Mode) -> ci_profile::State {
        match Status::from_mode(message) {
            Status::Level1 | Status::Level2 => ci_profile::State::Enabled,
            Status::Initialized => ci_profile::State::Disabled,
        }
    }

    /// Returns `true` if the peer that `table` describes has the Profile enabled on its Function
    /// Block.
    ///
    /// # Examples
    ///
    /// The example on [`Profile`] shows the same check for a Channel.
    #[must_use]
    pub fn is_enabled_on(table: &ci_profile_initiator::Table) -> bool {
        Self::is_enabled_at(table, Self::DEVICE_ID)
    }
}

/// The General MIDI 2 Single Channel Profile (M2-119).
///
/// This type has no values; it only carries the Profile Id and the `is_enabled_on` check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SingleChannel {}

/// The Profile Number Bank of the Single Channel Profile (M2-119 Table 4).
const SINGLE_CHANNEL_BANK: U7 = U7::new(0x20).unwrap();
/// Its Profile Number.
const SINGLE_CHANNEL_NUMBER: U7 = U7::new(0x02).unwrap();

impl Profile for SingleChannel {
    /// The Profile Id (M2-119 §3.2, Table 4): bank `0x20`, number `0x02`, version
    /// `0x01`, level `0x01`.
    const PROFILE_ID: id::Id = level_one(SINGLE_CHANNEL_BANK, SINGLE_CHANNEL_NUMBER);
}

impl SingleChannel {
    /// The role of the Channel: a Melody Channel. Switching to a Rhythm
    /// Channel is outside the Profile (M2-119 §3.1.1).
    pub const ROLE: Role = Role::Melody;
}

#[cfg(test)]
mod tests;
