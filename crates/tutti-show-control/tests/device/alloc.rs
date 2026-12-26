//! Taking and carrying out commands allocates nothing, run under `assert_no_alloc`, which aborts
//! the test on an allocation.

use assert_no_alloc::assert_no_alloc;
use tutti_universal_sysex::mtc::{Event, Moment, Rate};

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
        // CHASE_ON, START_CLOCK, ZERO_CLOCK, GO/JAM_CLOCK, CHASE_OFF.
        message(0x19, &[]),
        message(0x15, &[]),
        message(0x17, &[]),
        message(0x10, &[]),
        message(0x1A, &[]),
    ];
    let mut outputs = 0;
    let time = Moment::wrapping(Rate::Fps25, 100.0);
    assert_no_alloc(|| {
        for message in &messages {
            device.receive(message, at(0)).unwrap();
            while device.poll().is_some() {
                outputs += 1;
            }
            device.follow_time_code(&Event::Located { time }, at(1));
            device.on_timeout(at(100));
            let _ = device.deadline();
        }
    });
    assert!(outputs > 10, "{outputs}");
}
