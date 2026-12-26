//! An app that changes its cues while the device has them.

use tutti_show_control::{CueKind, NoSuchCue, Output};
use tutti_universal_sysex::show_control::CueField;

use crate::rig::*;

const STOP: u8 = 0x02;
const GO_OFF: u8 = 0x0B;
const CLOSE_LIST: u8 = 0x1C;
const OPEN_LIST: u8 = 0x1B;

#[test]
fn a_removed_cue_is_gone_and_the_standby_on_it_moves_to_the_next() {
    let mut device = device(&[&["1"], &["2"], &["3"]]);
    send(&mut device, &message(GO, &[]));
    assert_eq!(device.remove_cue(&cue(&["2.0"])), Ok(()));
    assert_eq!(device.remove_cue(&cue(&["2"])), Err(NoSuchCue));
    assert_eq!(device.standby_cue(None), Some(cue(&["3"])));
    // Added again, it is not in standby again.
    device.add_cue(cue(&["2"]), CueKind::Manual).unwrap();
    assert_eq!(device.standby_cue(None), Some(cue(&["3"])));
}

#[test]
fn a_standby_on_the_removed_last_cue_is_past_the_end() {
    let mut device = device(&[&["1"], &["2"]]);
    send(&mut device, &message(GO, &[]));
    device.remove_cue(&cue(&["2"])).unwrap();
    device.add_cue(cue(&["1.5"]), CueKind::Manual).unwrap();
    assert_eq!(device.standby_cue(None), None);
}

#[test]
fn an_active_cue_that_is_removed_stays_active_until_it_is_completed() {
    for cues in [&[&["1"][..], &["2"]][..], &[&["1"]]] {
        let mut device = device(cues);
        let started = cue(&["1"]);
        send(&mut device, &message(GO, &[]));
        device.remove_cue(&started).unwrap();
        assert_eq!(send(&mut device, &message(GO, &names(&["1"]))), []);
        let named = message(STOP, &names(&["1"]));
        assert_eq!(send(&mut device, &named), [Output::Stop { cue: started }]);
        let off = send(&mut device, &message(GO_OFF, &[]));
        let duration = None;
        assert_eq!(
            off,
            [Output::GoOff {
                cue: started,
                duration
            }]
        );
        assert_eq!(device.completed(&started), Ok(()));
        // Nor is it the current cue any more.
        assert_eq!(send(&mut device, &message(GO_OFF, &[])), []);
    }
}

#[test]
fn a_removed_cue_is_no_longer_current() {
    let mut device = device(&[&["1"], &["2"]]);
    send(&mut device, &message(GO, &[]));
    device.completed(&cue(&["1"])).unwrap();
    device.remove_cue(&cue(&["1"])).unwrap();
    device.add_cue(cue(&["1"]), CueKind::Manual).unwrap();
    assert_eq!(send(&mut device, &message(GO_OFF, &[])), []);
}

#[test]
fn a_list_with_no_cue_left_makes_room_and_stays_closed() {
    let one = config().with_list_capacity(1);
    let mut device = device_with(one, &[&["1", "1"]]);
    send(&mut device, &message(CLOSE_LIST, b"1"));
    device.remove_cue(&cue(&["1", "1"])).unwrap();
    device.add_cue(cue(&["2", "1"]), CueKind::Manual).unwrap();
    assert_eq!(send(&mut device, &message(GO, &[])), []);
    send(&mut device, &message(OPEN_LIST, b"1"));
    assert_eq!(send(&mut device, &message(GO, &[])), starts(&[&["2", "1"]]));
    // The list gone, its room is another's.
    device.remove_cue(&cue(&["2", "1"])).unwrap();
    assert_eq!(device.add_cue(cue(&["1", "2"]), CueKind::Manual), Ok(()));
}

#[test]
fn a_closed_name_with_no_cue_can_be_opened_and_gives_room_to_another() {
    let one = config().with_list_capacity(1);
    let mut device = device_with(one, &[&["1", "1"]]);
    send(&mut device, &message(CLOSE_LIST, b"1"));
    device.remove_cue(&cue(&["1", "1"])).unwrap();
    // Opening it while it has no cue counts as done.
    send(&mut device, &message(OPEN_LIST, b"1"));
    assert_eq!(device.ignored_commands(), 0);
    device.add_cue(cue(&["1", "1"]), CueKind::Manual).unwrap();
    send(&mut device, &message(CLOSE_LIST, b"1"));
    device.remove_cue(&cue(&["1", "1"])).unwrap();
    // List 2 takes the room of the name of list 1.
    device.add_cue(cue(&["1", "2"]), CueKind::Manual).unwrap();
    send(&mut device, &message(CLOSE_LIST, b"2"));
    assert_eq!(send(&mut device, &message(GO, &[])), []);
    device.remove_cue(&cue(&["1", "2"])).unwrap();
    device.add_cue(cue(&["1", "1"]), CueKind::Manual).unwrap();
    assert_eq!(send(&mut device, &message(GO, &[])), starts(&[&["1", "1"]]));
    let two = CueField::new("2").unwrap();
    assert_eq!(device.standby_cue(Some(&two)), None);
}
