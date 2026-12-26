//! What is sent, what answers it, and when the controller gives up.

use tutti_show_control::{CommitController, Config, ControllerError, ControllerOutput, Failure};
use tutti_units::Losses;
use tutti_universal_sysex::show_control::{Command, Cue, Disposition, StatusCode};

use crate::rig::*;

/// Spec: rp-002/6.4.1#1, rp-002/6.1#1
#[test]
fn answers_are_taken_in_any_order() {
    let mut controller = controller();
    let (one, first) = asked(&mut controller, "1");
    let (two, second) = asked(&mut controller, "2");
    assert_eq!(
        hear(&mut controller, standing_by(second, 9), 0),
        [ControllerOutput::StandingBy {
            request: two,
            max_time: secs(9)
        }]
    );
    hear(&mut controller, standing_by(first, 9), 0);
    let go_one = number(controller.go(one, at(0)).unwrap());
    let go_two = number(controller.go(two, at(0)).unwrap());
    assert_eq!(
        hear(&mut controller, complete(go_two), 0),
        [ControllerOutput::Completed { request: two }]
    );
    assert_eq!(
        hear(&mut controller, complete(go_one), 0),
        [ControllerOutput::Completed { request: one }]
    );
    assert_eq!(controller.deadline(), None);
    assert_eq!(
        controller.go(one, at(0)),
        Err(ControllerError::NoSuchRequest)
    );
}

/// Spec: rp-002/5.standby-2pc#3, rp-002/5.standby-2pc#4
#[test]
fn a_go_has_the_data_of_its_standby_and_zeros_where_none_is_known() {
    for (given, sent_values) in [(None, [0; 4]), (Some(data([1, 2, 3, 4])), [1, 2, 3, 4])] {
        let mut controller = controller();
        let (request, standby) = controller
            .standby(id(1), FORMAT, cue("5"), given, at(0))
            .unwrap();
        let (
            to,
            Command::Standby {
                sequence,
                data: values,
                cue: named,
            },
        ) = sent(standby)
        else {
            panic!("STANDBY");
        };
        assert_eq!((to, values, named), (id(1), data(sent_values), cue("5")));
        hear(&mut controller, standing_by(sequence, 1), 0);
        let (_, Command::Go2pc { data: values, .. }) = sent(controller.go(request, at(0)).unwrap())
        else {
            panic!("GO_2PC");
        };
        assert_eq!(values, data(sent_values));
    }
}

/// Spec: rp-002/6.6#1
#[test]
fn each_message_has_a_number_of_its_own_from_1_to_16383() {
    let mut controller = controller();
    // One pends all along, so its number is passed over when they come round.
    let (_, pending) = asked(&mut controller, "1");
    assert_eq!(pending, seq(1));
    let (request, second) = asked(&mut controller, "2");
    assert_eq!(second, seq(2));
    hear(&mut controller, standing_by(second, 1), 0);
    for expected in (3..=16_383).chain([2]) {
        let cancel = number(controller.cancel(request, at(0)).unwrap());
        assert_eq!(cancel, seq(expected));
        hear(
            &mut controller,
            cancelled(cancel, StatusCode::COMPLETING),
            0,
        );
    }
}

/// Spec: rp-002/6.4.2#1
#[test]
fn a_standby_or_a_cancel_unanswered_in_two_seconds_has_failed() {
    let mut controller = controller();
    let (request, sequence) = asked(&mut controller, "1");
    assert_eq!(controller.deadline(), Some(at(2000)));
    controller.on_timeout(at(1999));
    assert_eq!(drain(&mut controller), []);
    controller.on_timeout(at(2000));
    let failed = ControllerOutput::Failed {
        request,
        failure: Failure::TimedOut,
    };
    assert_eq!(drain(&mut controller), [failed]);
    assert_eq!(hear(&mut controller, standing_by(sequence, 1), 2000), []);
    assert_eq!(controller.unmatched(), Losses::refused(1));
    controller.cancel(request, at(3000)).unwrap();
    assert_eq!(controller.deadline(), Some(at(5000)));
    controller.on_timeout(at(5000));
    assert_eq!(drain(&mut controller), [failed]);
    assert_eq!(controller.timeouts(), Losses::refused(2));
}

