//! Tests of the client pagination.

use crate::header;
use crate::initiator::Error;
use crate::initiator::Event;
use crate::initiator::InquiryError;
use crate::initiator::PaginationError;
use crate::resource::Defined;
use crate::status;
use crate::testing::*;
use crate::transaction::TransactionError;
use crate::*;
use std::num::NonZeroU32;
use tutti_midi_testing::collected;

// M2-103 §8.6.2: a reply to a paginated Get shall have `totalCount`.
/// Spec: m2-103/8.6.2#4
#[test]
fn a_page_without_a_total_count_fails_the_walk() {
    let mut script = Script::new(&paginating_list());
    let get = inquiry::Get::new(entry_target(Defined::ProgramList, "g"));
    let (inquiry, actions) = collected(|out| {
        script
            .init
            .get_list(&get, NonZeroU32::new(3).unwrap(), script.now, out)
    })
    .unwrap();
    script.take(actions);
    let id = script.last_request_id();
    script.reply(id, status::Code::Ok, None, &program_page(0, 3));
    assert!(matches!(
        script.events.as_slice(),
        [Event::Get { inquiry: c, result: Err(Error::Pagination(PaginationError::NoTotalCount)), .. }]
            if *c == inquiry
    ));
}

// A page with no entry before `totalCount` are in is a list that does not end: the
// walk fails and does not ask again.
#[test]
fn an_empty_page_before_the_end_fails_the_walk() {
    let mut script = Script::new(&paginating_list());
    let get = inquiry::Get::new(entry_target(Defined::ProgramList, "g"));
    let (_, actions) = collected(|out| {
        script
            .init
            .get_list(&get, NonZeroU32::new(3).unwrap(), script.now, out)
    })
    .unwrap();
    script.take(actions);
    let id = script.last_request_id();
    script.reply(id, status::Code::Ok, Some(9), &program_page(0, 3));
    let next = script.last_request_id();
    script.events.clear();
    script.reply(next, status::Code::Ok, Some(9), &program_page(0, 0));
    assert!(matches!(
        script.events.as_slice(),
        [Event::Get {
            result: Err(Error::Pagination(PaginationError::EmptyPage {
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
    let get = inquiry::Get::new(entry_target(Defined::ProgramList, "g"));
    let (_, actions) = collected(|out| {
        script
            .init
            .get_list(&get, NonZeroU32::new(3).unwrap(), script.now, out)
    })
    .unwrap();
    script.take(actions);
    let id = script.last_request_id();
    script.reply(
        id,
        status::Code::ResourceNotFound,
        None,
        &header::Json::Null,
    );
    let [
        Event::Get {
            result: Err(Error::Peer(result)),
            ..
        },
    ] = script.events.as_slice()
    else {
        panic!("{:?}", script.events);
    };
    assert!(
        matches!(**result, TransactionError::Failed(ref r) if r.status() == status::Code::ResourceNotFound)
    );
}

// M2-103 §8.6.2: the walk asks for offset 0, then for the entries after those it
// has, and ends with `totalCount` of them, in order.
/// Spec: m2-103/8.6.2#5, m2-103/8.6.2#6, m2-107/2.2#1, m2-107/2.2#2
#[test]
fn the_walk_gathers_the_pages_of_a_list() {
    let mut link = Link::new(store(), 256);
    let get = inquiry::Get::new(entry_target(Defined::ProgramList, "general"));
    let made = collected(|out| {
        link.init
            .get_list(&get, NonZeroU32::new(3).unwrap(), link.now, out)
    });
    let inquiry = link.inquiry(made);
    let Ok(property::Data::ProgramList(list)) = link.got(inquiry) else {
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
            &get(Defined::ChannelList),
            NonZeroU32::new(1).unwrap(),
            link.now,
            out,
        )
    });
    let inquiry = link.inquiry(made);
    let Ok(property::Data::ChannelList(list)) = link.got(inquiry) else {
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
            &get(Defined::LocalOn),
            NonZeroU32::new(1).unwrap(),
            link.now,
            out
        )),
        Err(InquiryError::Refused(inquiry::RefusedError::NotPaginable(
            _
        )))
    ));
}
