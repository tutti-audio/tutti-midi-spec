//! Keeps the data a Get returned until the `cacheTime` of its reply runs out (M2-103 §7.4.3).
//!
//! The [`Initiator`](crate::Initiator) does this for you, using the times you pass it. [`Scope`]
//! chooses how replies are timed.
//!
//! # Examples
//!
//! The two choices:
//!
//! ```
//! use tutti_midi_ci_pe::cache::Scope;
//!
//! let together = Scope::PerResource;
//! assert_ne!(together, Scope::default());
//! ```

use crate::inquiry;
use alloc::vec::Vec;
use tutti_ump::Instant;

use crate::header::{self, CacheTime};
use crate::property;

use tutti_midi_ci::timeout::has_passed;

/// What a reply gave: its Property Data and the `totalCount` of its header.
#[derive(Debug)]
pub(super) struct Cached {
    pub(super) data: property::Data,
    pub(super) total_count: Option<u32>,
}

/// One request's reply: the request is the Resource, its entry and its page.
#[derive(Debug)]
struct Kept {
    target: inquiry::Target,
    page: Option<header::Page>,
    cached: Cached,
    life: Option<Instant>,
}

/// How the Initiator counts the time it may reuse a reply (M2-103 §7.4.3).
///
/// Set it with [`Initiator::cache_scope`](crate::Initiator::cache_scope).
///
/// # Examples
///
/// Each request is timed on its own unless you choose otherwise:
///
/// ```
/// use tutti_midi_ci_pe::cache::Scope;
///
/// assert_eq!(Scope::default(), Scope::PerRequest);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Scope {
    /// Each request, and each page of a long list, expires by its own `cacheTime`.
    ///
    /// This is what the spec recommends.
    #[default]
    PerRequest,
    /// All replies for one Resource entry are kept and expire together.
    ///
    /// They expire at the earliest of their `cacheTime`s. A later reply with a shorter time brings
    /// that forward, and none pushes it back. A reply arriving after that time finds the earlier ones
    /// dropped.
    PerResource,
}

impl Kept {
    fn matches(&self, target: &inquiry::Target, page: Option<header::Page>) -> bool {
        self.target == *target && self.page == page
    }
}

/// The replies kept, one per request, each expiring on its own.
#[derive(Debug, Default)]
pub(super) struct GetCache {
    kept: Vec<Kept>,
    scope: Scope,
    /// How many times kept data was dropped for a change.
    drops: u64,
}

impl GetCache {
    /// The number of drops so far: a Get that starts at one count and ends at
    /// another was overtaken by a change and its reply is not kept.
    pub(super) fn drops(&self) -> u64 {
        self.drops
    }

    /// Keeps the replies by `scope` from now on, and drops what is kept.
    pub(super) fn set_scope(&mut self, scope: Scope) {
        self.scope = scope;
        self.clear();
    }

    /// Drops what has expired at `now`.
    pub(super) fn prune(&mut self, now: Instant) {
        self.kept.retain(|h| !has_passed(h.life, now));
    }

    /// The data of the request, while its `cacheTime` has not elapsed at `now`.
    pub(super) fn fresh(
        &self,
        target: &inquiry::Target,
        page: Option<header::Page>,
        now: Instant,
    ) -> Option<&Cached> {
        self.kept
            .iter()
            .find(|h| h.matches(target, page) && !has_passed(h.life, now))
            .map(|h| &h.cached)
    }

    /// Holds the reply to the request for its `time` from `now`, in place of the
    /// one kept for the same request. A `time` of 0 holds nothing, and so does a
    /// request that began at a count of [`drops`](Self::drops) other than now's.
    pub(super) fn keep(
        &mut self,
        target: &inquiry::Target,
        page: Option<header::Page>,
        cached: Cached,
        time: CacheTime,
        began_at: u64,
        now: Instant,
    ) {
        let keeping = time.as_secs() > 0 && began_at == self.drops;
        let life = keeping.then(|| {
            let own = now.checked_add(time.into());
            if self.scope == Scope::PerResource {
                // The entry's time kept, this request's own reply included, as the
                // retain below has not yet dropped it: the reply may not outlive it.
                self.kept
                    .iter()
                    .filter(|h| h.target == *target && !has_passed(h.life, now))
                    .filter_map(|h| h.life)
                    .chain(own)
                    .min()
            } else {
                own
            }
        });
        self.kept.retain_mut(|h| {
            if has_passed(h.life, now) || h.matches(target, page) {
                return false;
            }
            if let Some(life) = life
                && self.scope == Scope::PerResource
                && h.target == *target
            {
                h.life = life;
            }
            true
        });
        if let Some(life) = life {
            self.kept.push(Kept {
                target: target.clone(),
                page,
                cached,
                life,
            });
        }
    }

    /// Drops every page of the Resource entry: its data changed.
    pub(super) fn forget(&mut self, target: &inquiry::Target) {
        self.kept.retain(|h| h.target != *target);
        self.drops += 1;
    }

    /// Drops everything kept.
    pub(super) fn clear(&mut self) {
        self.kept.clear();
        self.drops += 1;
    }
}

#[cfg(test)]
mod tests;