/// Spec: rp-002/6.4.2#2
#[test]
fn a_complete_is_given_125_percent_of_the_stated_time() {
    let mut controller = controller();
    let (request, sequence) = running(&mut controller, "1", 8);
    assert_eq!(controller.deadline(), Some(at(10_000)));
    controller.on_timeout(at(9999));
    assert_eq!(drain(&mut controller), []);
    controller.on_timeout(at(10_000));
    assert_eq!(
        drain(&mut controller),
        [ControllerOutput::Failed {
            request,
            failure: Failure::TimedOut
        }]
    );
    assert_eq!(hear(&mut controller, complete(sequence), 10_000), []);
    // A short time has no floor, and a zero states none.
    for (max_time, limit) in [(1, 1250), (0, 2000)] {
        let controller = controller_with_one(max_time);
        assert_eq!(controller.deadline(), Some(at(limit)));
    }
}

fn controller_with_one(max_time: u64) -> CommitController {
    let mut controller = controller();
    running(&mut controller, "1", max_time);
    controller
}

/// Spec: rp-002/5.standing-by#3
#[test]
fn an_answer_that_names_another_cue_is_as_an_abort() {
    let other = Some(Cue::new("1").unwrap().with_list("2").unwrap());
    let mut controller = controller();
    let (request, sequence) = asked(&mut controller, "1");
    let wrong = Command::StandingBy {
        sequence,
        max_time: time(1),
        cue: other,
    };
    let mismatch = ControllerOutput::Failed {
        request,
        failure: Failure::CueMismatch,
    };
    assert_eq!(hear(&mut controller, wrong, 0), [mismatch]);
    let (request, sequence) = running(&mut controller, "1", 1);
    let wrong = Command::Complete {
        sequence,
        cue: other,
    };
    assert_eq!(
        hear(&mut controller, wrong, 0),
        [ControllerOutput::Failed {
            request,
            failure: Failure::CueMismatch
        }]
    );
    // The same cue named is taken.
    let (request, sequence) = asked(&mut controller, "3");
    let right = Command::StandingBy {
        sequence,
        max_time: time(1),
        cue: Some(cue("3")),
    };
    assert!(matches!(
        hear(&mut controller, right, 0)[..],
        [ControllerOutput::StandingBy { request: named, .. }] if named == request
    ));
}

/// Spec: rp-002/6.5#5
#[test]
fn a_damaged_answer_fails_the_cue_its_number_names() {
    let mut controller = controller();
    let (request, sequence) = asked(&mut controller, "1");
    controller
        .receive(&damaged(standing_by(sequence, 1)), at(0))
        .unwrap();
    assert_eq!(
        drain(&mut controller),
        [ControllerOutput::Failed {
            request,
            failure: Failure::BadChecksum
        }]
    );
    controller
        .receive(&damaged(standing_by(seq(99), 1)), at(0))
        .unwrap();
    assert_eq!(drain(&mut controller), []);
    assert_eq!(controller.checksum_errors(), Losses::refused(2));
}

#[test]
fn a_cancel_is_reported_with_what_became_of_the_cue() {
    let mut controller = controller();
    let (request, sequence) = running(&mut controller, "1", 60);
    let cancel = number(controller.cancel(request, at(0)).unwrap());
    assert_eq!(
        controller.cancel(request, at(0)),
        Err(ControllerError::WrongStep)
    );
    let report = |disposition| ControllerOutput::Cancelled {
        request,
        disposition,
    };
    assert_eq!(
        hear(
            &mut controller,
            cancelled(cancel, StatusCode::COMPLETING),
            0
        ),
        [report(Disposition::Completing)]
    );
    assert_eq!(
        hear(&mut controller, complete(sequence), 0),
        [ControllerOutput::Completed { request }]
    );
    // COMPLETE before the CANCELLED: the request waits for that answer too.
    let (request, sequence) = running(&mut controller, "1", 60);
    let cancel = number(controller.cancel(request, at(0)).unwrap());
    hear(&mut controller, complete(sequence), 0);
    assert_eq!(
        hear(
            &mut controller,
            cancelled(cancel, StatusCode::NOT_STANDING_BY),
            0
        ),
        [ControllerOutput::Cancelled {
            request,
            disposition: Disposition::NotStandingBy
        }]
    );
    assert_eq!(controller.deadline(), None);
}

#[test]
fn an_abort_of_a_cancel_fails_it_and_leaves_the_cue_running() {
    let mut controller = controller();
    let (request, sequence) = running(&mut controller, "1", 60);
    // Section 5 allows the first, section 6.7 the second.
    for status in [StatusCode::CHECKSUM_ERROR, StatusCode::UNKNOWN] {
        let cancel = number(controller.cancel(request, at(0)).unwrap());
        assert_eq!(
            hear(&mut controller, abort(cancel, status), 0),
            [ControllerOutput::Failed {
                request,
                failure: Failure::Aborted(status)
            }]
        );
    }
    assert_eq!(
        hear(&mut controller, complete(sequence), 0),
        [ControllerOutput::Completed { request }]
    );
}

