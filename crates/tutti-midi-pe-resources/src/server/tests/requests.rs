//! Tests of the server requests.

use crate::testing::*;
use crate::*;
use std::num::NonZeroU32;
use tutti_midi_ci::CiHeader;
use tutti_midi_ci::CiMessage;
use tutti_midi_ci::Decoded;
use tutti_midi_ci::Muid;
use tutti_midi_ci::PartialError;
use tutti_midi_ci::PartialUpdate;
use tutti_midi_ci::PartialValue;
use tutti_midi_ci::PeCall;
use tutti_midi_ci::PeCapabilities;
use tutti_midi_ci::PeCiMessage;
use tutti_midi_ci::PeExtra;
use tutti_midi_ci::PeExtraError;
use tutti_midi_ci::PeFlowControl;
use tutti_midi_ci::PeHeader;
use tutti_midi_ci::PeJson;
use tutti_midi_ci::PeMessageKind;
use tutti_midi_ci::PeObject;
use tutti_midi_ci::PeOutcome;
use tutti_midi_ci::PePage;
use tutti_midi_ci::PeSet;
use tutti_midi_ci::PeSetScope;
use tutti_midi_ci::PeStatus;
use tutti_midi_ci::ResourceId;
use tutti_midi_ci::ResourceName;
use tutti_midi_ci::SimultaneousRequests;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_test_support::collected;

// M2-103 §3.2 steps 2 and 3: after the Capabilities Reply the Initiator gets
// ResourceList, which has an entry for each Resource and none for itself.
/// Spec: m2-103/9.1#1
#[test]
fn the_resource_list_is_got_after_the_capabilities() {
    let link = Link::new(store(), 256);
    assert!(matches!(link.events[0], ResourceEvent::Ready(_)));
    let ResourceEvent::ResourceList(list) = &link.events[1] else {
        panic!("{:?}", link.events);
    };
    assert_eq!(*list, link.store.resource_list());
    assert_eq!(link.init.resource_list(), Some(list));
    assert!(list.entry(&StandardResource::ResourceList).is_none());
    assert!(list.entry(&StandardResource::DeviceInfo).is_some());
    assert!(
        list.entry(&custom("X-ProgramEdit"))
            .unwrap()
            .require_res_id()
    );
}

// M2-103 §8.2 Tables 17 and 18, M2-105 Table 6: Get DeviceInfo.
/// Spec: m2-105/3.1#1, m2-105/3.2#1
#[test]
fn get_returns_the_data_of_the_resource() {
    let mut link = Link::new(store(), 256);
    let made = collected(|out| {
        link.init
            .get(&get(StandardResource::DeviceInfo), link.now, out)
    });
    let call = link.call(made);
    assert_eq!(link.got(call), Ok(PeData::DeviceInfo(device_info())));
}

// M2-103 §14.2: a Resource the ResourceList does not have is refused before it is sent.
#[test]
fn a_resource_not_in_the_list_is_refused_by_the_initiator() {
    let mut link = Link::new(store(), 256);
    let made = collected(|out| {
        link.init
            .get(&get(StandardResource::ModeList), link.now, out)
    });
    assert!(matches!(
        made,
        Err(CallError::Refused(RequestRefusedError::NotListed(_)))
    ));
}

// M2-103 Table 15: 404 is a Resource the device does not support or find, and the
// same for an entry of one it has.
#[test]
fn the_responder_answers_404_for_what_it_does_not_have() {
    let mut raw = Raw::new();
    assert_eq!(
        raw.status(PeCall::Get(pe_get("ModeList"))),
        PeStatus::NotFound
    );
    let mut other_entry = pe_get("ProgramList");
    other_entry.res_id = ResourceId::new("nothere");
    assert_eq!(raw.status(PeCall::Get(other_entry)), PeStatus::NotFound);
}

