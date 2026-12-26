//! The groups and the system master.

use tutti_machine_control::{ControlledDevice, Output};
use tutti_universal_sysex::tutti_units::Losses;

use crate::rig::at;
use crate::rig::{
    ID, config, device, device_id, error_code, message_to, outputs, read_field, send, set_level,
};

const GROUP: u8 = 0x70;

/// GROUP ASSIGN: `52 <count> 00 <group> <device..>`.
fn assign(group: u8, devices: &[u8]) -> Vec<u8> {
    let count = u8::try_from(devices.len()).unwrap() + 2;
    [&[0x52, count, 0x00, group], devices].concat()
}

/// GROUP DIS-ASSIGN: `52 <count> 01 <group> <device..>`.
fn disassign(group: u8, devices: &[u8]) -> Vec<u8> {
    let count = u8::try_from(devices.len()).unwrap() + 2;
    [&[0x52, count, 0x01, group], devices].concat()
}

/// Whether MMC RESET sent to `group` reaches the device, which leaves it as at power up.
fn obeys(device: &mut ControlledDevice, group: u8) -> bool {
    device.receive(&message_to(group, &[0x0D]), at(0)).unwrap();
    outputs(device) == [Output::Reset]
}

/// The assignment holds before the command is carried out.
///
/// Spec: rp-013/p.39#2, rp-013/p.39#3, rp-013/p.25#9
#[test]
fn an_assigned_device_answers_to_the_group_until_a_reset() {
    let mut device = device();
    assert!(!obeys(&mut device, GROUP));
    send(&mut device, &assign(GROUP, &[ID])).unwrap();
    device
        .receive(&message_to(GROUP, &[0x40, 0x03, 0x44, 0x01, 0x11]), at(0))
        .unwrap();
    let _ = outputs(&mut device);
    assert_eq!(read_field(&mut device, 0x44), [0x44, 0x01, 0x11]);
    assert!(obeys(&mut device, GROUP));
    assert!(!obeys(&mut device, GROUP));
}

/// Spec: rp-013/p.39#4, rp-013/p.39#7
#[test]
fn disassign_takes_the_listed_out() {
    let mut device = device();
    send(&mut device, &assign(GROUP, &[ID])).unwrap();
    send(&mut device, &assign(0x71, &[ID])).unwrap();
    // A second assignment to a group need not list this device.
    send(&mut device, &assign(GROUP, &[9])).unwrap();
    send(&mut device, &disassign(GROUP, &[9])).unwrap();
    assert!(obeys(&mut device, GROUP));

    // Group 7F: out of every group.
    send(&mut device, &assign(GROUP, &[ID])).unwrap();
    send(&mut device, &assign(0x71, &[ID])).unwrap();
    send(&mut device, &disassign(0x7F, &[ID])).unwrap();
    let _ = outputs(&mut device);
    assert!(!obeys(&mut device, GROUP));
    assert!(!obeys(&mut device, 0x71));

    // A list with 7F: every device is out.
    send(&mut device, &assign(GROUP, &[ID])).unwrap();
    send(&mut device, &disassign(GROUP, &[0x7F])).unwrap();
    let _ = outputs(&mut device);
    assert!(!obeys(&mut device, GROUP));
}

/// Error `21` is Group buffer overflow.
///
/// Spec: rp-013/p.39#5, rp-013/p.53#1
#[test]
fn a_group_past_the_room_is_not_joined() {
    let mut device = ControlledDevice::new(config().with_groups(1));
    send(&mut device, &assign(GROUP, &[ID])).unwrap();
    // The WRITE after the refused ASSIGN is carried out.
    let both = [assign(0x71, &[ID]), vec![0x40, 0x03, 0x44, 0x01, 0x11]].concat();
    send(&mut device, &both).unwrap();
    let _ = outputs(&mut device);
    assert_eq!(read_field(&mut device, 0x44), [0x44, 0x01, 0x11]);
    assert_eq!(error_code(&read_field(&mut device, 0x43)), 0x21);
    assert!(!obeys(&mut device, 0x71));
}

/// ASSIGN SYSTEM MASTER is `49 01 <id>`, with `7F` for none.
///
/// Spec: rp-013/p.31#1
#[test]
fn the_device_named_is_the_master_and_another_name_ends_it() {
    let mut device = device();
    for (named, master) in [(ID, true), (9, false), (ID, true), (0x7F, false)] {
        send(&mut device, &[0x49, 0x01, named]).unwrap();
        let _ = outputs(&mut device);
        assert_eq!(device.is_system_master(), master, "{named:#x}");
    }
    assert_eq!(device.id(), device_id(ID));
}

/// A device in the group, with CONTROL DISABLE on, ignores a waiting MMC RESET, so it is still
/// in the group for the message behind it.
///
/// Spec: rp-013/p.66#8
#[test]
fn a_waiting_reset_that_will_be_ignored_takes_no_message_away() {
    let mut device = device();
    send(&mut device, &assign(GROUP, &[ID])).unwrap();
    send(&mut device, &[0x40, 0x03, 0x58, 0x01, 0x01]).unwrap();
    let _ = outputs(&mut device);

    device.receive(&message_to(GROUP, &[0x0D]), at(0)).unwrap();
    let write = [0x40, 0x03, 0x44, 0x01, 0x11];
    device.receive(&message_to(GROUP, &write), at(0)).unwrap();
    assert!(outputs(&mut device).is_empty());
    assert_eq!(read_field(&mut device, 0x44), [0x44, 0x01, 0x11]);
    assert_eq!(device.losses(), Losses::ZERO);
}

/// A GROUP ASSIGN thrown away in an error halt puts the device in no group, so the COMMAND
/// ERROR RESET to that group behind it is not for this device.
#[test]
fn a_group_command_thrown_away_gives_the_device_no_message() {
    let mut device = device();
    set_level(&mut device, 0x7F);
    // RECORD STROBE is not supported, which halts.
    send(&mut device, &[0x06]).unwrap();
    let _ = outputs(&mut device);
    assert_eq!(device.losses(), Losses::refused(1));

    send(&mut device, &assign(GROUP, &[ID])).unwrap();
    device.receive(&message_to(GROUP, &[0x0C]), at(0)).unwrap();
    let _ = outputs(&mut device);
    send(&mut device, &[0x02]).unwrap();
    assert!(outputs(&mut device).is_empty(), "still halted");
    // The ASSIGN and the PLAY. The reset was another device's.
    assert_eq!(device.losses(), Losses::refused(3));
}

/// A command to the device's own ID or to all (`7F`) is carried out, and to another is not.
///
/// Spec: rp-013/p.3#1
#[test]
fn a_device_takes_what_is_addressed_to_it() {
    let mut device = device();
    assert!(obeys(&mut device, ID));
    assert!(obeys(&mut device, 0x7F));
    assert!(!obeys(&mut device, ID + 1));
}
