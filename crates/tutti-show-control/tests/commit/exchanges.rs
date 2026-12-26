//! STANDBY, GO_2PC and CANCEL, and the answers.

use core::time::Duration;

use tutti_units::Losses;

use tutti_show_control::{CommitDevice, CommitError, CommitOutput, Config, CueDevice};
use tutti_universal_sysex::show_control::{
    Command, CommandFormat, Cue, Disposition, GoLevel, Refusal, StatusCode,
};

use crate::rig::*;

fn complete(sequence: u16, number: &str) -> Command {
    Command::Complete {
        sequence: seq(sequence),
        cue: Some(cue(number)),
    }
}

fn refusal(status: StatusCode) -> Refusal {
    Refusal::new(status).unwrap()
}

/// Spec: rp-002/5.standby-2pc#1, rp-002/5.standing-by#1, rp-002/6.6#3
#[test]
fn a_standby_is_asked_about_and_answered_when_the_cue_is_ready() {
    let mut device = device();
    let outputs = give(&mut device, standby(7, "12"), 0);
    let [
        CommitOutput::Ready {
            exchange,
            cue: asked,
            data: values,
        },
    ] = outputs[..]
    else {
        panic!("{outputs:?}");
    };
    assert_eq!((asked, values), (cue("12"), data([0; 4])));
    // Nothing is said until the application says the cue is ready.
    assert_eq!(drain(&mut device), []);
    device.ready(exchange, secs(90), at(100)).unwrap();
    let [
        Command::StandingBy {
            sequence,
            max_time,
            cue: named,
        },
    ] = responses(&mut device)[..]
    else {
        panic!("STANDING_BY");
    };
    assert_eq!((sequence, named), (seq(7), Some(cue("12"))));
    assert_eq!(max_time.duration(), Some(secs(90)));
}

/// Spec: rp-002/5.standby-2pc#1
#[test]
fn a_cue_that_cannot_be_made_ready_is_aborted() {
    let mut device = device();
    let exchange = asked(&mut device, 7, "12");
    let unknown = refusal(StatusCode::UNKNOWN_Q_NUMBER);
    device.refuse(exchange, unknown, at(0)).unwrap();
    assert_eq!(
        responses(&mut device),
        [abort(7, StatusCode::UNKNOWN_Q_NUMBER)]
    );
    let again = device.ready(exchange, secs(1), at(0));
    assert_eq!(again, Err(CommitError::NoSuchExchange));
}

/// Spec: rp-002/5.standby-2pc#6
#[test]
fn a_standby_the_application_leaves_is_aborted_within_two_seconds() {
    let mut device = device();
    let exchange = asked(&mut device, 7, "12");
    // Two seconds less the margin of 100 ms.
    assert_eq!(device.deadline(), Some(at(1900)));
    device.on_timeout(at(1899));
    assert_eq!(drain(&mut device), []);
    let late = device.ready(exchange, secs(1), at(1900));
    assert_eq!(late, Err(CommitError::NoSuchExchange));
    assert_eq!(responses(&mut device), [abort(7, StatusCode::UNKNOWN)]);
    assert_eq!(device.timeouts(), Losses::refused(1));
    assert_eq!(device.deadline(), None);
}

/// Spec: rp-002/5.go-2pc#1
#[test]
fn a_go_for_a_cue_that_is_not_standing_by_is_aborted() {
    let not_standing = [abort(2, StatusCode::NOT_STANDING_BY)];
    let mut device = device();
    assert_eq!(answered(&mut device, go(2, "12"), 0), not_standing);
    // Asked about and not yet answered is not standing by.
    asked(&mut device, 1, "12");
    assert_eq!(answered(&mut device, go(2, "12"), 0), not_standing);
}

