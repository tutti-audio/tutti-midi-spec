//! Taking and carrying out commands allocates nothing, run under `assert_no_alloc`, which aborts
//! the test on an allocation.

use assert_no_alloc::assert_no_alloc;

use crate::rig::*;

#[test]
fn a_device_takes_and_carries_out_commands_allocating_nothing() {
    let mut device = device(&[&["1.5", "2"], &["3", "2"], &["3", "4"]]);
    let messages = [
        message(GO, &[]),
        message(GO, &names(&["3"])),
        message(GO, &names(&["9"])),
        // STOP, RESUME, LOAD, GO_OFF of everything, RESET.
        message(0x02, &[]),
        message(0x03, &[]),
        message(0x05, &names(&["3"])),
        message(0x0B, &[]),
        message(0x0A, &[]),
        // STANDBY_+, SEQUENCE_-, CLOSE and OPEN of list 2.
        message(0x11, &[]),
        message(0x14, &[]),
        message(0x1C, b"2"),
        message(0x1B, b"2"),
    ];
    let mut outputs = 0;
    assert_no_alloc(|| {
        for message in &messages {
            device.receive(message).unwrap();
            while device.poll().is_some() {
                outputs += 1;
            }
        }
    });
    assert!(outputs > 10, "{outputs}");
}
