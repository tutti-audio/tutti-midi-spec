//! What a device listening for Machine Control commands keeps: [`CommandReceiver`].

use tutti_units::Losses;

use super::groups::Groups;
use super::{Command, CommandError, CommandString, Commands, Group, Locate, Reassembler, Sequence};
use crate::device_id::{DeviceId, Recipient};
use crate::universal::{Addressed, Read, RealTime, Universal};

/// The part of a Machine Control device that says which commands are meant for it.
///
/// It keeps the groups the device is in, joins command strings sent in segments, and takes in
/// GROUP. The application carries out the commands. It reads no clock, and after
/// [`new`](Self::new) nothing it does allocates.
///
/// Specification: RP-013 pp.3, 39 and 40.
///
/// # Examples
///
/// ```
/// use tutti_ump::sysex7;
/// use tutti_universal_sysex::machine_control::{Command, CommandReceiver};
/// use tutti_universal_sysex::{DeviceId, read};
///
/// let mut receiver = CommandReceiver::new(DeviceId::new(5).unwrap());
/// let play = read(sysex7::Message::try_from(&[0xF0, 0x7F, 0x05, 0x06, 0x02, 0xF7][..])?);
/// let commands: Vec<_> = receiver.receive(&play).collect();
/// assert_eq!(commands, [Ok(Command::Play)]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct CommandReceiver {
    id: DeviceId,
    /// The group numbers the device is in, a bit each.
    groups: Groups,
    segments: Reassembler<Command>,
    discarded_segments: Losses,
    blank_locates: u64,
}

impl CommandReceiver {
    /// Creates a device with the ID `id`, in no group.
    ///
    /// See [`CommandReceiver`] for an example.
    #[must_use]
    pub fn new(id: DeviceId) -> Self {
        Self {
            id,
            groups: Groups::default(),
            segments: Reassembler::new(),
            discarded_segments: Losses::default(),
            blank_locates: 0,
        }
    }

    /// Returns the device's ID.
    #[must_use]
    pub const fn id(&self) -> DeviceId {
        self.id
    }

    /// Returns whether a message to `recipient` is for this device: to all devices, to its ID, or
    /// to a group it is in.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::CommandReceiver;
    /// use tutti_universal_sysex::{DeviceId, Recipient};
    ///
    /// let receiver = CommandReceiver::new(DeviceId::new(5).unwrap());
    /// assert!(receiver.is_addressed(Recipient::AllCall));
    /// assert!(!receiver.is_addressed(Recipient::Device(DeviceId::new(6).unwrap())));
    /// ```
    #[must_use]
    pub fn is_addressed(&self, recipient: Recipient) -> bool {
        match recipient {
            Recipient::AllCall => true,
            Recipient::Device(to) => to == self.id || self.groups.contains(to),
        }
    }

    /// Takes a received message and returns the commands to carry out now, in order.
    ///
    /// A message that is not a Machine Control command message for this device gives none. A
    /// segment gives none until the string is whole. GROUP is taken in by the device and not
    /// returned; MMC RESET leaves every group and is returned. A LOCATE to a blank time code names
    /// no place and is left out. A command in error is returned as its error.
    ///
    /// See [`CommandReceiver`] for an example.
    pub fn receive<'a>(&'a mut self, message: &'a Read) -> ReceivedCommands<'a> {
        let commands = match message {
            Read::Universal(Addressed {
                device_id,
                message: Universal::RealTime(RealTime::MachineControl(commands)),
            }) if self.is_addressed(*device_id) => Some(commands.commands()),
            Read::MachineControlErrors {
                device_id,
                commands,
            } if self.is_addressed(*device_id) => Some(CommandString::iter(commands)),
            _ => None,
        };
        let Self {
            id,
            groups,
            segments,
            discarded_segments,
            blank_locates,
        } = self;
        let whole = commands.and_then(|commands| match segments.push_message(commands) {
            Ok(whole) => whole,
            Err(_) => {
                *discarded_segments += Losses::lost(1);
                None
            }
        });
        for command in whole.clone().into_iter().flatten() {
            match command {
                Ok(Command::Group(group)) => apply_group(*id, groups, group),
                Ok(Command::MmcReset) => *groups = Groups::default(),
                Ok(Command::Locate(Locate::Target(target))) if target.label.is_blank() => {
                    *blank_locates = blank_locates.saturating_add(1);
                }
                _ => {}
            }
        }
        ReceivedCommands(whole)
    }

    /// Returns how many LOCATEs named a blank time, one never written, and so were not given.
    /// The count saturates.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::machine_control::CommandReceiver;
    ///
    /// assert_eq!(CommandReceiver::new(DeviceId::new(1).unwrap()).blank_locates(), 0);
    /// ```
    #[must_use]
    pub const fn blank_locates(&self) -> u64 {
        self.blank_locates
    }

    /// Returns the segments that did not fit a string, as lost events.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::machine_control::CommandReceiver;
    ///
    /// assert_eq!(CommandReceiver::new(DeviceId::new(1).unwrap()).discarded_segments().total(), 0);
    /// ```
    #[must_use]
    pub const fn discarded_segments(&self) -> Losses {
        self.discarded_segments
    }
}

/// The commands of one message for a [`CommandReceiver`], from [`CommandReceiver::receive`].
#[derive(Clone, Debug)]
pub struct ReceivedCommands<'a>(Option<Commands<'a>>);

impl Iterator for ReceivedCommands<'_> {
    type Item = Result<Command, CommandError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.as_mut()?.find(|command| match command {
            Ok(Command::Group(_)) => false,
            Ok(Command::Locate(Locate::Target(target))) => !target.label.is_blank(),
            _ => true,
        })
    }
}

fn apply_group(id: DeviceId, groups: &mut Groups, group: Group) {
    let listed = |devices: &Sequence<Recipient>| {
        devices
            .iter()
            .any(|to| to == Recipient::AllCall || to == Recipient::Device(id))
    };
    match group {
        Group::Assign { group, devices } if listed(&devices) => groups.insert(group),
        Group::Disassign { group, devices } if listed(&devices) => match group {
            Recipient::AllCall => *groups = Groups::default(),
            Recipient::Device(group) => groups.remove(group),
        },
        _ => {}
    }
}
