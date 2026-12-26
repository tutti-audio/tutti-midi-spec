//! The group names a device answers to (RP-013 p.39).

use tutti_universal_sysex::machine_control::{Command, Group, Sequence};
use tutti_universal_sysex::{DeviceId, Recipient};

/// The groups a device is in: a place for each ID.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Groups([bool; 128]);

impl Default for Groups {
    fn default() -> Self {
        Self([false; 128])
    }
}

impl Groups {
    pub(crate) fn contains(self, group: DeviceId) -> bool {
        self.0[usize::from(group.get())]
    }

    /// What `command` makes of the groups of the device `id`, or `None` if it would join a group
    /// past `capacity`. Any command but GROUP and MMC RESET changes nothing.
    pub(crate) fn after(self, command: &Command, id: DeviceId, capacity: usize) -> Option<Self> {
        let listed = |devices: &Sequence<Recipient>| {
            devices
                .iter()
                .any(|to| to == Recipient::AllCall || to == Recipient::Device(id))
        };
        let mut groups = self;
        match command {
            Command::MmcReset => groups = Self::default(),
            Command::Group(Group::Assign { group, devices }) if listed(devices) => {
                if !groups.contains(*group)
                    && groups.0.iter().filter(|&&joined| joined).count() >= capacity
                {
                    return None;
                }
                groups.0[usize::from(group.get())] = true;
            }
            Command::Group(Group::Disassign { group, devices }) if listed(devices) => match group {
                Recipient::AllCall => groups = Self::default(),
                Recipient::Device(group) => groups.0[usize::from(group.get())] = false,
            },
            _ => {}
        }
        Some(groups)
    }
}