// M2-103 §8.5, Table 15: an inquiry that breaks the rule of `resId`, or asks a
// Resource that does not paginate for a page, is 400.
#[test]
fn the_responder_answers_400_for_a_request_that_breaks_a_rule() {
    let mut raw = Raw::new();
    // ProgramList needs a resId.
    assert_eq!(
        raw.status(PeCall::Get(pe_get("ProgramList"))),
        PeStatus::BadRequest
    );
    // DeviceInfo has none.
    let mut with_id = pe_get("DeviceInfo");
    with_id.res_id = ResourceId::new("x");
    assert_eq!(raw.status(PeCall::Get(with_id)), PeStatus::BadRequest);
    // DeviceInfo does not paginate.
    let mut paged = pe_get("DeviceInfo");
    paged.page = Some(PePage {
        offset: 0,
        limit: NonZeroU32::new(1).unwrap(),
    });
    assert_eq!(raw.status(PeCall::Get(paged)), PeStatus::BadRequest);
}

// M2-103 Table 15: 400 is Property Data that is not right.
#[test]
fn the_responder_answers_400_for_data_that_is_not_the_resources() {
    let mut raw = Raw::new();
    for body in ["1", r#""yes""#, "{", ""] {
        let set = PeSet::new(
            ResourceName::new("LocalOn").unwrap(),
            body.as_bytes().to_vec(),
        );
        assert_eq!(
            raw.status(PeCall::Set(set)),
            PeStatus::BadRequest,
            "{body:?}"
        );
    }
    let mut partial = PeSet::new(
        ResourceName::new("X-ProgramEdit").unwrap(),
        br#"{"/nowhere/x":1}"#.to_vec(),
    );
    partial.res_id = ResourceId::new("abcd");
    partial.scope = tutti_midi_ci::PeSetScope::Partial;
    assert_eq!(raw.status(PeCall::Set(partial)), PeStatus::BadRequest);
}

// The Responder holds no store: each call is handed the one it answers from, so a
// Get answers from the store of that call.
#[test]
fn a_get_is_answered_from_the_store_the_responder_is_handed() {
    let mut link = Link::new(store(), 256);
    let made = collected(|out| {
        link.init
            .get(&get(StandardResource::LocalOn), link.now, out)
    });
    let call = link.call(made);
    assert_eq!(link.got(call), Ok(PeData::LocalOn(false)));

    let mut other = store();
    other.put(None, PeData::LocalOn(true)).expect("declared");
    link.store = other;
    let made = collected(|out| {
        link.init
            .get(&get(StandardResource::LocalOn), link.now, out)
    });
    let call = link.call(made);
    assert_eq!(link.got(call), Ok(PeData::LocalOn(true)));
}

// M2-103 §10.2 Tables 31 to 38: a Partial Set changes the two elements and the
// Get after it has them.
/// Spec: m2-103/10#4, m2-103/10#6
#[test]
fn a_partial_set_changes_what_a_later_get_returns() {
    let mut link = Link::new(store(), 256);
    let program = entry_target(custom("X-ProgramEdit"), "abcd");
    let update = PartialUpdate::new()
        .with(pointer("/pitchEnvelope/rates/0"), PartialValue::Integer(80))
        .with(
            pointer("/pitchEnvelope/levels/0"),
            PartialValue::Integer(60),
        );
    let made = collected(|out| {
        link.init.set(
            &ResourceSet::partial(program.clone(), update),
            link.now,
            out,
        )
    });
    let call = link.call(made);
    assert_eq!(link.set_result(call), Ok(PeStatus::Ok));
    assert!(matches!(
        link.served.last(),
        Some(ResponderEvent::Changed {
            how: PeSetScope::Partial,
            ..
        })
    ));
    let made = collected(|out| link.init.get(&ResourceGet::new(program), link.now, out));
    let call = link.call(made);
    let expected = PeData::decode(
        custom("X-ProgramEdit"),
        &json(
            r#"{"name":"PIANO 4","lfoSpeed":30,"lfoWaveform":"triangle",
            "pitchEnvelope":{"rates":[80,67,95,60],"levels":[60,50,50,50]}}"#,
        ),
    )
    .unwrap();
    assert_eq!(link.got(call), Ok(expected));
}

