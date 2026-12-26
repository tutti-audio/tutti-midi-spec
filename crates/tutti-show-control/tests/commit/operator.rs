//! The device's operator taking over (section 6.4.5).

use tutti_show_control::{CommitDevice, CommitError, CommitOutput};
use tutti_universal_sysex::show_control::StatusCode;

use crate::rig::*;

/// Spec: rp-002/6.4.5#2, rp-002/6.4.5#3, rp-002/6.4.5#4
#[test]
fn in_override_every_message_is_answered_so_and_none_is_acted_on() {
    let mut device = device();
    standing(&mut device, "12", 5);
    device.begin_override(at(0)).unwrap();
    assert_eq!(drain(&mut device), []);
    let in_progress = StatusCode::MANUAL_OVERRIDE_IN_PROGRESS;
    let answers = [
        (standby(3, "13"), abort(3, in_progress)),
        (go(4, "12"), abort(4, in_progress)),
        (cancel(5, "12"), cancelled(5, StatusCode::MANUAL_OVERRIDE)),
    ];
    for (command, answer) in answers {
        assert_eq!(answered(&mut device, command, 0), [answer]);
    }
    device.end_override();
    // The cue that stood by is to be made ready again.
    assert_eq!(
        answered(&mut device, go(6, "12"), 0),
        [abort(6, StatusCode::NOT_STANDING_BY)]
    );
    asked(&mut device, 7, "12");
}

/// Spec: rp-002/6.4.5#5
#[test]
fn an_override_aborts_what_waits_for_an_answer_when_it_begins() {
    let mut device = device();
    let running_one = running(&mut device, "1", 60);
    give(&mut device, cancel(3, "1"), 0);
    asked(&mut device, 4, "2");
    device.begin_override(at(0)).unwrap();
    assert_eq!(
        responses(&mut device),
        [
            // "initiated" is 80 28 in ABORT.
            abort(2, StatusCode::MANUAL_OVERRIDE),
            cancelled(3, StatusCode::MANUAL_OVERRIDE),
            abort(4, StatusCode::MANUAL_OVERRIDE_IN_PROGRESS),
        ]
    );
    let ended = device.completed(running_one, at(0));
    assert_eq!(ended, Err(CommitError::NoSuchExchange));
    assert_eq!(device.deadline(), None);
}

#[test]
fn an_override_with_too_much_waiting_to_be_polled_changes_nothing() {
    let mut device = CommitDevice::new(config().with_exchange_capacity(1));
    running(&mut device, "1", 60);
    for sequence in 3..6 {
        device
            .receive(&message(cancel(sequence, "2")), at(0))
            .unwrap();
    }
    assert_eq!(device.begin_override(at(0)), Err(CommitError::QueueFull));
    drain(&mut device);
    assert_eq!(
        answered(&mut device, standby(6, "2"), 0),
        [abort(6, StatusCode::TOO_MANY_CUES_ACTIVE)]
    );
    assert!(matches!(
        give(&mut device, cancel(7, "1"), 0)[..],
        [CommitOutput::Cancel { .. }]
    ));
}
