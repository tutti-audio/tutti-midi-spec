//! The COMMAND ERROR field, the error level and the error halt.

use tutti_machine_control::{ControlledDevice, Output};
use tutti_universal_sysex::tutti_units::Losses;

use crate::rig::{
    ask, at, config, device, error_code, message_to, outputs, read_field, send, set_level,
};

/// Spec: rp-013/p.54#3
#[test]
fn at_power_up_no_error_is_recorded() {
    let mut device = device();
    // Flags 00, level 00, error 7F, no command: count 4, the last byte count_1 = 0.
    assert_eq!(
        read_field(&mut device, 0x43),
        [0x43, 0x04, 0x00, 0x00, 0x7F, 0x00]
    );
    assert_eq!(read_field(&mut device, 0x44), [0x44, 0x01, 0x00]);
}

/// Error `40` with level 0 is disabled.
///
/// Spec: rp-013/p.52#14, rp-013/p.53#11
#[test]
fn a_disabled_error_is_recorded_and_the_next_command_is_carried_out() {
    let mut device = device();
    // An unsupported command, then READ of the level.
    assert_eq!(
        ask(&mut device, &[0x06, 0x42, 0x01, 0x44]),
        [vec![0x44, 0x01, 0x00]]
    );
    // Flags 00: not halted. Level 00, error 40; count_1 = 2: offset 0, the command RECORD STROBE.
    assert_eq!(
        read_field(&mut device, 0x43),
        [0x43, 0x06, 0x00, 0x00, 0x40, 0x02, 0x00, 0x06]
    );
}

/// Spec: rp-013/p.6#5, rp-013/p.51#2, rp-013/p.51#3, rp-013/p.51#5, rp-013/p.52#6
#[test]
fn an_enabled_error_halts_and_sends_the_field_unasked() {
    let mut device = device();
    set_level(&mut device, 0x40);
    // RECORD STROBE `06` is not supported; the READ after it is discarded.
    // Flags `11`: halted (bit 0) and unsolicited (bit 4). Level 40, error 40.
    assert_eq!(
        ask(&mut device, &[0x06, 0x42, 0x01, 0x44]),
        [vec![0x43, 0x06, 0x11, 0x40, 0x40, 0x02, 0x00, 0x06]]
    );
    assert_eq!(ask(&mut device, &[0x42, 0x01, 0x44]), Vec::<Vec<u8>>::new());
}

/// Spec: rp-013/p.51#3, rp-013/p.54#2
#[test]
fn an_error_above_the_level_is_disabled() {
    let mut device = device();
    set_level(&mut device, 0x3F);
    assert_eq!(ask(&mut device, &[0x06]), Vec::<Vec<u8>>::new());
}

/// Spec: rp-013/p.25#4, rp-013/p.51#5
#[test]
fn command_error_reset_resumes_and_the_field_says_it_was_sent() {
    let mut device = device();
    set_level(&mut device, 0x7E);
    assert_eq!(ask(&mut device, &[0x06]).len(), 1);
    // Flags `20`: sent before (bit 5). No longer halted, and not unsolicited.
    let mut answers = ask(&mut device, &[0x0C, 0x42, 0x01, 0x43]);
    assert_eq!(answers.len(), 1);
    assert_eq!(answers.remove(0)[2], 0x20);
}

/// Spec: rp-013/p.25#10, rp-013/p.25#11
#[test]
fn mmc_reset_is_as_at_power_up() {
    let mut device = device();
    set_level(&mut device, 0x7E);
    assert_eq!(ask(&mut device, &[0x06]).len(), 1);
    send(&mut device, &[0x0D]).unwrap();
    assert_eq!(outputs(&mut device), [Output::Reset]);
    assert_eq!(
        read_field(&mut device, 0x43),
        [0x43, 0x04, 0x00, 0x00, 0x7F, 0x00]
    );
}

/// The SIGNATURE is read only, the level is not. The name is the third byte of the WRITE, offset 2.
///
/// Spec: rp-013/p.53#10
#[test]
fn a_write_to_a_read_only_field_changes_nothing() {
    let mut device = device();
    // WRITE of COMMAND ERROR LEVEL 7E, then of RECORD MODE, which is not supported.
    let _ = ask(
        &mut device,
        &[0x40, 0x06, 0x44, 0x01, 0x7E, 0x4C, 0x01, 0x00],
    );
    assert_eq!(read_field(&mut device, 0x44), [0x44, 0x01, 0x00]);
    let field = read_field(&mut device, 0x43);
    assert_eq!(error_code(&field), 0x60);
    // Offset 5: the second name of the WRITE.
    assert_eq!(field[6], 5);

    // WRITE of COMMAND ERROR.
    let _ = ask(
        &mut device,
        &[0x40, 0x06, 0x43, 0x04, 0x00, 0x00, 0x7F, 0x00],
    );
    let field = read_field(&mut device, 0x43);
    assert_eq!(error_code(&field), 0x61);
    assert_eq!(field[6], 2);
}

/// RESPONSE ERROR is `42 <count> <name..>`, in place of the fields a device does not have. Each
/// name is answered once.
#[test]
fn a_read_of_an_unsupported_field_names_it_in_a_response_error() {
    let mut device = device();
    assert_eq!(
        ask(&mut device, &[0x42, 0x04, 0x1F, 0x44, 0x1F, 0x4C]),
        [vec![0x42, 0x02, 0x1F, 0x4C], vec![0x44, 0x01, 0x00]]
    );
}

/// Each command not carried out for an error is counted, as is each thrown away in a halt and
/// each of a message there is no room for. A command for another device or one CONTROL DISABLE
/// ignores is not.
#[test]
fn what_is_not_carried_out_is_counted() {
    let mut device = ControlledDevice::new(config().with_command_capacity(3));
    // Unsupported, then a WRITE to a read only field: two, errors disabled.
    send(&mut device, &[0x06, 0x40, 0x03, 0x48, 0x01, 0x00]).unwrap();
    let _ = outputs(&mut device);
    assert_eq!(device.losses(), Losses::refused(2));

    device.receive(&message_to(9, &[0x06]), at(0)).unwrap();
    send(&mut device, &[0x40, 0x03, 0x58, 0x01, 0x01, 0x02]).unwrap();
    let _ = outputs(&mut device);
    assert_eq!(device.losses(), Losses::refused(2));

    // Four commands for three places.
    assert!(send(&mut device, &[0x01, 0x01, 0x01, 0x01]).is_err());
    let _ = outputs(&mut device);
    assert_eq!(device.losses(), Losses::refused(6));
}

/// A later segment with no first one is error `09`, and its string is one command lost.
#[test]
fn a_lost_segment_is_recorded_and_counted() {
    let mut device = device();
    send(&mut device, &[0x53, 0x02, 0x00, 0x44]).unwrap();
    let _ = outputs(&mut device);
    assert_eq!(error_code(&read_field(&mut device, 0x43)), 0x09);
    assert_eq!(device.losses(), Losses::refused(1));
}
