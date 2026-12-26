//! Moving the standby, and opening and closing lists and paths.

use tutti_show_control::{CueDevice, CueKind, Output};
use tutti_universal_sysex::show_control::CueField;

use crate::rig::*;

const STOP: u8 = 0x02;
const RESUME: u8 = 0x03;
const GO_OFF: u8 = 0x0B;
const STANDBY_PLUS: u8 = 0x11;
const STANDBY_MINUS: u8 = 0x12;
const SEQUENCE_PLUS: u8 = 0x13;
const SEQUENCE_MINUS: u8 = 0x14;
const OPEN_LIST: u8 = 0x1B;
const CLOSE_LIST: u8 = 0x1C;
const OPEN_PATH: u8 = 0x1D;
const CLOSE_PATH: u8 = 0x1E;

/// The cues of the example of RP-002 section 5, SEQUENCE_+, added out of order.
const EXAMPLE: &[&[&str]] = &[
    &["37.1"],
    &["29.324.98.7"],
    &["29.325"],
    &["29.4"],
    &["29.7"],
    &["29.9.876"],
    &["36.7"],
    &["36.7.832"],
    &["36.8"],
    &["37."],
    &["37.4.72.18.5"],
];

/// Sends `command`, naming `list` if it is not empty, and returns the cues it loads.
fn moved(device: &mut CueDevice, command: u8, list: &str) -> Vec<Output> {
    send(device, &message(command, list.as_bytes()))
}

fn loads(cues: &[&[&str]]) -> Vec<Output> {
    cues.iter()
        .map(|fields| Output::Load { cue: cue(fields) })
        .collect()
}

fn go(device: &mut CueDevice, fields: &[&str]) -> Vec<Output> {
    send(device, &message(GO, &names(fields)))
}

fn next(device: &mut CueDevice) -> Vec<Output> {
    send(device, &message(GO, &[]))
}

/// Spec: rp-002/5.standby-plus#1
#[test]
fn standby_plus_moves_to_the_next_cue_in_numerical_order() {
    let mut device = device(&[&["1"], &["2.5"], &["2.45"], &["10"]]);
    for number in ["2.45", "2.5", "10"] {
        assert_eq!(moved(&mut device, STANDBY_PLUS, ""), loads(&[&[number]]));
    }
    // There is no cue after the last.
    assert_eq!(moved(&mut device, STANDBY_PLUS, ""), []);
    assert_eq!(device.ignored_commands(), 1);
    assert_eq!(next(&mut device), starts(&[&["10"]]));
}

/// Spec: rp-002/5.standby-minus#1
#[test]
fn standby_minus_moves_to_the_cue_before() {
    let mut device = device(&[&["1"], &["2"], &["3"]]);
    assert_eq!(moved(&mut device, STANDBY_MINUS, ""), []);
    for number in ["1", "2", "3"] {
        go(&mut device, &[number]);
    }
    // Past the last, the one before is the last.
    assert_eq!(moved(&mut device, STANDBY_MINUS, ""), loads(&[&["3"]]));
    assert_eq!(moved(&mut device, STANDBY_MINUS, ""), loads(&[&["2"]]));
    assert_eq!(next(&mut device), starts(&[&["2"]]));
}

/// Two lists: 1 has the cues 1, 2 and 6, and 2 has 1, 2 and 4.
fn two_lists() -> CueDevice {
    device(&[
        &["1", "1"],
        &["2", "1"],
        &["6", "1"],
        &["1", "2"],
        &["2", "2"],
        &["4", "2"],
    ])
}

/// Spec: rp-002/5.standby#1
#[test]
fn without_a_list_the_lists_with_the_neighbouring_cue_move() {
    let mut device = two_lists();
    let both = moved(&mut device, STANDBY_PLUS, "");
    assert_eq!(both, loads(&[&["2", "1"], &["2", "2"]]));
    // Cue 4 comes before cue 6: only its list moves.
    let one = moved(&mut device, STANDBY_PLUS, "");
    assert_eq!(one, loads(&[&["4", "2"]]));
    assert_eq!(moved(&mut device, STANDBY_PLUS, ""), loads(&[&["6", "1"]]));
    // Backwards, the cue before 6 is 2 in list 1, and before 4 is 2 in list 2.
    let back = moved(&mut device, STANDBY_MINUS, "");
    assert_eq!(back, loads(&[&["2", "1"], &["2", "2"]]));
}

