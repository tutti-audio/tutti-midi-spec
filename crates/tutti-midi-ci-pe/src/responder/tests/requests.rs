//! Tests of the server requests.

use crate::chunk::FlowControl;
use crate::encoding::Mutual;
use crate::header;
use crate::header::Change;
use crate::header::PartialUpdate;
use crate::header::PartialValue;
use crate::header::ResourceId;
use crate::header::ResourceName;
use crate::initiator::InquiryError;
use crate::resource::Defined;
use crate::resource::resource_list;
use crate::resource::resource_list::CanSet;
use crate::responder::Event;
use crate::responder::PublishError;
use crate::status;
use crate::testing::*;
use crate::transaction;
use crate::transaction::TransactionError;
use crate::*;
use std::num::NonZeroU32;
use tutti_midi_ci::Muid;
use tutti_midi_ci::header::Header;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::message::Decoded;
use tutti_midi_ci::property_exchange;
use tutti_midi_ci::property_exchange::Capabilities;
use tutti_midi_ci::property_exchange::SimultaneousRequests;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_testing::collected;
use tutti_midi1::channel_mode;

// M2-103 §8.2 Tables 17 and 18, M2-105 Table 6: Get DeviceInfo.
/// Spec: m2-105/3.1#1, m2-105/3.2#1
#[test]
fn get_returns_the_data_of_the_resource() {
    let mut link = Link::new(store(), 256);
    let made = collected(|out| link.init.get(&get(Defined::DeviceInfo), link.now, out));
    let call = link.inquiry(made);
    assert_eq!(
        link.got(call),
        Ok(property::Data::DeviceInfo(device_info()))
    );
}

// M2-103 Table 15: 404 is a Resource the device does not support or find, and the
// same for an entry of one it has.
#[test]
fn the_responder_answers_404_for_what_it_does_not_have() {
    let mut raw = Raw::new();
    assert_eq!(
        raw.status(transaction::Inquiry::Get(pe_get("ModeList"))),
        status::Code::ResourceNotFound
    );
    let mut other_entry = pe_get("ProgramList");
    other_entry.res_id = ResourceId::new("nothere");
    assert_eq!(
        raw.status(transaction::Inquiry::Get(other_entry)),
        status::Code::ResourceNotFound
    );
}

// M2-103 §8.5, Table 15: an inquiry that breaks the rule of `resId`, or asks a
// Resource that does not paginate for a page, is 400.
#[test]
fn the_responder_answers_400_for_a_request_that_breaks_a_rule() {
    let mut raw = Raw::new();
    // ProgramList needs a resId.
    assert_eq!(
        raw.status(transaction::Inquiry::Get(pe_get("ProgramList"))),
        status::Code::BadRequest
    );
    // DeviceInfo has none.
    let mut with_id = pe_get("DeviceInfo");
    with_id.res_id = ResourceId::new("x");
    assert_eq!(
        raw.status(transaction::Inquiry::Get(with_id)),
        status::Code::BadRequest
    );
    // DeviceInfo does not paginate.
    let mut paged = pe_get("DeviceInfo");
    paged.page = Some(header::Page {
        offset: 0,
        limit: NonZeroU32::new(1).unwrap(),
    });
    assert_eq!(
        raw.status(transaction::Inquiry::Get(paged)),
        status::Code::BadRequest
    );
}

// M2-103 Table 15: 400 is Property Data that is not right.
#[test]
fn the_responder_answers_400_for_data_that_is_not_the_resources() {
    let mut raw = Raw::new();
    for body in ["1", r#""yes""#, "{", ""] {
        let set = transaction::Set::new(
            ResourceName::new("LocalOn").unwrap(),
            body.as_bytes().to_vec(),
        );
        assert_eq!(
            raw.status(transaction::Inquiry::Set(set)),
            status::Code::BadRequest,
            "{body:?}"
        );
    }
    let mut partial = transaction::Set::new(
        ResourceName::new("X-ProgramEdit").unwrap(),
        br#"{"/nowhere/x":1}"#.to_vec(),
    );
    partial.res_id = ResourceId::new("abcd");
    partial.scope = crate::header::Change::Partial(());
    assert_eq!(
        raw.status(transaction::Inquiry::Set(partial)),
        status::Code::BadRequest
    );
}

