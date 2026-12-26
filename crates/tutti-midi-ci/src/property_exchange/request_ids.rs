//! The Request IDs one device has in use with another (M2-103 §5.3).

use tutti_midi_set::{Set, Slot};

use super::capabilities::SimultaneousRequests;
use super::chunk::RequestId;

impl Slot for RequestId {
    type Bits = u128;

    const SLOTS: u128 = u128::MAX;

    fn position(self) -> u8 {
        self.get()
    }

    fn from_position(slot: u8) -> Option<Self> {
        Self::new(slot)
    }
}

/// Keeps track of which of the 128 Request IDs are in use with one other device (M2-103 §5.3).
///
/// # Examples
///
/// With room for two requests at once, a third is refused:
///
/// ```
/// use tutti_midi_ci::property_exchange::{RequestIds, SimultaneousRequests};
///
/// let mut ids = RequestIds::default();
/// let two = SimultaneousRequests::new(2).unwrap();
/// let first = ids.allocate(two).unwrap();
/// let second = ids.allocate(two).unwrap();
/// assert_ne!(first, second);
/// assert_eq!(ids.allocate(two), None);
///
/// ids.release(first);
/// assert!(ids.allocate(two).is_some());
/// ```
#[derive(Clone, Debug, Default)]
pub struct RequestIds {
    used: Set<RequestId>,
    next: u8,
}

impl RequestIds {
    /// Returns a free Request ID and marks it used, or `None` if `limit` are in use already.
    ///
    /// IDs are tried in order, after the last one given.
    ///
    /// See the [`RequestIds`] example.
    pub fn allocate(&mut self, limit: SimultaneousRequests) -> Option<RequestId> {
        if self.used.len() >= usize::from(limit.get()) {
            return None;
        }
        (0..RequestId::COUNT)
            .filter_map(|step| RequestId::new((self.next + step) % RequestId::COUNT))
            .find(|id| !self.used.contains(*id))
            .inspect(|id| {
                self.used.insert(*id);
                self.next = (id.get() + 1) % RequestId::COUNT;
            })
    }

    /// Frees `id` so it can be given out again.
    ///
    /// See the [`RequestIds`] example.
    pub fn release(&mut self, id: RequestId) {
        self.used.remove(id);
    }
}