/// Spec: rp-002/5.standby#2
#[test]
fn with_a_list_only_its_standby_moves() {
    let mut device = two_lists();
    let one = moved(&mut device, STANDBY_PLUS, "2");
    assert_eq!(one, loads(&[&["2", "2"]]));
    let two = CueField::new("2").unwrap();
    assert_eq!(device.standby_cue(Some(&two)), Some(cue(&["2", "2"])));
    let list_one = CueField::new("1").unwrap();
    assert_eq!(device.standby_cue(Some(&list_one)), Some(cue(&["1", "1"])));
}

/// The example of the specification: from 29.324.98.7 it is 36.7.
///
/// Spec: rp-002/5.sequence-plus#1
#[test]
fn sequence_plus_moves_to_the_first_cue_of_the_next_parent() {
    let mut device = device(EXAMPLE);
    assert_eq!(device.standby_cue(None), Some(cue(&["29.324.98.7"])));
    assert_eq!(moved(&mut device, SEQUENCE_PLUS, ""), loads(&[&["36.7"]]));
    assert_eq!(moved(&mut device, SEQUENCE_PLUS, ""), loads(&[&["37."]]));
    assert_eq!(moved(&mut device, SEQUENCE_PLUS, ""), []);
}

/// The example of the specification: from 37.4.72.18.5 it is 36.7, the lowest cue of the parent
/// before.
///
/// Spec: rp-002/5.sequence-minus#1
#[test]
fn sequence_minus_moves_to_the_lowest_cue_of_the_parent_before() {
    let mut device = device(EXAMPLE);
    go(&mut device, &["37.1"]);
    assert_eq!(device.standby_cue(None), Some(cue(&["37.4.72.18.5"])));
    assert_eq!(moved(&mut device, SEQUENCE_MINUS, ""), loads(&[&["36.7"]]));
    let first = loads(&[&["29.324.98.7"]]);
    assert_eq!(moved(&mut device, SEQUENCE_MINUS, ""), first);
    assert_eq!(moved(&mut device, SEQUENCE_MINUS, ""), []);
}

/// Spec: rp-002/5.sequence#1
#[test]
fn without_a_list_the_lists_with_the_neighbouring_parent_move() {
    let mut device = device(&[
        &["1", "1"],
        &["2.1", "1"],
        &["5", "1"],
        &["1", "2"],
        &["2.1", "2"],
        &["3", "2"],
        &["1", "3"],
        &["4", "3"],
    ]);
    let next_parent = moved(&mut device, SEQUENCE_PLUS, "");
    assert_eq!(next_parent, loads(&[&["2.1", "1"], &["2.1", "2"]]));
    assert_eq!(moved(&mut device, SEQUENCE_PLUS, ""), loads(&[&["3", "2"]]));
    assert_eq!(moved(&mut device, SEQUENCE_PLUS, ""), loads(&[&["4", "3"]]));
    assert_eq!(moved(&mut device, SEQUENCE_PLUS, ""), loads(&[&["5", "1"]]));
    // Before 5, 3 and 4 are the parents 2, 2 and 1: the lists at 2 move.
    let back = moved(&mut device, SEQUENCE_MINUS, "");
    assert_eq!(back, loads(&[&["2.1", "1"], &["2.1", "2"]]));
    // With a list, only that one.
    assert_eq!(
        moved(&mut device, SEQUENCE_MINUS, "3"),
        loads(&[&["1", "3"]])
    );
}

fn close(device: &mut CueDevice, command: u8, field: &str) {
    assert_eq!(send(device, &message(command, field.as_bytes())), []);
}

/// Spec: rp-002/5.close-list#1
#[test]
fn a_closed_list_is_reached_by_no_command_and_keeps_its_cues_as_they_are() {
    let mut device = two_lists();
    go(&mut device, &["1", "1"]);
    close(&mut device, CLOSE_LIST, "1");
    // Not a STOP that names it, a GO_OFF, a GO, or a move of the standby.
    assert_eq!(send(&mut device, &message(STOP, &names(&["1", "1"]))), []);
    assert_eq!(send(&mut device, &message(GO_OFF, &[])), []);
    assert_eq!(go(&mut device, &["6"]), []);
    assert_eq!(go(&mut device, &["6", "1"]), []);
    assert_eq!(moved(&mut device, STANDBY_PLUS, "1"), []);
    assert_eq!(next(&mut device), starts(&[&["1", "2"]]));
    // Open again, its cue is still active and its standby where it was.
    close(&mut device, OPEN_LIST, "1");
    let stopped = send(&mut device, &message(STOP, &names(&["1", "1"])));
    assert_eq!(
        stopped,
        [Output::Stop {
            cue: cue(&["1", "1"])
        }]
    );
    let one = CueField::new("1").unwrap();
    assert_eq!(device.standby_cue(Some(&one)), Some(cue(&["2", "1"])));
}