/// Spec: rp-002/5.go-2pc#2
#[test]
fn a_cue_is_its_number_list_and_path_and_not_its_data_values() {
    let mut device = device();
    let exchange = standing(&mut device, "12", 5);
    let in_list = Command::Go2pc {
        sequence: seq(2),
        data: data([0; 4]),
        cue: Cue::new("12").unwrap().with_list("3").unwrap(),
    };
    assert_eq!(
        answered(&mut device, in_list, 0),
        [abort(2, StatusCode::NOT_STANDING_BY)]
    );
    let other_values = Command::Go2pc {
        sequence: seq(3),
        data: data([9, 8, 7, 6]),
        cue: cue("12"),
    };
    assert_eq!(
        give(&mut device, other_values, 0),
        [CommitOutput::Go {
            exchange,
            cue: cue("12"),
            data: data([9, 8, 7, 6]),
        }]
    );
}

/// Spec: rp-002/5.go-2pc#3, rp-002/5.go-2pc#8, rp-002/6.6#3
#[test]
fn a_cue_that_ends_is_complete_and_no_longer_standing_by() {
    let mut device = device();
    let exchange = running(&mut device, "12", 5);
    device.completed(exchange, at(1000)).unwrap();
    assert_eq!(responses(&mut device), [complete(2, "12")]);
    assert_eq!(
        answered(&mut device, go(3, "12"), 1000),
        [abort(3, StatusCode::NOT_STANDING_BY)]
    );
}

/// Spec: rp-002/5.go-2pc#8
#[test]
fn a_go_takes_the_exchange_so_a_second_go_is_not_standing_by() {
    let mut device = device();
    running(&mut device, "12", 5);
    assert_eq!(
        answered(&mut device, go(3, "12"), 0),
        [abort(3, StatusCode::NOT_STANDING_BY)]
    );
}

/// Spec: rp-002/5.go-2pc#4
#[test]
fn what_ends_a_cue_before_its_end_is_an_abort_at_once() {
    let mut device = device();
    let exchange = running(&mut device, "12", 5);
    let failure = refusal(StatusCode::POWER_FAILURE);
    device.refuse(exchange, failure, at(10)).unwrap();
    assert_eq!(
        responses(&mut device),
        [abort(2, StatusCode::POWER_FAILURE)]
    );
    let ended = device.completed(exchange, at(10));
    assert_eq!(ended, Err(CommitError::NoSuchExchange));
}

/// Spec: rp-002/5.go-2pc#5
#[test]
fn a_cue_past_its_maximum_time_is_late_and_nothing_is_made_up() {
    let mut device = device();
    let exchange = running(&mut device, "12", 5);
    assert_eq!(device.deadline(), Some(at(5000)));
    device.on_timeout(at(4999));
    assert_eq!(drain(&mut device), []);
    device.on_timeout(at(5000));
    assert_eq!(drain(&mut device), [CommitOutput::Late { exchange }]);
    assert_eq!(
        (device.late_cues(), device.deadline()),
        (Losses::refused(1), None)
    );
    device.completed(exchange, at(6000)).unwrap();
    assert_eq!(responses(&mut device), [complete(2, "12")]);
}

/// A maximum time of zero states none, and the cue is late after two seconds.
#[test]
fn a_maximum_time_of_zero_is_two_seconds() {
    let mut device = device();
    running(&mut device, "12", 0);
    assert_eq!(device.deadline(), Some(at(2000)));
}

/// Spec: rp-002/5.go-2pc#6
#[test]
fn a_full_device_refuses_a_new_standby_and_forgets_none() {
    let mut device = CommitDevice::new(config().with_exchange_capacity(2));
    let one = standing(&mut device, "1", 5);
    standing(&mut device, "2", 5);
    assert_eq!(
        answered(&mut device, standby(3, "3"), 0),
        [abort(3, StatusCode::TOO_MANY_CUES_ACTIVE)]
    );
    assert!(matches!(
        give(&mut device, go(4, "2"), 0)[..],
        [CommitOutput::Go { .. }]
    ));
    device.discard_standing(one).unwrap();
    assert_eq!(
        answered(&mut device, go(5, "1"), 0),
        [abort(5, StatusCode::NOT_STANDING_BY)]
    );
    asked(&mut device, 6, "3");
    // 64 unless said.
    let mut device = CommitDevice::new(config());
    for number in 1..=64 {
        asked(&mut device, number, &number.to_string());
    }
    assert_eq!(
        answered(&mut device, standby(65, "65"), 0),
        [abort(65, StatusCode::TOO_MANY_CUES_ACTIVE)]
    );
}

