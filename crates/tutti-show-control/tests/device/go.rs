//! GO: which cue starts.

use crate::rig::*;

#[test]
fn a_cue_the_device_does_not_have_is_ignored_and_counted() {
    let mut device = device(&[&["1"]]);
    assert_eq!(send(&mut device, &message(GO, &names(&["2"]))), []);
    assert_eq!(device.ignored_commands(), 1);
}
