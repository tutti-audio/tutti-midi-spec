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
    assert_eq!(outputs, 3);
}