#[test]
fn a_second_standby_takes_the_place_of_the_first() {
    let mut device = CommitDevice::new(config().with_exchange_capacity(1));
    let first = asked(&mut device, 1, "12");
    let second = asked(&mut device, 2, "12");
    let stale = device.ready(first, secs(1), at(0));
    assert_eq!(stale, Err(CommitError::NoSuchExchange));
    device.ready(second, secs(1), at(0)).unwrap();
    assert!(matches!(
        responses(&mut device)[..],
        [Command::StandingBy { sequence, .. }] if sequence == seq(2)
    ));
}

#[test]
fn a_standby_for_a_running_cue_is_out_of_sequence() {
    let mut device = device();
    let exchange = running(&mut device, "12", 5);
    assert_eq!(
        answered(&mut device, standby(3, "12"), 0),
        [abort(3, StatusCode::CUE_OUT_OF_SEQUENCE)]
    );
    device.completed(exchange, at(0)).unwrap();
}

/// Spec: rp-002/5.cancel#1, rp-002/5.cancel#6, rp-002/6.6#3
#[test]
fn a_cancel_of_an_unknown_cue_is_answered_not_standing_by() {
    let mut device = device();
    assert_eq!(
        answered(&mut device, cancel(3, "12"), 0),
        [cancelled(3, StatusCode::NOT_STANDING_BY)]
    );
}

/// Spec: rp-002/5.cancel#2, rp-002/5.cancelled#2
#[test]
fn a_cancel_before_any_go_forgets_the_cue_and_says_terminated() {
    let terminated = [cancelled(3, StatusCode::TERMINATED)];
    let mut device = device();
    let exchange = asked(&mut device, 1, "12");
    assert_eq!(answered(&mut device, cancel(3, "12"), 0), terminated);
    let stale = device.ready(exchange, secs(1), at(0));
    assert_eq!(stale, Err(CommitError::NoSuchExchange));
    standing(&mut device, "12", 5);
    assert_eq!(answered(&mut device, cancel(3, "12"), 0), terminated);
    assert_eq!(
        answered(&mut device, go(4, "12"), 0),
        [abort(4, StatusCode::NOT_STANDING_BY)]
    );
}

/// Spec: rp-002/5.cancelled#1, rp-002/5.cancel#6
#[test]
fn a_cancel_of_a_running_cue_is_answered_with_what_the_application_did() {
    for (disposition, status) in [
        (Disposition::Paused, StatusCode::PAUSED),
        (Disposition::Terminated, StatusCode::TERMINATED),
        (Disposition::Reversed, StatusCode::REVERSED),
    ] {
        let mut device = device();
        let exchange = running(&mut device, "12", 5);
        let asked = give(&mut device, cancel(3, "12"), 0);
        assert_eq!(asked, [CommitOutput::Cancel { exchange }]);
        for only_the_device in [Disposition::NotStandingBy, Disposition::ManualOverride] {
            let refused = device.cancelled(exchange, only_the_device, at(0));
            assert_eq!(refused, Err(CommitError::WrongStatus));
        }
        device.cancelled(exchange, disposition, at(0)).unwrap();
        assert_eq!(responses(&mut device), [cancelled(3, status)]);
        let ended = device.completed(exchange, at(0));
        assert_eq!(ended, Err(CommitError::NoSuchExchange));
    }
}

