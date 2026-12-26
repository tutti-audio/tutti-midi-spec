//! Sending again after an error (section 6.4.4).

use tutti_show_control::{ControllerError, ControllerOutput, Failure, RequestId};
use tutti_universal_sysex::show_control::{Command, Disposition, StatusCode};

use crate::rig::*;

/// Spec: rp-002/6.4.4#3
#[test]
fn a_retry_sends_the_failed_message_again_with_a_new_number() {
    let mut controller = controller();
    let (request, sequence) = asked(&mut controller, "1");
    assert_eq!(
        controller.retry(request, at(0)),
        Err(ControllerError::WrongStep)
    );
    hear(
        &mut controller,
        abort(sequence, StatusCode::CHECKSUM_ERROR),
        0,
    );
    let again = sent(controller.retry(request, at(0)).unwrap());
    assert!(matches!(
        again,
        (_, Command::Standby { sequence, .. }) if sequence == seq(2)
    ));
    hear(&mut controller, standing_by(seq(2), 8), 0);
    let go = number(controller.go(request, at(0)).unwrap());
    hear(&mut controller, abort(go, StatusCode::UNKNOWN), 0);
    let again = sent(controller.retry(request, at(0)).unwrap());
    assert!(matches!(again, (_, Command::Go2pc { .. })));
    assert_eq!(controller.deadline(), Some(at(10_000)));
    let cancel = number(controller.cancel(request, at(0)).unwrap());
    hear(
        &mut controller,
        abort(cancel, StatusCode::CHECKSUM_ERROR),
        0,
    );
    let again = sent(controller.retry(request, at(0)).unwrap());
    assert!(matches!(again, (_, Command::Cancel { .. })));
}

/// Spec: rp-002/6.4.4#7
#[test]
fn a_go_that_failed_with_no_abort_is_not_sent_again() {
    let other = Some(cue("2"));
    for failure in [
        Failure::TimedOut,
        Failure::BadChecksum,
        Failure::CueMismatch,
    ] {
        let mut controller = controller();
        let (request, sequence) = running(&mut controller, "1", 8);
        let outputs = match failure {
            Failure::TimedOut => {
                controller.on_timeout(at(10_000));
                drain(&mut controller)
            }
            Failure::BadChecksum => {
                // With a cue, the last byte is not of the sequence number.
                let complete = Command::Complete {
                    sequence,
                    cue: other,
                };
                controller.receive(&damaged(complete), at(0)).unwrap();
                drain(&mut controller)
            }
            _ => {
                let wrong = Command::Complete {
                    sequence,
                    cue: other,
                };
                hear(&mut controller, wrong, 0)
            }
        };
        assert_eq!(outputs, [ControllerOutput::Failed { request, failure }]);
        assert_eq!(
            controller.retry(request, at(10_000)),
            Err(ControllerError::WrongStep),
            "{failure:?}"
        );
        // It can still be cancelled.
        controller.cancel(request, at(10_000)).unwrap();
    }
}

#[test]
fn a_standby_or_a_cancel_that_timed_out_is_sent_again() {
    let mut controller = controller();
    let (request, _) = asked(&mut controller, "1");
    controller.on_timeout(at(2000));
    drain(&mut controller);
    let again = sent(controller.retry(request, at(2000)).unwrap());
    assert!(matches!(again, (_, Command::Standby { .. })));
    controller.cancel(request, at(2000)).unwrap();
    controller.on_timeout(at(4000));
    drain(&mut controller);
    let again = sent(controller.retry(request, at(4000)).unwrap());
    assert!(matches!(again, (_, Command::Cancel { .. })));
}

/// Cues 1 and 2 standing by and cue 3 running, on device 1, and then a resynchronisation.
/// Returns the requests of cues 1 and 2 and the numbers of their CANCELs.
fn resynchronising(controller: &mut tutti_show_control::CommitController) -> [(RequestId, u16); 2] {
    let one = standing(controller, "1", 5);
    let two = standing(controller, "2", 5);
    running(controller, "3", 60);
    // Of another device, and left alone.
    let (_, other) = controller
        .standby(id(2), FORMAT, cue("4"), None, at(0))
        .unwrap();
    hear(controller, standing_by(number(other), 5), 0);
    controller.resynchronise(id(1), at(0)).unwrap();
    let cancels = messages(drain(controller));
    let numbers: Vec<_> = cancels
        .iter()
        .map(|(to, command)| match *command {
            Command::Cancel { sequence, cue } => (*to, sequence, cue),
            other => panic!("{other:?}"),
        })
        .collect();
    // Cue 3 is running and is never cancelled.
    assert_eq!(
        numbers,
        [(id(1), seq(6), cue("1")), (id(1), seq(7), cue("2"))]
    );
    [(one, 6), (two, 7)]
}

/// Spec: rp-002/6.4.4#5, rp-002/6.4.4#7
#[test]
fn resynchronising_cancels_what_stands_by_and_asks_again() {
    let mut controller = controller();
    let requests = resynchronising(&mut controller);
    for (request, cancel) in requests {
        let outputs = hear(
            &mut controller,
            cancelled(seq(cancel), StatusCode::TERMINATED),
            0,
        );
        let [(to, Command::Standby { sequence, .. })] = messages(outputs)[..] else {
            panic!("STANDBY");
        };
        assert_eq!(to, id(1));
        assert!(matches!(
            hear(&mut controller, standing_by(sequence, 5), 0)[..],
            [ControllerOutput::StandingBy { request: named, .. }] if named == request
        ));
    }
}

/// Spec: rp-002/6.4.4#6
#[test]
fn an_error_while_resynchronising_ends_it_and_asks_for_the_operator() {
    let failed = ControllerOutput::RetryFailed { device: id(1) };
    // The CANCEL aborted.
    let mut controller = controller_resynchronising();
    let outputs = hear(
        &mut controller.0,
        abort(seq(6), StatusCode::CHECKSUM_ERROR),
        0,
    );
    assert_eq!(outputs.last(), Some(&failed));
    // The other cue is not asked again: its CANCELLED is only reported.
    let outputs = hear(
        &mut controller.0,
        cancelled(seq(7), StatusCode::TERMINATED),
        0,
    );
    assert_eq!(
        outputs,
        [ControllerOutput::Cancelled {
            request: controller.1,
            disposition: Disposition::Terminated
        }]
    );
    // The new STANDBY timed out.
    let mut controller = controller_resynchronising().0;
    hear(
        &mut controller,
        cancelled(seq(6), StatusCode::TERMINATED),
        0,
    );
    hear(
        &mut controller,
        cancelled(seq(7), StatusCode::TERMINATED),
        0,
    );
    controller.on_timeout(at(2000));
    let outputs = drain(&mut controller);
    assert!(matches!(
        outputs[..2],
        [
            ControllerOutput::Failed {
                failure: Failure::TimedOut,
                ..
            },
            ControllerOutput::RetryFailed { .. }
        ]
    ));
    // The device's operator has taken over.
    let mut controller = controller_resynchronising().0;
    let outputs = hear(
        &mut controller,
        cancelled(seq(6), StatusCode::MANUAL_OVERRIDE),
        0,
    );
    assert_eq!(outputs[0], failed);
}

/// A controller resynchronising, and the request of cue 2.
fn controller_resynchronising() -> (tutti_show_control::CommitController, RequestId) {
    let mut controller = controller();
    let [_, (two, _)] = resynchronising(&mut controller);
    (controller, two)
}