// M2-103 §10: a Set the entry does not allow is not sent; and one the Responder
// refuses comes back with its status.
#[test]
fn a_set_the_entry_does_not_allow_is_refused_before_it_is_sent() {
    let mut link = Link::new(store(), 256);
    let sent = link.wire.len();
    let set = ResourceSet::full(
        target(StandardResource::ChannelMode),
        PeData::ChannelMode(PeMidiMode::OmniOnPoly),
    )
    .unwrap();
    assert!(matches!(
        collected(|out| link.init.set(&set, link.now, out)),
        Err(CallError::Refused(RequestRefusedError::CannotSet { .. }))
    ));
    assert_eq!(link.wire.len(), sent);
}

// M2-101 §8: a message from a device the Responder has not been told of is not
// answered, and a device it forgets has no Subscriptions (M2-103 §11.5).
#[test]
fn a_responder_serves_only_the_peers_it_accepted() {
    let mut link = Link::new(store(), 256);
    let stranger = CiMessage::PropertyExchange {
        header: CiHeader::new(Muid::new(0x0400_0004).unwrap()),
        destination: Muid::new(PEER).unwrap(),
        message: PeCiMessage::CapabilitiesInquiry(PeCapabilities::new(
            SimultaneousRequests::new(1).unwrap(),
        )),
    };
    assert!(
        collected(|out| link.resp.on_message(
            &mut link.store,
            &Decoded::Message(stranger),
            link.now,
            out
        ))
        .is_empty()
    );
    let made = collected(|out| {
        link.init
            .subscribe(&get(StandardResource::ChannelList), link.now, out)
    });
    link.call(made);
    assert_eq!(link.resp.subscriptions().count(), 1);
    link.resp.forget(Muid::new(OURS).unwrap());
    assert_eq!(link.resp.subscriptions().count(), 0);
}

// M2-103 §7.4.1, Table 15: a Reply uses a status of the table, and 400 carries a hint.
#[test]
fn a_refusal_carries_a_message() {
    let mut raw = Raw::new();
    let PeOutcome::Failed(response) = raw.outcome(PeCall::Get(pe_get("ProgramList"))) else {
        panic!("not a failure");
    };
    assert!(response.header.message.is_some());
}

// M2-103 §14: the ResourceList reply is the list of every Resource the device
// supports, the standard ones and the manufacturer's, and no other.
/// Spec: m2-103/14#1, m2-103/14#3
#[test]
fn the_resource_list_reply_has_every_declared_resource() {
    let mut raw = Raw::new();
    let list = resource_list_on_the_wire(&mut raw);
    let names: Vec<&str> = list
        .as_slice()
        .iter()
        .map(|e| e.resource().as_str())
        .collect();
    assert_eq!(
        names,
        [
            "DeviceInfo",
            "ChannelList",
            "ProgramList",
            "LocalOn",
            "ChannelMode",
            "X-ProgramEdit",
            "X-Blob",
            "X-BigBlob",
        ]
    );
    // Each listed Resource is one the Responder serves.
    for entry in list.as_slice() {
        let id = entry_id_of(entry.resource());
        assert_eq!(
            raw.status(PeCall::Get(pe_get_of(entry, id))),
            PeStatus::Ok,
            "{}",
            entry.resource()
        );
    }
}