/// Spec: rp-002/5.cancel#4
#[test]
fn a_cue_that_runs_on_is_cancelled_completing_and_later_complete() {
    let mut device = device();
    let exchange = running(&mut device, "12", 5);
    give(&mut device, cancel(3, "12"), 0);
    let completing = cancelled(3, StatusCode::COMPLETING);
    device
        .cancelled(exchange, Disposition::Completing, at(0))
        .unwrap();
    assert_eq!(responses(&mut device), [completing]);
    device.completed(exchange, at(1000)).unwrap();
    assert_eq!(responses(&mut device), [complete(2, "12")]);
    // A cue that ends before the CANCEL is decided did run to its end.
    let exchange = running(&mut device, "12", 5);
    give(&mut device, cancel(3, "12"), 0);
    device.completed(exchange, at(0)).unwrap();
    assert_eq!(responses(&mut device), [completing, complete(2, "12")]);
}

/// Spec: rp-002/5.cancel#5
#[test]
fn a_cancelled_cue_runs_again_after_a_new_standby_and_go() {
    let mut device = device();
    let exchange = running(&mut device, "12", 5);
    give(&mut device, cancel(3, "12"), 0);
    device
        .cancelled(exchange, Disposition::Paused, at(0))
        .unwrap();
    drain(&mut device);
    let again = running(&mut device, "12", 5);
    device.completed(again, at(0)).unwrap();
    assert_eq!(responses(&mut device), [complete(2, "12")]);
}

/// Spec: rp-002/5.cancel#7
#[test]
fn a_cancel_left_undecided_is_reported_in_two_seconds_and_not_answered() {
    let mut device = device();
    let exchange = running(&mut device, "12", 60);
    give(&mut device, cancel(3, "12"), 1000);
    assert_eq!(device.deadline(), Some(at(2900)));
    device.on_timeout(at(2900));
    assert_eq!(drain(&mut device), [CommitOutput::Undecided { exchange }]);
    assert_eq!(device.undecided_cancels(), Losses::refused(1));
    // The application may still say what it did.
    device
        .cancelled(exchange, Disposition::Terminated, at(5000))
        .unwrap();
    assert_eq!(
        responses(&mut device),
        [cancelled(3, StatusCode::TERMINATED)]
    );
}

/// Spec: rp-002/6.5#4, rp-002/5.cancel#6, rp-002/6.6#3
#[test]
fn a_damaged_message_is_aborted_with_checksum_error_and_not_acted_on() {
    for command in [standby(5, "12"), go(5, "12"), cancel(5, "12")] {
        let mut device = device();
        standing(&mut device, "13", 5);
        device.receive(&damaged(command), at(0)).unwrap();
        // Cue 12 arrives as cue 13, which is standing by and stays so.
        assert_eq!(
            responses(&mut device),
            [abort(5, StatusCode::CHECKSUM_ERROR)],
            "{command:?}"
        );
        assert_eq!(device.checksum_errors(), Losses::refused(1));
        assert!(matches!(
            give(&mut device, go(6, "13"), 0)[..],
            [CommitOutput::Go { .. }]
        ));
    }
}

/// Spec: rp-002/6.8#3, rp-002/6.8#5, rp-002/6.8.2#2
#[test]
fn a_wrong_data_value_or_a_failed_test_is_aborted_with_its_status() {
    // A go level is d1 and d2 together, so that either being wrong is d1.
    let level = GoLevel::from_data(data([0, 2, 0, 0])).unwrap_err();
    assert_eq!(level.status(), StatusCode::INVALID_D1);
    let failed = refusal(StatusCode::DEADMAN_INTERLOCK_NOT_ESTABLISHED);
    for reason in [level, failed] {
        let mut device = device();
        let exchange = asked(&mut device, 1, "12");
        device.refuse(exchange, reason, at(0)).unwrap();
        assert_eq!(responses(&mut device), [abort(1, reason.status())]);
    }
}