/// Spec: rp-002/6.4.3#1
#[test]
fn an_abort_cancels_nothing_until_the_application_cancels_all() {
    let mut controller = controller();
    let (_, sequence) = asked(&mut controller, "1");
    standing(&mut controller, "2", 5);
    running(&mut controller, "3", 5);
    let aborted = hear(
        &mut controller,
        abort(sequence, StatusCode::UNKNOWN_Q_NUMBER),
        0,
    );
    assert!(matches!(aborted[..], [ControllerOutput::Failed { .. }]));
    controller.cancel_all(at(0)).unwrap();
    let cancels: Vec<Cue> = messages(drain(&mut controller))
        .into_iter()
        .map(|(_, command)| match command {
            Command::Cancel { cue, .. } => cue,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(cancels, [cue("1"), cue("2"), cue("3")]);
}

/// Spec: rp-002/6.8#1
#[test]
fn cues_of_one_number_with_other_data_values_are_not_run_at_once() {
    let mut controller = controller();
    let (_, sequence) = running(&mut controller, "1", 60);
    let (other, payload) = controller
        .standby(id(2), FORMAT, cue("1"), Some(data([1, 0, 0, 0])), at(0))
        .unwrap();
    hear(&mut controller, standing_by(number(payload), 5), 0);
    assert_eq!(
        controller.go(other, at(0)),
        Err(ControllerError::SameNumberRunning)
    );
    hear(&mut controller, complete(sequence), 0);
    // One that only stands by is not running.
    standing(&mut controller, "1", 5);
    controller.go(other, at(0)).unwrap();
    // The same values may run on two devices.
    let (same, payload) = controller
        .standby(id(1), FORMAT, cue("1"), Some(data([1, 0, 0, 0])), at(0))
        .unwrap();
    hear(&mut controller, standing_by(number(payload), 5), 0);
    controller.go(same, at(0)).unwrap();
}

#[test]
fn a_group_is_not_asked_and_a_full_controller_refuses() {
    let mut full = CommitController::new(config().with_exchange_capacity(1));
    let group = full.standby(id(0x70), FORMAT, cue("1"), None, at(0));
    assert_eq!(group.unwrap_err(), ControllerError::Group);
    let (request, sequence) = asked(&mut full, "1");
    let more = full.standby(id(1), FORMAT, cue("2"), None, at(0));
    assert_eq!(more.unwrap_err(), ControllerError::Full);
    // A STANDBY of the same cue takes its place.
    let (again, _) = asked(&mut full, "1");
    assert_eq!(full.go(request, at(0)), Err(ControllerError::NoSuchRequest));
    // A failed one gives up its room to another.
    full.on_timeout(at(2000));
    drain(&mut full);
    full.standby(id(1), FORMAT, cue("2"), None, at(2000))
        .unwrap();
    assert_eq!(
        full.retry(again, at(2000)),
        Err(ControllerError::NoSuchRequest)
    );
    assert_eq!(hear(&mut full, standing_by(sequence, 1), 2000), []);
}

#[test]
fn an_answer_that_comes_too_late_is_not_taken() {
    let mut controller = controller();
    let (request, sequence) = asked(&mut controller, "1");
    let failed = ControllerOutput::Failed {
        request,
        failure: Failure::TimedOut,
    };
    // The answer itself is what tells the controller the time.
    assert_eq!(
        hear(&mut controller, standing_by(sequence, 1), 2000),
        [failed]
    );
    let cancel = number(controller.cancel(request, at(3000)).unwrap());
    let late = cancelled(cancel, StatusCode::TERMINATED);
    assert_eq!(hear(&mut controller, late, 5000), [failed]);
    assert_eq!(controller.unmatched(), Losses::refused(2));
}

#[test]
fn a_cue_being_cancelled_is_not_started() {
    let mut controller = controller();
    let request = standing(&mut controller, "1", 1);
    controller.cancel(request, at(0)).unwrap();
    assert_eq!(
        controller.go(request, at(0)),
        Err(ControllerError::WrongStep)
    );
}

#[test]
fn an_answer_to_another_controller_is_not_this_ones() {
    let mut controller = CommitController::new(Config::new(id(8), FORMAT));
    let (_, sequence) = asked(&mut controller, "1");
    // `standing_by` is sent to the ID 9.
    assert_eq!(hear(&mut controller, standing_by(sequence, 1), 0), []);
    assert_eq!(controller.unmatched(), Losses::default());
}