// The Responder holds no store: each call is handed the one it answers from, so a
// Get answers from the store of that call.
#[test]
fn a_get_is_answered_from_the_store_the_responder_is_handed() {
    let mut link = Link::new(store(), 256);
    let made = collected(|out| link.init.get(&get(Defined::LocalOn), link.now, out));
    let call = link.inquiry(made);
    assert_eq!(link.got(call), Ok(property::Data::LocalOn(false)));

    let mut other = store();
    other
        .put(None, property::Data::LocalOn(true))
        .expect("declared");
    link.store = other;
    let made = collected(|out| link.init.get(&get(Defined::LocalOn), link.now, out));
    let call = link.inquiry(made);
    assert_eq!(link.got(call), Ok(property::Data::LocalOn(true)));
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
            &inquiry::Set::partial(program.clone(), update),
            link.now,
            out,
        )
    });
    let call = link.inquiry(made);
    assert_eq!(link.set_result(call), Ok(status::Code::Ok));
    assert!(matches!(
        link.answered.last(),
        Some(Event::Set {
            how: Change::Partial(()),
            ..
        })
    ));
    let made = collected(|out| link.init.get(&inquiry::Get::new(program), link.now, out));
    let call = link.inquiry(made);
    let expected = property::Data::decode(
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
fn a_responder_answers_only_the_peers_it_accepted() {
    let mut link = Link::new(store(), 256);
    let stranger = ci_message::Message::PropertyExchange(
        property_exchange::Message::CapabilitiesInquiry(property_exchange::CapabilitiesInquiry {
            header: Header::new(Muid::new(0x0400_0004).unwrap()),
            destination: Muid::new(PEER).unwrap(),
            capabilities: Capabilities::new(SimultaneousRequests::new(1).unwrap()),
        }),
    );
    assert!(
        collected(|out| link.responder.on_message(
            &mut link.store,
            &Decoded::Message(stranger),
            link.now,
            out
        ))
        .is_empty()
    );
    let made = collected(|out| {
        link.init
            .subscribe(&get(Defined::ChannelList), link.now, out)
    });
    link.inquiry(made);
    assert_eq!(link.responder.subscriptions().count(), 1);
    link.responder.invalidate_muid(Muid::new(OURS).unwrap());
    assert_eq!(link.responder.subscriptions().count(), 0);
}

// M2-103 §7.4.1, Table 15: a Reply uses a status of the table, and 400 carries a hint.
#[test]
fn a_refusal_carries_a_message() {
    let mut raw = Raw::new();
    let Err(TransactionError::Failed(response)) =
        raw.result(transaction::Inquiry::Get(pe_get("ProgramList")))
    else {
        panic!("not a failure");
    };
    assert!(response.header.message.is_some());
}

// M2-103 §14: the ResourceList reply is the list of every Resource the device
// supports, the standard ones and the manufacturer's, and no other.
/// Spec: m2-103/14#1, m2-103/14#3, m2-103/8.4#1, m2-103/3.1#2, m2-103/9.1#2, m2-111/1.5#1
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
            raw.status(transaction::Inquiry::Get(pe_get_of(entry, id))),
            status::Code::Ok,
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
        let bare = raw.status(transaction::Inquiry::Get(pe_get_of(entry, None)));
        let with = raw.status(transaction::Inquiry::Get(pe_get_of(entry, Some("abcd"))));
        if entry.require_res_id() {
            required.push(name);
            assert_eq!(bare, status::Code::BadRequest, "{name} without resId");
        } else {
            assert_eq!(bare, status::Code::Ok, "{name}");
            assert_eq!(with, status::Code::BadRequest, "{name} with resId");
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
    let empty = inquiry::Target::try_from(Defined::ProgramList)
        .unwrap_or_else(|_| crate::testing::entry_target(Defined::ProgramList, "none"));
    assert_eq!(
        collected(|out| link
            .responder
            .partial(&mut link.store, &empty, update, link.now, out))
        .map(|((), v)| v),
        Err(PublishError::NoData(Defined::ProgramList.into()))
    );
    let local_on = crate::testing::target(Defined::LocalOn);
    assert_eq!(
        collected(|out| link.responder.full(
            &mut link.store,
            &local_on,
            property::Data::ExternalSync(true),
            link.now,
            out
        ))
        .map(|((), v)| v),
        Err(PublishError::WrongResource {
            data: Defined::ExternalSync.into(),
            target: Defined::LocalOn.into(),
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
    paged.page = Some(header::Page {
        offset: 0,
        limit: NonZeroU32::new(1).unwrap(),
    });
    assert_eq!(
        raw.status(transaction::Inquiry::Get(paged)),
        status::Code::BadRequest
    );
    let mut flow = pe_get("ResourceList");
    flow.flow_control = FlowControl::On;
    assert_eq!(
        raw.status(transaction::Inquiry::Get(flow)),
        status::Code::FlowControlNotSupported
    );
    assert_eq!(
        raw.status(transaction::Inquiry::Subscribe(pe_get("ResourceList"))),
        status::Code::ResourceNotAllowed
    );
}

// M2-103 §10: a change to a Resource that is not declared is the store's refusal; a
// change that cannot be made is the change's.
#[test]
fn a_publish_the_store_refuses_and_a_change_that_cannot_be_made_name_their_cause() {
    let mut link = Link::new(store(), 256);
    let undeclared = crate::testing::target(Defined::ExternalSync);
    assert!(matches!(
        collected(|out| link.responder.full(
            &mut link.store,
            &undeclared,
            property::Data::ExternalSync(true),
            link.now,
            out
        ))
        .map(|((), v)| v),
        Err(PublishError::Store(store::Error::NotDeclared(_)))
    ));
    let device = crate::testing::target(Defined::DeviceInfo);
    let update = PartialUpdate::new().with(pointer("/nowhere/deeper"), PartialValue::Integer(1));
    assert!(matches!(
        collected(|out| link
            .responder
            .partial(&mut link.store, &device, update, link.now, out))
        .map(|((), v)| v),
        Err(PublishError::Change(_))
    ));
}

// M2-103 §8.7, M2-109 §2.3 Table: Set LocalOn, then Get it.
/// Spec: m2-109/2.2#1, m2-109/2.3#1
#[test]
fn set_replaces_the_data_and_get_reads_it_back() {
    let mut link = Link::new(store(), 256);
    let set = inquiry::Set::full(target(Defined::LocalOn), property::Data::LocalOn(true)).unwrap();
    let made = collected(|out| link.init.set(&set, link.now, out));
    let call = link.inquiry(made);
    assert_eq!(link.set_result(call), Ok(status::Code::Ok));
    assert!(matches!(
        link.answered.last(),
        Some(Event::Set {
            how: Change::Full(()),
            ..
        })
    ));
    let made = collected(|out| link.init.get(&get(Defined::LocalOn), link.now, out));
    let call = link.inquiry(made);
    assert_eq!(link.got(call), Ok(property::Data::LocalOn(true)));
}

/// A device with the five Simple Resources of M2-108, M2-109 and M2-112 holding the
/// values their specs' Get examples reply with.
fn simple_resources_store() -> store::Store {
    let mut store = crate::testing::empty_store();
    let channel = |n| tutti_midi1::MidiChannel::new(n).unwrap();
    for (resource, data) in [
        (
            Defined::ChannelMode,
            property::Data::ChannelMode(channel_mode::Mode::OmniOffPoly),
        ),
        (
            Defined::BasicChannelRx,
            property::Data::BasicChannelRx(channel(0)),
        ),
        (
            Defined::BasicChannelTx,
            property::Data::BasicChannelTx(channel(0)),
        ),
        (Defined::LocalOn, property::Data::LocalOn(false)),
        (Defined::ExternalSync, property::Data::ExternalSync(false)),
    ] {
        store
            .declare(resource_list::Entry::standard(resource).build().unwrap())
            .unwrap();
        store.put(None, data).unwrap();
    }
    store
}

// M2-108 §2.2, §3.2, §4.2, M2-112 §2.1: Get of channel_mode::Mode answers 3, of BasicChannelRx
// and BasicChannelTx answers 1 and of ExternalSync answers false (LocalOn's false is
// M2-109 §2.2's).
/// Spec: m2-108/2.2#1, m2-108/3.2#1, m2-108/4.2#1, m2-112/2.1#1
#[test]
fn get_answers_the_simple_resources_as_the_specs_examples_do() {
    let mut link = Link::new(simple_resources_store(), 256);
    let wire = |link: &mut Link, resource| {
        let made = collected(|out| link.init.get(&get(resource), link.now, out));
        let call = link.inquiry(made);
        link.got(call).unwrap().to_json().unwrap().encode()
    };
    for (resource, body) in [
        (Defined::ChannelMode, "3"),
        (Defined::BasicChannelRx, "1"),
        (Defined::BasicChannelTx, "1"),
        (Defined::LocalOn, "false"),
        (Defined::ExternalSync, "false"),
    ] {
        assert_eq!(wire(&mut link, resource), body.as_bytes(), "{resource}");
    }
}

// M2-108 §3.3, §4.3, M2-112 §2.2: Set of BasicChannelRx and BasicChannelTx to 2 and of
// ExternalSync to true is answered 200 and changes the Resource; M2-108 §2.1: the mode
// is changed with Control Change messages, so channel_mode::Mode is no Set Resource.
/// Spec: m2-108/3.3#1, m2-108/4.3#1, m2-112/2.2#1
#[test]
fn set_changes_the_settable_simple_resources_and_not_channel_mode() {
    let mut link = Link::new(simple_resources_store(), 256);
    let channel_2 = tutti_midi1::MidiChannel::new(1).unwrap();
    for (resource, data) in [
        (
            Defined::BasicChannelRx,
            property::Data::BasicChannelRx(channel_2),
        ),
        (
            Defined::BasicChannelTx,
            property::Data::BasicChannelTx(channel_2),
        ),
        (Defined::ExternalSync, property::Data::ExternalSync(true)),
    ] {
        let set = inquiry::Set::full(target(resource), data.clone()).unwrap();
        let made = collected(|out| link.init.set(&set, link.now, out));
        let call = link.inquiry(made);
        assert_eq!(link.set_result(call), Ok(status::Code::Ok), "{resource}");
        assert_eq!(link.store.get(&target(resource)), Some(&data));
    }
    let mode = target(Defined::ChannelMode);
    let set = inquiry::Set::full(
        mode.clone(),
        property::Data::ChannelMode(channel_mode::Mode::OmniOnPoly),
    )
    .unwrap();
    // The Initiator refuses at the inquiry: the entry's `canSet` is `none`.
    assert!(matches!(
        collected(|out| link.init.set(&set, link.now, out)),
        Err(InquiryError::Refused(
            inquiry::RefusedError::CannotSet { .. }
        ))
    ));
    assert_eq!(
        link.store.get(&mode),
        Some(&property::Data::ChannelMode(
            channel_mode::Mode::OmniOffPoly
        ))
    );
}

// M2-112 §2.3: a Responder that supports ExternalSync declares it in its reply to a
// ResourceList inquiry, with the others it supports.
/// Spec: m2-112/2.3#1, m2-112/2.3#2
#[test]
fn the_resource_list_reply_declares_external_sync() {
    let mut link = Link::new(simple_resources_store(), 256);
    let made = collected(|out| link.init.get(&get(Defined::ResourceList), link.now, out));
    let call = link.inquiry(made);
    let Ok(property::Data::ResourceList(list)) = link.got(call) else {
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
            "DeviceInfo",
            "ChannelMode",
            "BasicChannelRx",
            "BasicChannelTx",
            "LocalOn",
            "ExternalSync"
        ]
    );
}

// M2-103 §14.2: a Resource that only takes data, as a firmware upload does, sets `canGet` false,
// and a Get of it is refused.
/// Spec: m2-103/14.2#1
#[test]
fn a_resource_that_sets_can_get_false_refuses_a_get() {
    let mut raw = Raw::new();
    let entry = custom_entry("X-Firmware", r#"{"title":"Firmware"}"#)
        .can_get(false)
        .can_set(CanSet::Full)
        .media_types(vec![octets()])
        .encodings(vec![Mutual::Mcoded7])
        .build()
        .unwrap();
    raw.store.declare(entry).unwrap();
    let list = resource_list_on_the_wire(&mut raw);
    let listed = list
        .as_slice()
        .iter()
        .find(|e| e.resource().as_str() == "X-Firmware")
        .unwrap();
    assert!(!listed.can_get());
    let mut get = pe_get("X-Firmware");
    get.mutual_encoding = Mutual::Mcoded7;
    assert_eq!(
        raw.status(transaction::Inquiry::Get(get)),
        status::Code::ResourceNotAllowed
    );
}

#[derive(Debug)]
struct Saved;

impl crate::responder::ReplyMessage for Saved {
    fn message(
        &mut self,
        target: &inquiry::Target,
        data: &property::Data,
    ) -> Option<header::Message> {
        assert_eq!(
            target.resource(),
            &resource::Resource::from(Defined::LocalOn)
        );
        assert_eq!(data, &property::Data::LocalOn(false));
        header::Message::new("Saved")
    }
}

/// M2-103 §13.1.1, §13.1.2: the reply to the Set of an action carries a `msg` for the user, and
/// the Initiator hands it on.
///
/// Spec: m2-103/13.1.1#3, m2-103/13.1.2#9
#[test]
fn a_set_reply_carries_its_text_to_the_initiator() {
    let mut link = Link::new(store(), 256);
    link.responder =
        crate::responder::Responder::new(Muid::new(PEER).unwrap(), responder_settings())
            .reply_message(Box::new(Saved));
    link.responder.add_peer(
        Muid::new(OURS).unwrap(),
        tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize::new(256).unwrap(),
    );
    let set = inquiry::Set::full(target(Defined::LocalOn), property::Data::LocalOn(false)).unwrap();
    let actions = collected(|out| link.init.set(&set, link.now, out));
    let call = link.inquiry(actions);
    let message = link.events.iter().find_map(|event| match event {
        initiator::Event::Set {
            inquiry, message, ..
        } if *inquiry == call => message.as_ref().map(|text| text.as_str().to_owned()),
        _ => None,
    });
    assert_eq!(message.as_deref(), Some("Saved"));
    let sent = link.wire.iter().filter(|(to_responder, _)| !to_responder);
    let headers: Vec<_> = sent
        .filter_map(|(_, message)| chunk_of(message))
        .map(|(_, chunk)| String::from_utf8_lossy(chunk.header_data()).into_owned())
        .collect();
    assert!(
        headers
            .iter()
            .any(|header| header == r#"{"status":200,"msg":"Saved"}"#),
        "{headers:?}"
    );
}

/// M2-103 §7.4: the refusal sent in place of a reply too large for the peer says why.
///
/// Spec: m2-103/7.4#2
#[test]
fn a_reply_that_does_not_fit_is_refused_with_its_reason() {
    let mut link = Link::new(store(), 256);
    link.responder.add_peer(
        Muid::new(OURS).unwrap(),
        tutti_midi_ci::discovery::ReceivableMaximumSysExMessageSize::new(128).unwrap(),
    );
    let mut long = header::Reply::new(status::Code::Ok);
    long.message = header::Message::new(&"a".repeat(500));
    let id = property_exchange::RequestId::new(9).unwrap();
    let kind = property_exchange::MessageKind {
        transaction: property_exchange::MessageKind::GET_INQUIRY.transaction,
        reply: true,
    };
    let out = collected(|out| {
        link.responder.reply(
            Muid::new(OURS).unwrap(),
            kind,
            id,
            long,
            &[],
            false,
            link.now,
            out,
        );
    });
    let [(_, chunk)] = &chunks_of(&out)[..] else {
        panic!("one chunk: {out:?}");
    };
    let header::Data::Reply(reply) = header_of(chunk) else {
        panic!("not a reply");
    };
    assert_eq!(reply.status, status::Code::PayloadTooLarge);
    assert!(reply.message.is_some());
}
