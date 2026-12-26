//! WAIT and RESUME, both ways, and the queue of commands.

use tutti_machine_control::{ControlledDevice, Output, QueueFull};

use crate::rig::{ask, config, device, error_code, read_field, responses, send};

/// The WAIT and RESUME commands are `7C` and `7F`.
///
/// Spec: rp-013/p.43#1, rp-013/p.43#2, rp-013/p.43#6, rp-013/p.43#8
#[test]
fn after_a_wait_nothing_is_sent_until_a_resume() {
    let mut device = device();
    send(&mut device, &[0x42, 0x01, 0x44]).unwrap();
    // Taken before the WAIT arrives, a response is whole.
    send(&mut device, &[0x42, 0x01, 0x40]).unwrap();
    assert!(matches!(device.poll(), Some(Output::Send(_))));
    send(&mut device, &[0x7C]).unwrap();
    assert_eq!(device.poll(), None);
    send(&mut device, &[0x42, 0x01, 0x43]).unwrap();
    assert_eq!(device.poll(), None);
    send(&mut device, &[0x7F]).unwrap();
    // SIGNATURE and COMMAND ERROR in the order asked for, in one response.
    let sent = responses(&mut device);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][0], 0x40);
    assert!(sent[0].ends_with(&[0x43, 0x04, 0x00, 0x00, 0x7F, 0x00]));
}

/// Commands are carried out while the controller waits.
///
/// Spec: rp-013/p.43#1
#[test]
fn a_wait_stops_responses_and_not_commands() {
    let mut device = device();
    send(&mut device, &[0x7C]).unwrap();
    send(&mut device, &[0x40, 0x03, 0x44, 0x01, 0x22]).unwrap();
    assert_eq!(device.poll(), None);
    assert_eq!(
        ask(&mut device, &[0x7F, 0x42, 0x01, 0x44]),
        [vec![0x44, 0x01, 0x22]]
    );
}

/// The response WAIT and RESUME are `7C` and `7F` too.
///
/// Spec: rp-013/p.43#3, rp-013/p.74#4
#[test]
fn the_device_asks_to_wait_even_while_the_controller_waits() {
    let mut device = ControlledDevice::new(config().with_command_capacity(2));
    send(&mut device, &[0x7C]).unwrap();
    // Two COMMAND ERROR RESETs: more than half the room.
    send(&mut device, &[0x0C, 0x0C]).unwrap();
    assert_eq!(responses(&mut device), [vec![0x7C], vec![0x7F]]);
}

/// Error `01` is Receive buffer overflow.
#[test]
fn a_message_without_room_is_refused_whole() {
    let mut device = ControlledDevice::new(config().with_command_capacity(2));
    send(&mut device, &[0x0C]).unwrap();
    // Two WRITEs of the level with room for one.
    let two = [0x40, 0x03, 0x44, 0x01, 0x02, 0x40, 0x03, 0x44, 0x01, 0x03];
    assert_eq!(send(&mut device, &two), Err(QueueFull));
    let _ = responses(&mut device);
    assert_eq!(read_field(&mut device, 0x44), [0x44, 0x01, 0x00]);
    assert_eq!(error_code(&read_field(&mut device, 0x43)), 0x01);
}

/// One SEGMENT is `53 <count> <segment number with bit 6 for the first> <bytes>`.
///
/// Spec: rp-013/p.40#8, rp-013/p.25#14
#[test]
fn wait_and_resume_leave_a_segmented_string_and_a_reset_drops_it() {
    let mut device = device();
    // READ of the level, in two segments.
    let first = [0x53, 0x03, 0x41, 0x42, 0x01];
    let second = [0x53, 0x02, 0x00, 0x44];
    send(&mut device, &first).unwrap();
    send(&mut device, &[0x7C]).unwrap();
    send(&mut device, &[0x7F]).unwrap();
    assert_eq!(ask(&mut device, &second), [vec![0x44, 0x01, 0x00]]);

    send(&mut device, &first).unwrap();
    send(&mut device, &[0x0D]).unwrap();
    assert_eq!(ask(&mut device, &second), Vec::<Vec<u8>>::new());
    // The segment left over is a segmentation error, `09`.
    assert_eq!(error_code(&read_field(&mut device, 0x43)), 0x09);
}