/// Spec: rp-002/5.open-list#1
#[test]
fn an_opened_list_is_part_of_the_show_again() {
    let mut device = two_lists();
    close(&mut device, CLOSE_LIST, "2");
    assert_eq!(next(&mut device), starts(&[&["1", "1"]]));
    // A cue added to a closed list is closed with it.
    device.add_cue(cue(&["9", "2"]), CueKind::Manual).unwrap();
    assert_eq!(go(&mut device, &["9"]), []);
    close(&mut device, OPEN_LIST, "2");
    assert_eq!(next(&mut device), starts(&[&["1", "2"]]));
    assert_eq!(go(&mut device, &["9"]), starts(&[&["9", "2"]]));
}

/// Cue 1 in list 1 on the base path and on path 7.
fn two_paths() -> CueDevice {
    device(&[&["1", "1"], &["1", "1", "7"], &["2", "1", "7"]])
}

/// Spec: rp-002/5.close-path#1
#[test]
fn the_cues_of_a_closed_path_cannot_be_reached() {
    let mut device = two_paths();
    close(&mut device, CLOSE_PATH, "7");
    assert_eq!(go(&mut device, &["1", "1", "7"]), []);
    assert_eq!(go(&mut device, &["1", "1"]), starts(&[&["1", "1"]]));
}

/// Spec: rp-002/5.open-path#1
#[test]
fn an_opened_path_can_be_reached_again() {
    let mut device = two_paths();
    close(&mut device, CLOSE_PATH, "7");
    close(&mut device, OPEN_PATH, "7");
    let started = go(&mut device, &["2", "1", "7"]);
    assert_eq!(started, starts(&[&["2", "1", "7"]]));
}

/// Spec: rp-002/5.open-close#1
#[test]
fn opening_or_closing_what_is_so_already_or_is_not_there_changes_nothing() {
    let mut device = two_paths();
    close(&mut device, OPEN_LIST, "1");
    close(&mut device, OPEN_PATH, "7");
    assert_eq!(device.ignored_commands(), 0);
    for command in [OPEN_LIST, CLOSE_LIST, OPEN_PATH, CLOSE_PATH] {
        close(&mut device, command, "8");
    }
    assert_eq!(device.ignored_commands(), 4);
    assert_eq!(go(&mut device, &["1", "1"]), starts(&[&["1", "1"]]));
    close(&mut device, CLOSE_LIST, "1");
    close(&mut device, CLOSE_LIST, "1");
    close(&mut device, OPEN_LIST, "1");
    assert_eq!(go(&mut device, &["1", "1"]), starts(&[&["1", "1"]]));
}

/// A list or path closed before a cue brings it onto another is closed there too.
#[test]
fn a_closed_list_or_path_stays_closed_for_new_cues() {
    let mut device = two_paths();
    close(&mut device, CLOSE_LIST, "1");
    close(&mut device, CLOSE_PATH, "7");
    // List 1 on a path it was not on, and another list on path 7.
    device
        .add_cue(cue(&["3", "1", "8"]), CueKind::Manual)
        .unwrap();
    device
        .add_cue(cue(&["4", "2", "7"]), CueKind::Manual)
        .unwrap();
    assert_eq!(go(&mut device, &["3", "1", "8"]), []);
    assert_eq!(go(&mut device, &["4", "2", "7"]), []);
}

/// A STOP with no number halts what runs, closed or not, and a RESUME with none goes on with it.
#[test]
fn stop_and_resume_with_no_number_reach_a_closed_list_and_path() {
    for (command, field) in [(CLOSE_LIST, "1"), (CLOSE_PATH, "7")] {
        let mut device = two_paths();
        go(&mut device, &["1", "1", "7"]);
        close(&mut device, command, field);
        let halted = cue(&["1", "1", "7"]);
        let named = message(STOP, &names(&["1", "1", "7"]));
        assert_eq!(send(&mut device, &named), []);
        let stopped = send(&mut device, &message(STOP, &[]));
        assert_eq!(stopped, [Output::Stop { cue: halted }]);
        let resumed = send(&mut device, &message(RESUME, &[]));
        assert_eq!(resumed, [Output::Resume { cue: halted }]);
    }
}
