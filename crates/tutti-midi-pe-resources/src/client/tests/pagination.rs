//! Tests of the client pagination.

use crate::testing::*;
use crate::*;
use std::num::NonZeroU32;
use tutti_midi_ci::PeJson;
use tutti_midi_ci::PeOutcome;
use tutti_midi_ci::PeStatus;
use tutti_midi_test_support::collected;

// M2-103 §8.6.2: a reply to a paginated Get shall have `totalCount`.
/// Spec: m2-103/8.6.2#4
#[test]
fn a_page_without_a_total_count_fails_the_walk() {
    let mut script = Script::new(&paginating_list());
    let get = ResourceGet::new(entry_target(StandardResource::ProgramList, "g"));
    let (call, actions) = collected(|out| {
        script
            .init
            .get_list(&get, NonZeroU32::new(3).unwrap(), script.now, out)
    })
    .unwrap();
    script.take(actions);
    let id = script.last_request_id();
    script.reply(id, PeStatus::Ok, None, &program_page(0, 3));
    assert!(matches!(
        script.events.as_slice(),
        [ResourceEvent::Got { call: c, result: Err(ResourceError::Pagination(PaginationError::NoTotalCount)), .. }]
            if *c == call
    ));
}

// A page with no entry before `totalCount` are in is a list that does not end: the
// walk fails and does not ask again.
#[test]
fn an_empty_page_before_the_end_fails_the_walk() {
    let mut script = Script::new(&paginating_list());
    let get = ResourceGet::new(entry_target(StandardResource::ProgramList, "g"));
    let (_, actions) = collected(|out| {
        script
            .init
            .get_list(&get, NonZeroU32::new(3).unwrap(), script.now, out)
    })
    .unwrap();
    script.take(actions);
    let id = script.last_request_id();
    script.reply(id, PeStatus::Ok, Some(9), &program_page(0, 3));
    let next = script.last_request_id();
    script.events.clear();
    script.reply(next, PeStatus::Ok, Some(9), &program_page(0, 0));
    assert!(matches!(
        script.events.as_slice(),
        [ResourceEvent::Got {
            result: Err(ResourceError::Pagination(PaginationError::EmptyPage {
                have: 3,
                total: 9
            })),
            ..
        }]
    ));
}

// A reply that is not a success ends a walk with that status.
#[test]
fn a_failed_page_fails_the_walk_with_its_status() {
    let mut script = Script::new(&paginating_list());
    let get = ResourceGet::new(entry_target(StandardResource::ProgramList, "g"));
    let (_, actions) = collected(|out| {
        script
            .init
            .get_list(&get, NonZeroU32::new(3).unwrap(), script.now, out)
    })
    .unwrap();
    script.take(actions);
    let id = script.last_request_id();
    script.reply(id, PeStatus::NotFound, None, &PeJson::Null);
    let [
        ResourceEvent::Got {
            result: Err(ResourceError::Peer(outcome)),
            ..
        },
    ] = script.events.as_slice()
    else {
        panic!("{:?}", script.events);
    };
    assert!(matches!(**outcome, PeOutcome::Failed(ref r) if r.status() == PeStatus::NotFound));
}
