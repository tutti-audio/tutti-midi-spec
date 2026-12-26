use crate::common::Profile as _;
use crate::gm2::FunctionBlock;
use crate::gm2::SingleChannel;
use std::num::NonZeroUsize;
use tutti_general_midi::channel::Role;
use tutti_general_midi::receiver::{Config, Receiver};
use tutti_midi_ci::Action;
use tutti_midi_ci::device;
use tutti_midi_ci::header::DeviceId;
use tutti_midi_ci::message;
use tutti_midi_ci::message::Decoded;
use tutti_midi_ci::profile_configuration as ci_profile;
use tutti_midi_ci::profile_configuration::responder::{SupportedProfile, SupportedProfiles};
use tutti_midi_ci::testing::sent;
use tutti_midi_ci::testing::{PEER, device, header_from};
use tutti_midi1::MidiChannel;
use tutti_ump::function_block::GroupsSpanned;
use tutti_ump::{Group, Instant};
use tutti_units::Semitones;
use tutti_universal_sysex::tuning::Capacity;

use tutti_midi_ci::testing::channel;
use tutti_midi_ci::testing::profile_table;

#[test]
fn the_function_block_profile_id_is_7e_00_00_01_01() {
    // M2-118 Table 4.
    assert_eq!(
        FunctionBlock::PROFILE_ID.to_bytes(),
        [0x7E, 0x00, 0x00, 0x01, 0x01]
    );
}

#[test]
fn the_single_channel_profile_id_is_7e_20_02_01_01() {
    // M2-119 Table 4.
    assert_eq!(
        SingleChannel::PROFILE_ID.to_bytes(),
        [0x7E, 0x20, 0x02, 0x01, 0x01]
    );
}

#[test]
fn the_function_block_profile_is_addressed_to_7f() {
    // M2-118 §3.3: Device ID 0x7F in every Profile Configuration message.
    assert_eq!(FunctionBlock::DEVICE_ID.get(), 0x7F);
}

#[test]
fn the_single_channel_profile_is_of_a_melody_channel() {
    // M2-119 §3: the Profile is of a Melody Channel.
    assert_eq!(SingleChannel::ROLE, Role::Melody);
}

/// Spec: m2-118/3.3#2
// M2-118 §3.3: 16 Channels for each Group the Function Block spans, up to 256.
#[test]
fn a_function_block_gives_16_channels_for_each_group_it_spans() {
    for (groups, channels) in [(1, 16), (3, 48), (7, 112), (16, 256)] {
        assert_eq!(
            FunctionBlock::channels(GroupsSpanned::new(groups).unwrap()),
            ci_profile::NumberOfChannels::new(channels).unwrap(),
            "{groups} Groups"
        );
    }
}

#[test]
fn the_function_block_profile_counts_only_when_enabled_on_the_block() {
    let on = profile_table(DeviceId::FunctionBlock, FunctionBlock::PROFILE_ID, true);
    assert!(FunctionBlock::is_enabled_on(&on));
    let off = profile_table(DeviceId::FunctionBlock, FunctionBlock::PROFILE_ID, false);
    assert!(!FunctionBlock::is_enabled_on(&off));
    let on_channel = profile_table(channel(0), FunctionBlock::PROFILE_ID, true);
    assert!(!FunctionBlock::is_enabled_on(&on_channel));
    let single = profile_table(DeviceId::FunctionBlock, SingleChannel::PROFILE_ID, true);
    assert!(!FunctionBlock::is_enabled_on(&single));
}

#[test]
fn the_single_channel_profile_counts_only_when_enabled_on_that_channel() {
    let on = profile_table(channel(4), SingleChannel::PROFILE_ID, true);
    assert!(SingleChannel::is_enabled_on(
        &on,
        MidiChannel::new(4).unwrap()
    ));
    assert!(!SingleChannel::is_enabled_on(
        &on,
        MidiChannel::new(5).unwrap()
    ));
    let off = profile_table(channel(4), SingleChannel::PROFILE_ID, false);
    assert!(!SingleChannel::is_enabled_on(
        &off,
        MidiChannel::new(4).unwrap()
    ));
    let block = profile_table(DeviceId::FunctionBlock, SingleChannel::PROFILE_ID, true);
    assert!(!SingleChannel::is_enabled_on(
        &block,
        MidiChannel::new(4).unwrap()
    ));
}

/// M2-118 §3.2.1: GM1 System On and GM2 System On turn General MIDI on and the device reports
/// Profile Enabled; GM System Off turns it off and the device reports Profile Disabled.
#[test]
fn the_original_gm_messages_report_the_profile_enabled_or_disabled() {
    use tutti_universal_sysex::gm;
    assert_eq!(
        FunctionBlock::state_after(gm::Mode::SystemOn),
        ci_profile::State::Enabled
    );
    assert_eq!(
        FunctionBlock::state_after(gm::Mode::Level2SystemOn),
        ci_profile::State::Enabled
    );
    assert_eq!(
        FunctionBlock::state_after(gm::Mode::SystemOff),
        ci_profile::State::Disabled
    );
}

