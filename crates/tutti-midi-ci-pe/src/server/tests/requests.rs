//! Tests of the server requests.

use crate::PeCall;
use crate::PeOutcome;
use crate::PeSet;
use crate::chunk::PeFlowControl;
use crate::header::PartialUpdate;
use crate::header::PartialValue;
use crate::header::PePage;
use crate::header::PeSetScope;
use crate::header::ResourceId;
use crate::header::ResourceName;
use crate::status::PeStatus;
use crate::testing::*;
use crate::*;
use std::num::NonZeroU32;
use tutti_midi_ci::CiHeader;
use tutti_midi_ci::CiMessage;
use tutti_midi_ci::Decoded;
use tutti_midi_ci::Muid;
use tutti_midi_ci::PeCapabilities;
use tutti_midi_ci::PeCiMessage;
use tutti_midi_ci::SimultaneousRequests;
use tutti_midi_ci::property_exchange;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_testing::collected;
use tutti_midi1::channel_mode::ChannelMode;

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
    partial.scope = crate::header::PeSetScope::Partial;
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

// M2-101 §8: a message from a device the Responder has not been told of is not
// answered, and a device it forgets has no Subscriptions (M2-103 §11.5).
#[test]
fn a_responder_serves_only_the_peers_it_accepted() {
    let mut link = Link::new(store(), 256);
    let stranger = CiMessage::PropertyExchange(property_exchange::Message {
        header: CiHeader::new(Muid::new(0x0400_0004).unwrap()),
        destination: Muid::new(PEER).unwrap(),
        message: PeCiMessage::CapabilitiesInquiry(PeCapabilities::new(
            SimultaneousRequests::new(1).unwrap(),
        )),
    });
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

// M2-103 §8.7, M2-109 §2.3 Table: Set LocalOn, then Get it.
/// Spec: m2-109/2.2#1, m2-109/2.3#1
#[test]
fn set_replaces_the_data_and_get_reads_it_back() {
    let mut link = Link::new(store(), 256);
    let set = ResourceSet::full(target(StandardResource::LocalOn), PeData::LocalOn(true)).unwrap();
    let made = collected(|out| link.init.set(&set, link.now, out));
    let call = link.call(made);
    assert_eq!(link.set_result(call), Ok(PeStatus::Ok));
    assert!(matches!(
        link.served.last(),
        Some(ResponderEvent::Changed {
            how: PeSetScope::Whole,
            ..
        })
    ));
    let made = collected(|out| {
        link.init
            .get(&get(StandardResource::LocalOn), link.now, out)
    });
    let call = link.call(made);
    assert_eq!(link.got(call), Ok(PeData::LocalOn(true)));
}

/// A device with the five Simple Resources of M2-108, M2-109 and M2-112 holding the
/// values their specs' Get examples reply with.
fn simple_resources_store() -> ResourceStore {
    let mut store = ResourceStore::new();
    let channel = |n| tutti_midi1::MidiChannel::new(n).unwrap();
    for (resource, data) in [
        (
            StandardResource::ChannelMode,
            PeData::ChannelMode(ChannelMode::OmniOffPoly),
        ),
        (
            StandardResource::BasicChannelRx,
            PeData::BasicChannelRx(channel(0)),
        ),
        (
            StandardResource::BasicChannelTx,
            PeData::BasicChannelTx(channel(0)),
        ),
        (StandardResource::LocalOn, PeData::LocalOn(false)),
        (StandardResource::ExternalSync, PeData::ExternalSync(false)),
    ] {
        store.declare(ResourceEntry::standard(resource).build().unwrap());
        store.put(None, data).unwrap();
    }
    store
}

// M2-108 §2.2, §3.2, §4.2, M2-112 §2.1: Get of ChannelMode answers 3, of BasicChannelRx
// and BasicChannelTx answers 1 and of ExternalSync answers false (LocalOn's false is
// M2-109 §2.2's).
/// Spec: m2-108/2.2#1, m2-108/3.2#1, m2-108/4.2#1, m2-112/2.1#1
#[test]
fn get_answers_the_simple_resources_as_the_specs_examples_do() {
    let mut link = Link::new(simple_resources_store(), 256);
    let wire = |link: &mut Link, resource| {
        let made = collected(|out| link.init.get(&get(resource), link.now, out));
        let call = link.call(made);
        link.got(call).unwrap().to_json().unwrap().encode()
    };
    for (resource, body) in [
        (StandardResource::ChannelMode, "3"),
        (StandardResource::BasicChannelRx, "1"),
        (StandardResource::BasicChannelTx, "1"),
        (StandardResource::LocalOn, "false"),
        (StandardResource::ExternalSync, "false"),
    ] {
        assert_eq!(wire(&mut link, resource), body.as_bytes(), "{resource}");
    }
}

// M2-108 §3.3, §4.3, M2-112 §2.2: Set of BasicChannelRx and BasicChannelTx to 2 and of
// ExternalSync to true is answered 200 and changes the Resource; M2-108 §2.1: the mode
// is changed with Control Change messages, so ChannelMode is no Set Resource.
/// Spec: m2-108/3.3#1, m2-108/4.3#1, m2-112/2.2#1
#[test]
fn set_changes_the_settable_simple_resources_and_not_channel_mode() {
    let mut link = Link::new(simple_resources_store(), 256);
    let channel_2 = tutti_midi1::MidiChannel::new(1).unwrap();
    for (resource, data) in [
        (
            StandardResource::BasicChannelRx,
            PeData::BasicChannelRx(channel_2),
        ),
        (
            StandardResource::BasicChannelTx,
            PeData::BasicChannelTx(channel_2),
        ),
        (StandardResource::ExternalSync, PeData::ExternalSync(true)),
    ] {
        let set = ResourceSet::full(target(resource), data.clone()).unwrap();
        let made = collected(|out| link.init.set(&set, link.now, out));
        let call = link.call(made);
        assert_eq!(link.set_result(call), Ok(PeStatus::Ok), "{resource}");
        assert_eq!(link.store.get(&target(resource)), Some(&data));
    }
    let mode = target(StandardResource::ChannelMode);
    let set =
        ResourceSet::full(mode.clone(), PeData::ChannelMode(ChannelMode::OmniOnPoly)).unwrap();
    // The Initiator refuses at the call: the entry's `canSet` is `none`.
    assert!(matches!(
        collected(|out| link.init.set(&set, link.now, out)),
        Err(CallError::Refused(RequestRefusedError::CannotSet { .. }))
    ));
    assert_eq!(
        link.store.get(&mode),
        Some(&PeData::ChannelMode(ChannelMode::OmniOffPoly))
    );
}

// M2-112 §2.3: a Responder that supports ExternalSync declares it in its reply to a
// ResourceList inquiry, with the others it supports.
/// Spec: m2-112/2.3#1, m2-112/2.3#2
#[test]
fn the_resource_list_reply_declares_external_sync() {
    let mut link = Link::new(simple_resources_store(), 256);
    let made = collected(|out| {
        link.init
            .get(&get(StandardResource::ResourceList), link.now, out)
    });
    let call = link.call(made);
    let Ok(PeData::ResourceList(list)) = link.got(call) else {
        panic!("no ResourceList");
    };
    let names: Vec<&str> = list
        .as_slice()
        .iter()
        .map(|e| e.resource().as_str())
        .collect();
    assert_eq!(
        names,
        [
            "ChannelMode",
            "BasicChannelRx",
            "BasicChannelTx",
            "LocalOn",
            "ExternalSync"
        ]
    );
}