// M2-103 §14.2: requireResId says an inquiry must carry resId, and one that does
// not is refused with 400, where a resId on a Resource without one is too.
/// Spec: m2-103/14.2#2
#[test]
fn an_inquiry_without_the_res_id_the_entry_requires_is_refused() {
    let mut raw = Raw::new();
    let list = resource_list_on_the_wire(&mut raw);
    let mut required = Vec::new();
    for entry in list.as_slice() {
        let name = entry.resource().as_str();
        let bare = raw.status(PeCall::Get(pe_get_of(entry, None)));
        let with = raw.status(PeCall::Get(pe_get_of(entry, Some("abcd"))));
        if entry.require_res_id() {
            required.push(name);
            assert_eq!(bare, PeStatus::BadRequest, "{name} without resId");
        } else {
            assert_eq!(bare, PeStatus::Ok, "{name}");
            assert_eq!(with, PeStatus::BadRequest, "{name} with resId");
        }
    }
    assert_eq!(required, ["ProgramList", "X-ProgramEdit"]);
}

// A change to a Resource the store declares but holds no data of names the
// Resource, and so does a Set whose data is another Resource's.
#[test]
fn a_publish_that_cannot_be_made_names_the_resource() {
    let mut link = Link::new(store(), 256);
    let update = PartialUpdate::new().with(pointer("/a"), PartialValue::Integer(1));
    let empty = ResourceTarget::try_from(StandardResource::ProgramList)
        .unwrap_or_else(|_| crate::testing::entry_target(StandardResource::ProgramList, "none"));
    assert_eq!(
        collected(|out| link
            .resp
            .change(&mut link.store, &empty, update, link.now, out))
        .map(|((), v)| v),
        Err(PublishError::NoData(StandardResource::ProgramList.into()))
    );
    let local_on = crate::testing::target(StandardResource::LocalOn);
    assert_eq!(
        collected(|out| link.resp.publish(
            &mut link.store,
            &local_on,
            PeData::ExternalSync(true),
            link.now,
            out
        ))
        .map(|((), v)| v),
        Err(PublishError::DataOfAnotherResource {
            data: StandardResource::ExternalSync.into(),
            target: StandardResource::LocalOn.into(),
        })
    );
}

