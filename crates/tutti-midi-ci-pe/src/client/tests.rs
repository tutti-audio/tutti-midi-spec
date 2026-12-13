//! The walk of a paginated list.

mod media;

mod pagination;
mod requests;
mod subscription;

use std::num::NonZeroU32;

use crate::encoding::PeEncoding;

use crate::header::{PeJson, PePage};

use super::{CallId, MAX_LIST_ENTRIES, PaginationError, ResourceError, Stepped, Walk};
use crate::{ResourceTarget, StandardResource};

fn walk() -> Walk {
    let size = NonZeroU32::new(8).unwrap();
    Walk {
        call: CallId(0),
        target: ResourceTarget::try_from(StandardResource::ChannelList).unwrap(),
        encoding: PeEncoding::Ascii,
        size,
        pages: Vec::new(),
        have: 0,
        asked: PePage {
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
    let page = |len: usize| PeJson::Array(vec![PeJson::Null; len]);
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