/// Spec: rp-002/6.8#4
#[test]
fn the_data_values_are_the_applications_to_check() {
    let mut device = device();
    let unused = Command::Standby {
        sequence: seq(1),
        data: data([127, 127, 127, 127]),
        cue: cue("12"),
    };
    let outputs = give(&mut device, unused, 0);
    assert!(matches!(
        outputs[..],
        [CommitOutput::Ready { data: values, .. }] if values == data([127; 4])
    ));
}

/// Spec: rp-002/6.7#6
#[test]
fn a_status_is_sent_only_in_answer_to_a_message_that_may_have_it() {
    let mut device = device();
    let exchange = asked(&mut device, 1, "12");
    let for_go = refusal(StatusCode::NOT_STANDING_BY);
    let refused = device.refuse(exchange, for_go, at(0));
    assert_eq!(refused, Err(CommitError::WrongStatus));
    device.ready(exchange, secs(1), at(0)).unwrap();
    drain(&mut device);
    let nothing_to_abort = device.refuse(exchange, for_go, at(0));
    assert_eq!(nothing_to_abort, Err(CommitError::WrongStep));
    give(&mut device, go(2, "12"), 0);
    let for_standby = refusal(StatusCode::UNKNOWN_Q_NUMBER);
    let refused = device.refuse(exchange, for_standby, at(0));
    assert_eq!(refused, Err(CommitError::WrongStatus));
    assert_eq!(drain(&mut device), []);
}

/// Spec: rp-002/5.abort#2, rp-002/6.4.4#2, rp-002/6.1#1
#[test]
fn a_device_sends_only_answers_and_each_once() {
    let mut device = device();
    let exchange = running(&mut device, "12", 5);
    device.completed(exchange, at(0)).unwrap();
    drain(&mut device);
    // Whatever time passes, and whatever another device answers.
    let others = [
        abort(2, StatusCode::CHECKSUM_ERROR),
        complete(2, "12"),
        cancelled(3, StatusCode::PAUSED),
    ];
    for other in others {
        assert_eq!(give(&mut device, other, 1000), []);
    }
    device.on_timeout(at(3_600_000));
    assert_eq!(drain(&mut device), []);
}

/// Spec: rp-002/6.3#1
#[test]
fn a_device_takes_one_of_the_two_command_sets() {
    let mut commit = device();
    for plain in [Command::Go(Some(cue("1"))), Command::Reset, Command::AllOff] {
        assert_eq!(give(&mut commit, plain, 0), []);
    }
    let mut cues = CueDevice::new(Config::new(id(1), CommandFormat::Machinery));
    for two_phase in [standby(1, "1"), go(2, "1"), cancel(3, "1")] {
        cues.receive(&message(two_phase), at(0)).unwrap();
        assert_eq!(cues.poll(), None);
    }
}

/// Spec: rp-002/2.2#5
#[test]
fn a_response_is_addressed_to_the_controller_and_to_all_unless_said() {
    // `responses` checks the controller's ID in every other test.
    let mut device = CommitDevice::new(Config::new(id(1), FORMAT));
    let outputs = give(&mut device, cancel(1, "12"), 0);
    let [CommitOutput::Send(payload)] = outputs[..] else {
        panic!("{outputs:?}");
    };
    assert_eq!(payload.as_slice()[1].get(), 0x7F);
}

#[test]
fn an_answer_with_no_room_is_refused_and_a_message_too() {
    let mut device = CommitDevice::new(config().with_exchange_capacity(0));
    let refused = message(standby(1, "1"));
    device.receive(&refused, at(0)).unwrap();
    device.receive(&refused, at(0)).unwrap();
    assert_eq!(
        device.receive(&refused, at(0)),
        Err(tutti_show_control::QueueFull)
    );
    assert_eq!(device.losses(), Losses::refused(1));
    assert_eq!(responses(&mut device).len(), 2);
    // A day is more than STANDING_BY can say.
    let mut device = crate::rig::device();
    let exchange = asked(&mut device, 1, "12");
    let day = device.ready(exchange, Duration::from_secs(86_400), at(0));
    assert_eq!(day, Err(CommitError::TimeTooLong));
}