// M2-103 §7.1.1, §10: one JSON value type reads and writes both: a header property
// and a change of a Partial Set are scalars, Property Data is anything.
#[test]
fn a_header_property_and_a_change_are_scalars_of_the_one_json_type() {
    let mut extra = PeExtra::default();
    let name = tutti_midi_ci::PropertyName::new("x-a").unwrap();
    assert_eq!(
        extra.insert(name.clone(), PeJson::Array(vec![])),
        Err(PeExtraError::NotScalar)
    );
    assert_eq!(
        extra.insert(name.clone(), PeJson::Null),
        Err(PeExtraError::NotScalar)
    );
    assert!(extra.insert(name, PeJson::Integer(1)).is_ok());
    assert_eq!(
        PartialValue::try_from(&PeJson::Object(PeObject::new())),
        Err(PartialError::NotAChange)
    );
    // The grammar of Header Data has no whitespace and no nesting; Property Data has both.
    assert!(PeHeader::try_from(br#"{"resource": "A"}"#.as_slice()).is_err());
    assert!(PeHeader::try_from(br#"{"resource":"A","x-n":[1]}"#.as_slice()).is_err());
    assert!(PeJson::try_from(br#"{"resource": "A", "x-n": [1]}"#.as_slice()).is_ok());
}

// M2-103 Table 72: a `resId` of a Link, and the `actionResId` of a selector, are 1 to
// 36 characters of letters, digits and underscores, and no other.
/// Spec: m2-103/13.1.2#7
#[test]
fn a_link_res_id_has_only_the_characters_of_a_res_id() {
    let entry = |res_id: &str, action_res_id: &str| {
        format!(
            r#"[{{"title":"T","channel":1,"links":[{{"resource":"X-OptionList","resId":"{res_id}",
            "role":"selectorAction","actionResource":"X-O","actionResId":"{action_res_id}",
            "selectedProperty":"p"}}]}}]"#
        )
    };
    let reads = |text: String| PeData::decode(StandardResource::ChannelList, &json(&text)).is_ok();
    assert!(reads(entry("a_1", "b_2")));
    let too_long = "a".repeat(37);
    for bad in ["", "a b", "a-b", "a/b", "a.b", too_long.as_str()] {
        assert!(!reads(entry(bad, "b_2")), "resId {bad:?}");
        assert!(!reads(entry("a_1", bad)), "actionResId {bad:?}");
    }
    // The resId the Initiator fills into the Set it makes is the Link's, in those
    // characters.
    let text = r#"[{"title":"T","channel":1,"links":[{"resource":"X-OptionList","resId":"a_1",
        "role":"selectorAction","actionResource":"X-ProgramEdit","actionResId":"abcd",
        "selectedProperty":"p"}]}]"#;
    let PeData::ChannelList(list) =
        PeData::decode(StandardResource::ChannelList, &json(text)).unwrap()
    else {
        panic!("not ChannelList");
    };
    let mut chosen = PeObject::new();
    chosen.insert("p", program_edit().to_json().unwrap());
    let set = ResourceSet::from_selection(&list.as_slice()[0].links[0], &chosen).unwrap();
    let mut link = Link::new(store(), 256);
    let made = collected(|out| link.init.set(&set, link.now, out));
    link.call(made);
    let sent: Vec<_> = link
        .wire
        .iter()
        .filter_map(|(to_resp, m)| match m {
            CiMessage::PropertyExchange {
                message: PeCiMessage::Chunk { kind, chunk },
                ..
            } if *to_resp && *kind == PeMessageKind::SET_INQUIRY && !chunk.header().is_empty() => {
                match PeHeader::try_from(chunk.header()) {
                    Ok(PeHeader::Request(request)) => Some(request),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect();
    let [request] = &sent[..] else {
        panic!("one Set inquiry, got {sent:?}");
    };
    let res_id = request
        .res_id
        .as_ref()
        .expect("the resId is filled")
        .as_str();
    assert_eq!(res_id, "abcd");
    assert!(
        res_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    );
}

// M2-103 §14: ResourceList has no entry that declares pagination, Flow Control or
// Subscription, so a Get of it with a page is 400, with Flow Control 406, and a
// Start Subscription to it 405.
#[test]
fn the_responder_refuses_resource_list_what_it_does_not_declare() {
    let mut raw = Raw::new();
    let mut paged = pe_get("ResourceList");
    paged.page = Some(PePage {
        offset: 0,
        limit: NonZeroU32::new(1).unwrap(),
    });
    assert_eq!(raw.status(PeCall::Get(paged)), PeStatus::BadRequest);
    let mut flow = pe_get("ResourceList");
    flow.flow_control = PeFlowControl::On;
    assert_eq!(
        raw.status(PeCall::Get(flow)),
        PeStatus::FlowControlUnsupported
    );
    assert_eq!(
        raw.status(PeCall::Subscribe(pe_get("ResourceList"))),
        PeStatus::NotAllowed
    );
}

// M2-103 §10: a change to a Resource that is not declared is the store's refusal; a
// change that cannot be made is the change's.
#[test]
fn a_publish_the_store_refuses_and_a_change_that_cannot_be_made_name_their_cause() {
    let mut link = Link::new(store(), 256);
    let undeclared = crate::testing::target(StandardResource::ExternalSync);
    assert!(matches!(
        collected(|out| link.resp.publish(
            &mut link.store,
            &undeclared,
            PeData::ExternalSync(true),
            link.now,
            out
        ))
        .map(|((), v)| v),
        Err(PublishError::Store(StoreError::NotDeclared(_)))
    ));
    let device = crate::testing::target(StandardResource::DeviceInfo);
    let update = PartialUpdate::new().with(pointer("/nowhere/deeper"), PartialValue::Integer(1));
    assert!(matches!(
        collected(|out| link
            .resp
            .change(&mut link.store, &device, update, link.now, out))
        .map(|((), v)| v),
        Err(PublishError::Change(_))
    ));
}
