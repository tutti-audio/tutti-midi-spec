//! Keeps the Property Data a Get returned until the `cacheTime` of its reply runs out
//! (M2-103 §7.4.3). Methods that depend on time take the current time as an argument.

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

/// Whether the `cacheTime`s of a Resource's requests are kept apart or as one
/// (M2-103 §7.4.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Scope {
    /// Each request, each page of a paginated Get, expires by its own
    /// `cacheTime`: the spec's recommendation.
    #[default]
    PerRequest,
    /// The data of a Resource entry is kept together. The whole saved entry expires when the
    /// earliest `cacheTime` among its replies runs out, and a reply that arrives later never
    /// makes it last longer; a reply with a shorter `cacheTime` shortens it (M2-103 §7.4.3). A
    /// reply that arrives after the time ended finds all the saved data dropped.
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
