//! The channels that take Channel Coarse Tuning (`Config::coarse_tuning_channels`).

use tutti_midi_receiver::{ResetList, ResetLists, ResetSetting, ResetValues, Unlisted};
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{DataEntry, Rpn};

use super::*;

/// Channel 10, which a DLS Level 1 device leaves out.
const LEFT_OUT: u8 = 9;

/// A Reset All Controllers list that gives three semitones up.
static COARSE_UP: ResetList = ResetList {
    controllers: &[],
    parameters: &[],
    settings: &[ResetSetting::CoarseTuning(DataEntry::from_u14(
        tutti_midi1::U14::new(67 << 7).unwrap(),
    ))],
    unlisted: Unlisted::Rp015,
    values: ResetValues::Any,
};

/// A receiver whose Channel 10 takes no coarse tuning, with every other channel as `POLY`.
fn config() -> Config {
    let mut config = POLY;
    let all_but = MidiChannel::all().filter(|&on| on != channel(LEFT_OUT));
    config.coarse_tuning_channels = all_but.collect();
    config
}

/// Three semitones up, as RPN 2 says it.
fn up() -> ChannelVoice {
    ChannelVoice::RegisteredController {
        controller: Rpn::CHANNEL_COARSE_TUNING,
        value: ControlValue::new(67 << 25),
    }
}

/// The coarse tuning of each of channel 1 and channel 10.
fn tunings(receiver: &Receiver<u32>) -> [f64; 2] {
    [0, LEFT_OUT].map(|on| receiver.channel(channel(on)).channel_tuning().get())
}

/// Spec: dls-1/p.16#1
#[test]
fn a_channel_left_out_takes_no_coarse_tuning() {
    let relative = ChannelVoice::RelativeRegisteredController {
        controller: Rpn::CHANNEL_COARSE_TUNING,
        data: 1 << 25,
    };
    for message in [up(), relative] {
        let mut rig = Rig::new(config());
        for on in [0, LEFT_OUT] {
            rig.send(on, message);
        }
        let expected = if message == up() { 3.0 } else { 1.0 };
        assert_eq!(tunings(&rig.receiver), [expected, 0.0]);
    }
}

#[test]
fn a_start_gives_no_coarse_tuning_to_a_channel_left_out() {
    let mut tuned = Rig::new(POLY);
    tuned.send(0, up());
    let tuned = *tuned.receiver.channel(channel(0));

    let mut own = config();
    own.start = tuned;
    let mut receiver = Receiver::<u32>::new(Group::MIN, own);
    assert_eq!(tunings(&receiver), [3.0, 0.0]);
    receiver.reset();
    assert_eq!(tunings(&receiver), [3.0, 0.0]);

    let mut receiver = Receiver::<u32>::new(Group::MIN, config());
    for on in [0, LEFT_OUT] {
        receiver.set_start(channel(on), &tuned);
    }
    assert_eq!(tunings(&receiver), [3.0, 0.0]);
    assert_eq!(
        receiver.start(channel(LEFT_OUT)).channel_tuning().get(),
        0.0
    );
    receiver.reset_channel(channel(LEFT_OUT));
    assert_eq!(tunings(&receiver), [3.0, 0.0]);
}

#[test]
fn a_copy_and_a_reset_list_give_none() {
    let mut rig = Rig::new(config());
    rig.send(0, up());
    rig.receiver
        .copy_channel(channel(0), channel(LEFT_OUT), |_, _| Semitones::new(0.0));
    assert_eq!(tunings(&rig.receiver), [3.0, 0.0]);

    let mut lists = ResetLists::NONE;
    lists.push(&COARSE_UP).unwrap();
    for on in [0, LEFT_OUT] {
        rig.receiver.set_reset_lists(channel(on), lists);
        let reset = ControllerNumber::RESET_ALL_CONTROLLERS;
        rig.send(on, ChannelVoice::control_change(reset, ControlValue::MIN));
    }
    assert_eq!(tunings(&rig.receiver), [3.0, 0.0]);
}

/// A chase onto a target that takes coarse tuning everywhere writes it where the source has it
/// and nowhere else.
#[test]
fn a_chase_writes_no_coarse_tuning_to_a_channel_left_out() {
    let mut rig = Rig::new(config());
    for on in [0, LEFT_OUT] {
        rig.send(on, up());
    }
    let mut written = Vec::new();
    rig.receiver.chase(|packet| written.push(packet));
    let to: Vec<_> = written
        .iter()
        .filter_map(|packet| match packet.decode() {
            Ok(tutti_ump::Message::Midi2ChannelVoice(
                address,
                ChannelVoice::RegisteredController { controller, .. },
            )) if controller == Rpn::CHANNEL_COARSE_TUNING => Some(address.channel.get()),
            _ => None,
        })
        .collect();
    assert_eq!(to, [0]);
}

#[test]
fn a_restore_brings_none() {
    let mut tuned = Rig::new(POLY);
    tuned.send(LEFT_OUT, up());
    let saved = tuned.receiver.checkpoint();
    let mut receiver = Receiver::<u32>::new(Group::MIN, config());
    receiver.restore(&saved).unwrap();
    assert_eq!(tunings(&receiver), [0.0, 0.0]);
}
