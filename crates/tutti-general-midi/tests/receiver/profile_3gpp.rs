//! A General MIDI 2 device as the device of the SP-MIDI 5-24 Note Profile for 3GPP (RP-035).

use tutti_midi1::channel_voice::Message;
use tutti_ump::Ump;
use tutti_units::Normalized;
use tutti_universal_sysex::scalable_polyphony::{ChannelMip, MipTable, MipValue};

use super::protocol::feed;
use super::*;

/// Sends the Control Change `number` to channel 1 as a MIDI 1.0 phone does.
fn change(rig: &mut Rig, number: u8, value: u8) {
    let number = ControllerNumber::new(number).unwrap();
    send(rig, Message::control_change(number, u7(value)));
}

/// Sends `message` to channel 1 as MIDI 1.0.
fn send(rig: &mut Rig, message: Message) {
    let packet: Ump = tutti_ump::Message::midi1(channel(0), message).into();
    feed(&mut rig.receiver, &[packet], true);
}

/// A table that leaves a device of 8 notes channel 1 alone.
fn channel_1_alone() -> Universal {
    let pair = |on, notes| ChannelMip {
        channel: channel(on),
        polyphony: MipValue::new(notes).unwrap(),
    };
    let table = MipTable::new().with_pair(pair(0, 8)).unwrap();
    let table = table.with_pair(pair(1, 20)).unwrap();
    Universal::RealTime(universal::RealTime::ScalablePolyphony(table))
}

/// A device of 8 notes.
fn phone() -> Rig {
    let mut config = config();
    config.polyphony = MipValue::new(8).unwrap();
    Rig::new(config)
}

fn is_muted(rig: &Rig, on: u8) -> bool {
    rig.receiver.universal_receiver().is_muted(channel(on))
}

/// Every message Figures 9 and 10 mark required, in their order.
///
/// Spec: rp-035/1#1
#[test]
fn every_required_message_is_answered() {
    let mut rig = phone();

    // Note On, Note Off and Program Change, with Bank Select.
    let note = rig.strike(0, 60);
    assert_eq!(rig.lift(0, 60), [note]);
    change(&mut rig, 0, 121);
    change(&mut rig, 32, 1);
    send(&mut rig, Message::ProgramChange(u7(40)));
    let chosen = rig.receiver.program(channel(0));
    assert_eq!((chosen.bank.lsb, chosen.number), (u7(1), u7(40)));

    // Modulation Depth, Channel Volume, Pan and Expression.
    for number in [1, 7, 10, 11] {
        change(&mut rig, number, 3);
        let controller = ControllerNumber::new(number).unwrap();
        assert_eq!(
            rig.state(0).controller(controller).to_u7(),
            u7(3),
            "{number}"
        );
    }

    // Hold1: a key let go while it is down sounds on.
    change(&mut rig, 64, 127);
    let note = rig.strike(0, 61);
    assert_eq!(rig.lift(0, 61), []);
    let up = rig.send(0, control_change(64, 0));
    assert!(released(&up).contains(&note), "{up:?}");

    // RPN LSB and MSB with Data Entry, of Pitch Bend Sensitivity, and RPN Null.
    change(&mut rig, 101, 0);
    change(&mut rig, 100, 0);
    change(&mut rig, 6, 12);
    change(&mut rig, 38, 50);
    let range = |rig: &Rig| rig.state(0).pitch_bend_sensitivity();
    assert_eq!(range(&rig), Semitones::new(12.5));
    change(&mut rig, 101, 127);
    change(&mut rig, 100, 127);
    change(&mut rig, 6, 2);
    assert_eq!(range(&rig), Semitones::new(12.5));

    // Pitch Bend and Channel Pressure.
    rig.send(0, bend(u32::MAX));
    assert_eq!(rig.channel_pitch(0), 12.5);
    rig.send(0, ChannelVoice::ChannelPressure(ControlValue::MAX));
    assert_eq!(rig.state(0).pressure(), Normalized::MAX);

    // All Sound Off, Reset All Controllers and All Notes Off.
    let note = rig.strike(0, 62);
    change(&mut rig, 120, 0);
    assert_eq!(rig.pitch(note), None);
    change(&mut rig, 121, 0);
    assert_eq!(rig.state(0).pressure(), Normalized::MIN);
    let note = rig.strike(0, 63);
    change(&mut rig, 123, 0);
    assert_eq!(rig.lift(0, 63), [], "{note}");

    // Master Volume and the MIP message.
    let volume = device_control::Message::MasterVolume(U14::new(1000).unwrap());
    let volume = universal::RealTime::DeviceControl(volume);
    rig.universal(ALL, Universal::RealTime(volume));
    assert_eq!(rig.volumes()[0], 1000);
    rig.universal(ALL, channel_1_alone());
    assert!(!is_muted(&rig, 0) && is_muted(&rig, 1));

    // GM2 System On and GM1 System On.
    rig.universal(ALL, general_midi(gm::Mode::Level2SystemOn));
    assert_eq!(rig.receiver.status(), Status::Level2);
    rig.universal(ALL, general_midi(gm::Mode::SystemOn));
    assert_eq!(rig.receiver.status(), Status::Level1);
}

/// Section 3.2: either System On resets the device, its MIP table and its channel table.
///
/// Spec: rp-035/3.2#1
#[test]
fn either_system_on_resets_the_device_and_its_mip_table() {
    for mode in [gm::Mode::Level2SystemOn, gm::Mode::SystemOn] {
        let mut rig = phone();
        change(&mut rig, 7, 3);
        rig.drum_set(10, 0);
        let note = rig.strike(0, 60);
        rig.universal(ALL, channel_1_alone());
        assert!(is_muted(&rig, 1));

        rig.universal(ALL, general_midi(mode));
        assert!(!is_muted(&rig, 1), "{mode:?}");
        assert_eq!(rig.pitch(note), None, "{mode:?}");
        assert_eq!(rig.receiver.role(channel(10)), Role::Melody, "{mode:?}");
        let volume = rig.state(0).controller(ControllerNumber::CHANNEL_VOLUME);
        assert_eq!(volume.to_u7(), u7(100), "{mode:?}");
    }
}
