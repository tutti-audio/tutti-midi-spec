//! Nothing allocates after [`CommitController::new`].

use assert_no_alloc::assert_no_alloc;
use tutti_universal_sysex::show_control::StatusCode;

use crate::rig::*;

#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

#[test]
fn a_cue_from_standby_to_complete_allocates_nothing() {
    let mut controller = controller();
    // The answers to the numbers the controller will use, three a round.
    let rounds: Vec<_> = (0..100u16)
        .map(|round| {
            let first = round * 3 + 1;
            [
                answer(standing_by(seq(first), 1)),
                answer(cancelled(seq(first + 2), StatusCode::COMPLETING)),
                answer(complete(seq(first + 1))),
            ]
        })
        .collect();
    let cue = cue("1");
    let mut outputs = 0;
    assert_no_alloc(|| {
        for (round, [standing, cancel, done]) in rounds.iter().enumerate() {
            let now = at(round as u64 * 1000);
            let (request, _) = controller.standby(id(1), FORMAT, cue, None, now).unwrap();
            controller.receive(standing, now).unwrap();
            controller.go(request, now).unwrap();
            controller.cancel(request, now).unwrap();
            for message in [cancel, done] {
                controller.receive(message, now).unwrap();
            }
            while controller.poll().is_some() {
                outputs += 1;
            }
            let _ = controller.deadline();
        }
    });
    // STANDING_BY, CANCELLED and COMPLETE, each round.
    assert_eq!(outputs, 300);
}
