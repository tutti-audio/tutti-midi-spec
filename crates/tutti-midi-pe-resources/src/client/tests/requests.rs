//! Tests of the client requests.

use crate::testing::*;
use crate::*;
use tutti_midi_ci::PeMessageKind;
use tutti_midi_ci::PeReply;
use tutti_midi_ci::PeRequestId;
use tutti_midi_ci::PeStatus;
use tutti_midi_test_support::collected;

fn one_get(script: &mut Script, resource: StandardResource) -> PeRequestId {
    let actions = collected(|out| script.init.get(&get(resource), script.now, out)).unwrap();
    script.take(actions.1);
    script.last_request_id()
}

fn local_on_list() -> PeResourceList {
    PeResourceList::new().with(
        ResourceEntry::standard(StandardResource::LocalOn)
            .build()
            .unwrap(),
    )
}

// M2-103 §6.1: a reply whose body is no JSON ends the Get with the JSON fault.
#[test]
fn a_reply_body_that_is_no_json_ends_the_get_with_a_json_fault() {
    let mut script = Script::new(&local_on_list());
    let id = one_get(&mut script, StandardResource::LocalOn);
    script.reply_with(
        id,
        PeMessageKind::GET_REPLY,
        PeReply::new(PeStatus::Ok),
        b"{".to_vec(),
    );
    assert!(matches!(
        script.events.as_slice(),
        [ResourceEvent::Got {
            result: Err(ResourceError::Json(_)),
            ..
        }]
    ));
}

// M2-109 §2.2: LocalOn is a boolean, so a reply of another type is the Resource's data
// fault.
#[test]
fn a_reply_that_is_not_the_resources_data_ends_the_get_with_a_data_fault() {
    let mut script = Script::new(&local_on_list());
    let id = one_get(&mut script, StandardResource::LocalOn);
    script.reply(id, PeStatus::Ok, None, &json("7"));
    assert!(matches!(
        script.events.as_slice(),
        [ResourceEvent::Got {
            result: Err(ResourceError::Data(PeDataError {
                fault: PeDataValueError::WrongType("a boolean"),
                ..
            })),
            ..
        }]
    ));
}

// M2-103 §8.2: a Get is refused before it is sent when the Initiator holds as many
// requests as the peer takes at once.
#[test]
fn a_get_past_the_requests_the_peer_takes_is_a_transaction_fault() {
    let mut script = Script::new(&local_on_list());
    let refused = (0..8)
        .map(|_| {
            collected(|out| {
                script
                    .init
                    .get(&get(StandardResource::LocalOn), script.now, out)
            })
        })
        .find_map(Result::err);
    assert!(matches!(refused, Some(CallError::Pe(_))), "{refused:?}");
}

// M2-111 §3.2: a state the device does not list in its ResourceList cannot be got.
#[test]
fn a_state_without_a_resource_list_entry_is_refused_as_a_call() {
    let mut script = Script::new(&local_on_list());
    let entry = PeStateEntry::new(
        StateId::new("buffer").unwrap(),
        PeText::new("Buffer").unwrap(),
    );
    let refused = collected(|out| {
        script.init.get_state(
            &entry,
            tutti_midi_ci::BodyLimit::new(100).unwrap(),
            script.now,
            out,
        )
    });
    assert!(matches!(
        refused,
        Err(GetStateError::Call(CallError::Refused(_)))
    ));
}
