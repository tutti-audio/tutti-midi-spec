//! The walk of a paginated list.

mod media;

mod pagination;
mod requests;
mod subscription;

use std::num::NonZeroU32;

use crate::encoding::Mutual;

use crate::header;

use super::{InquiryId, MAX_LIST_ENTRIES, PaginationError, ResourceError, Stepped, Walk};
use crate::{ResourceTarget, StandardResource};

fn walk() -> Walk {
    let size = NonZeroU32::new(8).unwrap();
    Walk {
        inquiry: InquiryId(0),
        target: ResourceTarget::try_from(StandardResource::ChannelList).unwrap(),
        encoding: Mutual::Ascii,
        size,
        pages: Vec::new(),
        have: 0,
        requested: header::Page {
            offset: 0,
            limit: size,
        },
        drops: 0,
    }
}

// A list past MAX_LIST_ENTRIES is not read to its end: the walk fails with
// `TooLong` the page that takes it past the cap, and not the page before.
#[test]
fn a_list_past_the_cap_ends_the_walk_with_too_long() {
    let page = |len: usize| header::Json::Array(vec![header::Json::Null; len]);
    let total = u32::try_from(MAX_LIST_ENTRIES + 2).unwrap();
    let mut walk = walk();
    assert!(matches!(
        walk.step(Ok((page(MAX_LIST_ENTRIES), total))),
        Stepped::More
    ));
    assert!(matches!(
        walk.step(Ok((page(1), total))),
        Stepped::Ended(Err(ResourceError::Pagination(PaginationError::TooLong)))
    ));
}
