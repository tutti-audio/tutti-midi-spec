//! The Request IDs one device has in use toward one peer (M2-103 §5.3).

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

/// Tracks which of the 128 Property Exchange Request IDs are in use with one peer.
///
/// See M2-103 §5.3 (Request ID).
#[derive(Clone, Debug, Default)]
pub struct RequestIds {
    used: Set<RequestId>,
    next: u8,
}

impl RequestIds {
    const COUNT: u8 = 128;

    /// Returns an unused Request ID and marks it in use, or `None` if `limit` IDs are
    /// already in use (no free ID is allowed). It tries the IDs in order, starting after the
    /// one it gave last.
    pub fn allocate(&mut self, limit: SimultaneousRequests) -> Option<RequestId> {
        if self.used.len() >= usize::from(limit.get()) {
            return None;
        }
        (0..Self::COUNT)
            .filter_map(|step| RequestId::new((self.next + step) % Self::COUNT))
            .find(|id| !self.used.contains(*id))
            .inspect(|id| {
                self.used.insert(*id);
                self.next = (id.get() + 1) % Self::COUNT;
            })
    }

    /// Gives `id` back, so it can be allocated again.
    pub fn release(&mut self, id: RequestId) {
        self.used.remove(id);
    }
}