/// The addresses and states of the Profile Enabled and Disabled Reports among `actions`.
fn reports(actions: &[Action<device::Event>]) -> Vec<(DeviceId, ci_profile::State)> {
    sent(actions)
        .into_iter()
        .filter_map(|m| match m {
            message::Message::ProfileConfiguration(ci_profile::Message::EnabledReport(r)) => {
                Some((r.header.device_id, ci_profile::State::Enabled))
            }
            message::Message::ProfileConfiguration(ci_profile::Message::DisabledReport(r)) => {
                Some((r.header.device_id, ci_profile::State::Disabled))
            }
            _ => None,
        })
        .collect()
}

/// The offer of the Function Block Profile in `state`.
fn offer_in(state: ci_profile::State) -> SupportedProfiles {
    let entry = SupportedProfile::new(ci_profile::NumberOfChannels::new(0).unwrap());
    let entry = match state {
        ci_profile::State::Enabled => entry.enabled(ci_profile::NumberOfChannels::new(0).unwrap()),
        ci_profile::State::Disabled => entry,
    };
    SupportedProfiles::try_from(vec![(
        FunctionBlock::DEVICE_ID,
        FunctionBlock::PROFILE_ID,
        entry,
    )])
    .unwrap()
}

/// M2-118 §3.2.1: GM1 System On and GM2 System On turn General MIDI on and the device reports
/// Profile Enabled; GM System Off turns it off and the device reports Profile Disabled. §3.3:
/// the Device ID of each message is 0x7F, the Function Block.
///
/// Spec: m2-118/3.2.1#3, m2-118/3.2.1#4, m2-118/3.3#1, m2-118/3.2.1#1
#[test]
fn a_device_reports_the_profile_enabled_or_disabled_by_the_original_gm_messages() {
    use tutti_universal_sysex::gm;
    let mut actions = Vec::new();
    let mut device = tutti_midi_ci::testing::device();
    device.set_supported_profiles(&offer_in(ci_profile::State::Disabled), &mut actions);
    for (mode, state) in [
        (gm::Mode::SystemOn, ci_profile::State::Enabled),
        (gm::Mode::SystemOff, ci_profile::State::Disabled),
        (gm::Mode::Level2SystemOn, ci_profile::State::Enabled),
    ] {
        actions.clear();
        device.set_supported_profiles(&offer_in(FunctionBlock::state_after(mode)), &mut actions);
        assert_eq!(
            reports(&actions),
            [(DeviceId::FunctionBlock, state)],
            "{mode:?}"
        );
    }
    assert_eq!(FunctionBlock::DEVICE_ID.get(), 0x7F);
}

/// M2-118 §3.2: a device that offers the Profile turns it on and off by the Profile
/// Configuration messages.
///
/// Spec: m2-118/3.2#1
#[test]
fn a_device_switches_the_profile_on_and_off() {
    let offer = SupportedProfiles::try_from(vec![(
        FunctionBlock::DEVICE_ID,
        FunctionBlock::PROFILE_ID,
        SupportedProfile::new(FunctionBlock::CHANNELS_PER_GROUP),
    )])
    .unwrap();
    let mut device = device();
    device.set_supported_profiles(&offer, &mut Vec::new());
    let header = header_from(PEER, FunctionBlock::DEVICE_ID);
    let destination = device.muid();
    let on = message::Message::ProfileConfiguration(ci_profile::Message::SetProfileOn(
        ci_profile::SetProfileOn {
            header,
            destination,
            profile: FunctionBlock::PROFILE_ID,
            channels: None,
        },
    ));
    let off = message::Message::ProfileConfiguration(ci_profile::Message::SetProfileOff(
        ci_profile::SetProfileOff {
            header,
            destination,
            profile: FunctionBlock::PROFILE_ID,
        },
    ));
    for (asked, state) in [
        (on, ci_profile::State::Enabled),
        (off, ci_profile::State::Disabled),
    ] {
        let mut actions = Vec::new();
        device.on_message(
            &Decoded::Message(asked),
            Instant::from_micros(0),
            &mut actions,
        );
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::Event(device::Event::SetProfile { profile, state: told, .. })
                if *profile == FunctionBlock::PROFILE_ID && *told == state
        )));
    }
}

/// M2-118 §3.3: over two Groups the Profile takes 16 Channels of each, and each Group has
/// its own General MIDI 2 Channel rules, so Channel 10 of both is a Rhythm Channel.
///
/// Spec: m2-118/3.3#3
#[test]
fn each_group_of_a_function_block_has_its_own_channel_rules() {
    let two = GroupsSpanned::new(2).unwrap();
    assert_eq!(FunctionBlock::channels(two).get(), 32);
    let config = Config::new(
        NonZeroUsize::new(8).unwrap(),
        Semitones::new(48.0),
        Capacity::DEFAULT,
    );
    for group in [6, 7] {
        let receiver = Receiver::<u32>::new(Group::new(group).unwrap(), config);
        let rhythm: Vec<u8> = (0..16)
            .filter(|&n| receiver.role(MidiChannel::new(n).unwrap()) == Role::Rhythm)
            .collect();
        assert_eq!(rhythm, [9]);
    }
}
