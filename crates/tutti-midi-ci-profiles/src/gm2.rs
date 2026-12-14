//! Identifiers for the two General MIDI 2 Profiles: [`FunctionBlock`] (the whole Function
//! Block, M2-118) and [`SingleChannel`] (one Channel, M2-119).
//!
//! [`FunctionBlock`] has its Profile Id, the Function Block address every message of it
//! uses (M2-118 §3.3), the Channel count a Function Block gives it and the role each Channel
//! starts in. The Channel of [`SingleChannel`] is a Melody Channel. Read from a
//! [`tutti_midi_ci::profile_configuration::initiator::Table`] whether a peer has either enabled.
//!
//! The sound set, the controllers and the Mode messages are the General MIDI 2
//! specification's, which both Profiles adopt unchanged (M2-118 §3.1, M2-119
//! §3); a General MIDI 2 synthesizer is a device's side of the Profile, and
//! this crate has none. The original GM System On and Off messages are read by
//! `tutti_universal_sysex`'s universal messages; a device that turns General MIDI
//! on or off by them reports the change with Profile Enabled or Disabled
//! (M2-118 §3.2.1): [`FunctionBlock::state_after`] is the state it reports.

use tutti_ump::function_block::GroupsSpanned;

use tutti_midi_ci::header::DeviceId;
use tutti_midi_ci::profile_configuration as ci_profile;
use tutti_midi_ci::profile_configuration::id;
use tutti_midi_ci::profile_configuration::initiator as ci_profile_initiator;
use tutti_midi1::{MidiChannel, U7, U14};
use tutti_universal_sysex::gm;

use crate::common::Profile;
use crate::common::level_one;

/// What a Channel is in the General MIDI 2 Profile when General MIDI 2 turns on (General MIDI 2,
/// adopted by M2-118 §3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// A Melody Channel.
    Melody,
    /// A Rhythm Channel.
    Rhythm,
}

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
    #[must_use]
    pub fn channels(span: GroupsSpanned) -> ci_profile::NumberOfChannels {
        // At most 16 Groups of 16 Channels: within the 14 bits of the field.
        ci_profile::NumberOfChannels::from(U14::masked(
            u16::from(span.get()) * Self::CHANNELS_PER_GROUP.get(),
        ))
    }

    /// The Channel that starts as a Rhythm Channel in each Group: Channel 10
    /// (M2-118 §3.3).
    pub const RHYTHM_CHANNEL: MidiChannel = MidiChannel::new(9).unwrap();

    /// The role `channel` has in each Group when the Profile turns on: Channel
    /// 10 is a Rhythm Channel and the others Melody Channels (M2-118 §3.3).
    #[must_use]
    pub const fn default_role(channel: MidiChannel) -> Role {
        if channel.get() == Self::RHYTHM_CHANNEL.get() {
            Role::Rhythm
        } else {
            Role::Melody
        }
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
        match message {
            gm::Mode::SystemOn | gm::Mode::Level2SystemOn => ci_profile::State::Enabled,
            gm::Mode::SystemOff => ci_profile::State::Disabled,
        }
    }

    /// Returns `true` if the peer that `table` describes has the Profile enabled on its Function Block.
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
