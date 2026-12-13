//! Tests of the server pagination.

use crate::testing::*;
use crate::*;
use std::num::NonZeroU32;
use tutti_midi_ci::PeCall;
use tutti_midi_ci::PeHeader;
use tutti_midi_ci::PeJson;
use tutti_midi_ci::PeMessageKind;
use tutti_midi_ci::PeOutcome;
use tutti_midi_ci::PePage;
use tutti_midi_ci::PeStatus;
use tutti_midi_ci::ResourceId;
use tutti_midi_ci::ResourceName;
use tutti_midi_test_support::collected;

// M2-103 §8.6.2 Tables 19 to 22: a page is `limit` entries from `offset`, and the reply
// gives the `totalCount` of the list.
/// Spec: m2-103/8.6.2#4, m2-107/2.1.3#1
#[test]
fn a_page_is_a_slice_of_the_list_with_its_total_count() {
    let mut raw = Raw::new();
    let mut get = pe_get("ProgramList");
    get.res_id = ResourceId::new("general");
    get.page = Some(PePage {
        offset: 5,
        limit: NonZeroU32::new(5).unwrap(),
    });
    let PeOutcome::Success(response) = raw.outcome(PeCall::Get(get)) else {
        panic!("not a success");
    };
    assert_eq!(response.header.total_count, Some(7));
    let page = PeJson::try_from(response.body.as_slice()).unwrap();
    assert_eq!(page.as_array().unwrap().len(), 2);
    // Past the end is an empty page, with the same total.
    let mut past = pe_get("ProgramList");
    past.res_id = ResourceId::new("general");
    past.page = Some(PePage {
        offset: 50,
        limit: NonZeroU32::new(5).unwrap(),
    });
    let PeOutcome::Success(response) = raw.outcome(PeCall::Get(past)) else {
        panic!("not a success");
    };
    assert_eq!(response.header.total_count, Some(7));
    assert_eq!(
        PeJson::try_from(response.body.as_slice()).unwrap(),
        PeJson::Array(vec![])
    );
}

// M2-103 §8.6.2: the walk asks for offset 0, then for the entries after those it
// has, and ends with `totalCount` of them, in order.
/// Spec: m2-103/8.6.2#5, m2-103/8.6.2#6
#[test]
fn the_walk_gathers_the_pages_of_a_list() {
    let mut link = Link::new(store(), 256);
    let get = ResourceGet::new(entry_target(StandardResource::ProgramList, "general"));
    let made = collected(|out| {
        link.init
            .get_list(&get, NonZeroU32::new(3).unwrap(), link.now, out)
    });
    let call = link.call(made);
    let Ok(PeData::ProgramList(list)) = link.got(call) else {
        panic!("{:?}", link.events);
    };
    let titles: Vec<&str> = list.as_slice().iter().map(|p| p.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Program 0",
            "Program 1",
            "Program 2",
            "Program 3",
            "Program 4",
            "Program 5",
            "Program 6"
        ]
    );
    let pages: Vec<(u32, u32)> = link
        .get_requests()
        .iter()
        .filter(|r| r.resource.as_str() == "ProgramList")
        .map(|r| {
            let page = r.page.unwrap();
            (page.offset, page.limit.get())
        })
        .collect();
    assert_eq!(pages, [(0, 3), (3, 3), (6, 3)]);
}

// M2-103 §8.6.2: "If offset and limit are not used, the Property Data shall contain
// the whole list": a list whose entry does not paginate is got in one Get.
/// Spec: m2-103/8.6.2#7, m2-105/4.2#1, m2-105/4.3#1
#[test]
fn a_list_that_does_not_paginate_is_got_whole() {
    let mut link = Link::new(store(), 256);
    let made = collected(|out| {
        link.init.get_list(
            &get(StandardResource::ChannelList),
            NonZeroU32::new(1).unwrap(),
            link.now,
            out,
        )
    });
    let call = link.call(made);
    let Ok(PeData::ChannelList(list)) = link.got(call) else {
        panic!("{:?}", link.events);
    };
    assert_eq!(list.as_slice().len(), 2);
    let requests = link.get_requests();
    let channel_gets = requests
        .iter()
        .filter(|r| r.resource.as_str() == "ChannelList")
        .count();
    assert_eq!(channel_gets, 1);
    assert!(requests.iter().all(|r| r.page.is_none()));
    // A Resource that is no list is not walked.
    assert!(matches!(
        collected(|out| link.init.get_list(
            &get(StandardResource::LocalOn),
            NonZeroU32::new(1).unwrap(),
            link.now,
            out
        )),
        Err(CallError::Refused(RequestRefusedError::NotPaginable(_)))
    ));
}

// M2-103 §8.6.2: a Resource paginates when its ResourceList entry says canPaginate,
// and a page of any other is refused.
/// Spec: m2-103/8.6.2#1
#[test]
fn a_page_is_answered_exactly_where_the_resource_list_says_canpaginate() {
    let mut raw = Raw::new();
    let list = resource_list_on_the_wire(&mut raw);
    let mut paginating = Vec::new();
    for entry in list.as_slice() {
        let mut paged = pe_get_of(entry, entry_id_of(entry.resource()));
        paged.page = Some(PePage {
            offset: 0,
            limit: NonZeroU32::new(2).unwrap(),
        });
        let want = if entry.can_paginate() {
            paginating.push(entry.resource().as_str());
            PeStatus::Ok
        } else {
            PeStatus::BadRequest
        };
        assert_eq!(raw.status(PeCall::Get(paged)), want, "{}", entry.resource());
    }
    assert_eq!(paginating, ["ProgramList"]);
}

/// The status of the one reply a Responder gave to an inquiry.
fn reply_status(actions: &[ResponderAction]) -> PeStatus {
    let chunks = chunks_of(actions);
    let [(_, chunk)] = chunks.as_slice() else {
        panic!("not one reply: {actions:?}");
    };
    let Ok(PeHeader::Reply(reply)) = PeHeader::try_from(chunk.header()) else {
        panic!("not a reply header");
    };
    reply.status
}

// M2-103 §8.6.2 gives `offset` and `limit` to the Get of a List Resource. A Set
// that carries them is refused whether or not the entry paginates, and nothing is
// set.
#[test]
fn a_set_with_a_page_is_refused_whether_or_not_the_entry_paginates() {
    let mut store = store();
    let held = |name: &str| PeData::decode(custom(name), &json("[1,2]")).unwrap();
    for (name, paginates) in [("X-PagedList", true), ("X-PlainList", false)] {
        let entry = custom_entry(name, r#"{"title":"List","type":"array"}"#)
            .can_set(CanSet::Full)
            .can_paginate(paginates)
            .build()
            .unwrap();
        store.declare(entry);
        store.put(None, held(name)).unwrap();
    }
    let mut link = Link::new(store, 256);
    for (id, name) in [(1, "X-PagedList"), (2, "X-PlainList")] {
        let mut request = tutti_midi_ci::PeRequest::new(ResourceName::new(name).unwrap());
        request.page = Some(PePage {
            offset: 0,
            limit: NonZeroU32::new(1).unwrap(),
        });
        let actions = inquire(
            &mut link,
            PeMessageKind::SET_INQUIRY,
            id,
            PeHeader::Request(request),
            b"[3]",
        );
        assert_eq!(reply_status(&actions), PeStatus::BadRequest, "{name}");
        assert_eq!(
            link.store
                .get(&crate::testing::target(custom(name)))
                .cloned(),
            Some(held(name)),
            "{name} was set"
        );
    }
}
