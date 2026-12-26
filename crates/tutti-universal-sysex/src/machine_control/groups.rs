use crate::device_id::DeviceId;

/// The groups a device is in, by their device IDs: bit `n` is group `n`, and an ID is at most
/// `7E`.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Groups(u128);

impl Groups {
    pub(super) fn contains(self, group: DeviceId) -> bool {
        self.0 & bit(group) != 0
    }

    pub(super) fn insert(&mut self, group: DeviceId) {
        self.0 |= bit(group);
    }

    pub(super) fn remove(&mut self, group: DeviceId) {
        self.0 &= !bit(group);
    }
}

fn bit(id: DeviceId) -> u128 {
    1 << id.get()
}
