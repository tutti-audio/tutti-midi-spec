//! Tests of the client requests.

use crate::chunk::FlowControl;
use crate::header;
use crate::initiator::Error;
use crate::initiator::Event;
use crate::initiator::InquiryError;
use crate::property::ExpectedJson;
use crate::resource::Defined;
use crate::resource::resource_list;
use crate::resource::state;
use crate::resource::state::GetStateError;
use crate::resource::state::StateId;
use crate::status;
use crate::testing::*;
use crate::*;
use std::num::NonZeroU32;
use tutti_midi_ci::Muid;
use tutti_midi_ci::property_exchange::MessageKind;
use tutti_midi_ci::property_exchange::RequestId;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_testing::collected;
use tutti_midi1::channel_mode;
use tutti_ump::Instant;

fn one_get(script: &mut Script, resource: Defined) -> RequestId {
    let actions = collected(|out| script.init.get(&get(resource), script.now, out)).unwrap();
    script.take(actions.1);
    script.last_request_id()
}

fn local_on_list() -> resource_list::List {
    resource_list::List::new().with(
        resource_list::Entry::standard(Defined::LocalOn)
            .build()
            .unwrap(),
    )
}

// M2-103 §6.1: a reply whose body is no JSON ends the Get with the JSON fault.
#[test]
fn a_reply_body_that_is_no_json_ends_the_get_with_a_json_fault() {
    let mut script = Script::new(&local_on_list());
    let id = one_get(&mut script, Defined::LocalOn);
    script.reply_with(
        id,
        MessageKind::GET_REPLY,
        header::Reply::new(status::Code::Ok),
        b"{".to_vec(),
    );
    assert!(matches!(
        script.events.as_slice(),
        [Event::Get {
            result: Err(Error::Json(_)),
            ..
        }]
    ));
}

// M2-109 §2.2: LocalOn is a boolean, so a reply of another type is the Resource's data
// fault.
#[test]
fn a_reply_that_is_not_the_resources_data_ends_the_get_with_a_data_fault() {
    let mut script = Script::new(&local_on_list());
    let id = one_get(&mut script, Defined::LocalOn);
    script.reply(id, status::Code::Ok, None, &json("7"));
    assert!(matches!(
        script.events.as_slice(),
        [Event::Get {
            result: Err(Error::Data(property::Error {
                fault: property::ValueError::WrongType(ExpectedJson::Boolean),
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
        .map(|_| collected(|out| script.init.get(&get(Defined::LocalOn), script.now, out)))
        .find_map(Result::err);
    assert!(
        matches!(refused, Some(InquiryError::Exchange(_))),
        "{refused:?}"
    );
}

// M2-111 §3.2: a state the device does not list in its ResourceList cannot be got.
#[test]
fn a_state_without_a_resource_list_entry_is_refused_as_a_call() {
    let mut script = Script::new(&local_on_list());
    let entry = state::Entry::new(
        StateId::new("buffer").unwrap(),
        property::Text::new("Buffer").unwrap(),
    );
    let refused = collected(|out| {
        script.init.get_state(
            &entry,
            crate::encoding::BodyLimit::new(100).unwrap(),
            script.now,
            out,
        )
    });
    assert!(matches!(
        refused,
        Err(GetStateError::Inquiry(InquiryError::Refused(_)))
    ));
}

/// Spec: m2-103/7.2#2
// M2-103 §14: ResourceList has no entry of its own, so it declares no pagination, no
// Flow Control, no Set and no Subscription, and an Initiator that does not know the
// peer's ResourceList yet refuses what the Responder refuses with 400, 406 and 405.
#[test]
fn the_initiator_refuses_resource_list_what_it_does_not_declare() {
    let now = Instant::from_micros(0);
    let mut init = Initiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        initiator_settings(512),
        now,
        &mut Vec::new(),
    );
    let target = || inquiry::Target::try_from(Defined::ResourceList).unwrap();
    let page = header::Page {
        offset: 0,
        limit: NonZeroU32::new(5).unwrap(),
    };
    assert!(matches!(
        collected(|out| init.get(&inquiry::Get::new(target()).with_page(page), now, out)),
        Err(InquiryError::Refused(
            inquiry::RefusedError::CannotPaginate(_)
        ))
    ));
    assert!(matches!(
        collected(|out| init.get(
            &inquiry::Get::new(target()).with_flow_control(FlowControl::On),
            now,
            out
        )),
        Err(InquiryError::Refused(
            inquiry::RefusedError::FlowControlNotDeclared(_)
        ))
    ));
    assert!(matches!(
        collected(|out| init.subscribe(&inquiry::Get::new(target()), now, out)),
        Err(InquiryError::Refused(
            inquiry::RefusedError::CannotSubscribe(_)
        ))
    ));
    let set = inquiry::Set::full(
        target(),
        property::Data::ResourceList(resource_list::List::new()),
    )
    .unwrap();
    assert!(matches!(
        collected(|out| init.set(&set, now, out)),
        Err(InquiryError::Refused(
            inquiry::RefusedError::CannotSet { .. }
        ))
    ));
}

// M2-103 §3.2 steps 2 and 3: after the Capabilities Reply the Initiator gets
// ResourceList, which has an entry for each Resource and none for itself.
/// Spec: m2-103/9.1#1
#[test]
fn the_resource_list_is_got_after_the_capabilities() {
    let link = Link::new(store(), 256);
    assert!(matches!(link.events[0], Event::Capabilities(_)));
    let Event::ResourceList(list) = &link.events[1] else {
        panic!("{:?}", link.events);
    };
    assert_eq!(*list, link.store.resource_list());
    assert_eq!(link.init.resource_list(), Some(list));
    assert!(list.entry(&Defined::ResourceList).is_none());
    assert!(list.entry(&Defined::DeviceInfo).is_some());
    assert!(
        list.entry(&custom("X-ProgramEdit"))
            .unwrap()
            .require_res_id()
    );
}

// M2-103 §14.2: a Resource the ResourceList does not have is refused before it is sent.
#[test]
fn a_resource_not_in_the_list_is_refused_by_the_initiator() {
    let mut link = Link::new(store(), 256);
    let made = collected(|out| link.init.get(&get(Defined::ModeList), link.now, out));
    assert!(matches!(
        made,
        Err(InquiryError::Refused(inquiry::RefusedError::NotListed(_)))
    ));
}

// M2-103 §10: a Set the entry does not allow is not sent; and one the Responder
// refuses comes back with its status.
#[test]
fn a_set_the_entry_does_not_allow_is_refused_before_it_is_sent() {
    let mut link = Link::new(store(), 256);
    let sent = link.wire.len();
    let set = inquiry::Set::full(
        target(Defined::ChannelMode),
        property::Data::ChannelMode(channel_mode::Mode::OmniOnPoly),
    )
    .unwrap();
    assert!(matches!(
        collected(|out| link.init.set(&set, link.now, out)),
        Err(InquiryError::Refused(
            inquiry::RefusedError::CannotSet { .. }
        ))
    ));
    assert_eq!(link.wire.len(), sent);
}
