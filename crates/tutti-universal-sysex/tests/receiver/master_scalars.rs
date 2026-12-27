//! The Master Volume and Balance beside the channels' own (M1 p.57).

use super::*;

/// The device-wide volume and balance and a channel's Volume (CC 7) and Balance (CC 8) are
/// each kept: none is written over another.
///
/// Spec: m1/device-control/channel-scalars-apart
#[test]
fn channel_volume_and_balance_are_apart_from_the_master_scalars() {
    let mut rig = Rig::new(config(poly(16)));
    let channel_scalars = |rig: &Rig| {
        [ControllerNumber::CHANNEL_VOLUME, ControllerNumber::BALANCE]
            .map(|number| rig.channel_state(0).controller(number))
    };
    let send = |rig: &mut Rig, number, value: u32| {
        let value = ControlValue::new(value << 25);
        rig.send(0, ChannelVoice::control_change(number, value));
    };
    send(&mut rig, ControllerNumber::CHANNEL_VOLUME, 10);
    send(&mut rig, ControllerNumber::BALANCE, 20);
    let channel = channel_scalars(&rig);
    for message in [
        device_control::Message::MasterVolume(U14::MIN),
        device_control::Message::MasterBalance(U14::MIN),
    ] {
        rig.universal(device_control(message));
    }
    assert_eq!(channel_scalars(&rig), channel);
    let master = *rig.receiver.master();
    send(&mut rig, ControllerNumber::CHANNEL_VOLUME, 100);
    send(&mut rig, ControllerNumber::BALANCE, 90);
    assert_eq!(*rig.receiver.master(), master);
    assert_ne!(channel_scalars(&rig), channel);
}
