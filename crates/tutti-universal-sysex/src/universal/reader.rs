//! [`Reader`]: picks out, from a stream of packets, the Universal messages for one device.

use alloc::boxed::Box;
use alloc::vec;
use tutti_ump::sysex7;

use tutti_ump::assembler::Step;
use tutti_ump::{Group, Ump};
use tutti_units::Losses;

use super::{Addressed, BadChecksum, MAX_PAYLOAD, Read, read};
use crate::device_id::{DeviceId, Recipient};
use crate::machine_control::CommandString;

/// The longest message the reader takes in, `F0` and `F7` included: a Single
/// Note Tuning Change of 127 changes with a bank is 517 bytes, a Key-Based
/// Tuning Dump 409.
const MAX_MESSAGE: usize = 528;

// The longest message the crate writes, `F0` and `F7` around it, fits the reader's room.
const _: () = assert!(MAX_PAYLOAD + 2 <= MAX_MESSAGE);

/// What [`Reader::push`] returns for one message meant for its device.
///
/// Specification: M1 p.34, and RP-013 pp.6 and 52 to 53 for the commands in error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[expect(
    clippy::large_enum_variant,
    reason = "returned on the audio thread, where boxing would allocate"
)]
pub enum Received {
    /// A message that was read.
    Message(Addressed),
    /// A Machine Control Command message with a command in error. Carry out the commands that
    /// were read, as RP-013 p.6 says, and answer the errors.
    CommandErrors {
        /// Where the message was going.
        device_id: Recipient,
        /// The commands and errors.
        commands: CommandString,
    },
}

/// Collects the Universal messages for one device from a stream of UMP packets.
///
/// A reader [for any device](Self::for_any_device), such as a monitor or a follower of a source,
/// returns the messages for every Device ID instead.
///
/// A SysEx message travels over MIDI 2.0 in several packets. Feed every packet of one group to
/// [`push`](Self::push). It puts the packets back together, and returns the message when the last
/// one arrives, if it is for this device or for all devices.
///
/// [`losses`](Self::losses) counts the messages it could not return, and [`reset`](Self::reset)
/// throws away a half-received one.
///
/// It allocates its buffer once, in [`new`](Self::new), and nothing afterwards. A message longer
/// than the buffer is dropped whole and counted, as `tutti_ump::sysex7::Assembler` does.
///
/// # Examples
///
/// A Master Volume message for everyone, in one packet:
///
/// ```
/// use tutti_ump::{Group, sysex7};
/// use tutti_universal_sysex::DeviceId;
/// use tutti_universal_sysex::universal::Reader;
///
/// let group = Group::new(0).unwrap();
/// let mut reader = Reader::new(group, DeviceId::new(0x10).unwrap());
/// let bytes = [0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F, 0xF7];
/// let message = sysex7::Message::try_from(&bytes[..]).unwrap();
/// let mut received = 0;
/// for packet in message.packets(group) {
///     received += usize::from(reader.push(packet).is_some());
/// }
/// assert_eq!(received, 1);
/// ```
///
/// A message for another device is skipped, and is not a loss:
///
/// ```
/// # use tutti_ump::{Group, sysex7};
/// # use tutti_universal_sysex::DeviceId;
/// # use tutti_universal_sysex::universal::Reader;
/// # use tutti_units::Losses;
/// # let group = Group::new(0).unwrap();
/// # let mut reader = Reader::new(group, DeviceId::new(0x10).unwrap());
/// let bytes = [0xF0, 0x7F, 0x05, 0x04, 0x01, 0x7F, 0x7F, 0xF7]; // for device 5
/// let message = sysex7::Message::try_from(&bytes[..]).unwrap();
/// assert!(message.packets(group).all(|packet| reader.push(packet).is_none()));
/// assert_eq!(reader.losses(), Losses::ZERO);
/// ```
///
/// Specification: M1 p.34 (Universal System Exclusive) and p.40 (device ID); reading over UMP
/// packets is this crate's design.
#[derive(Debug)]
pub struct Reader {
    group: Group,
    /// `None` accepts every Device ID.
    device: Option<DeviceId>,
    assembler: sysex7::Assembler<Box<[u8]>>,
    undelivered: Losses,
}

impl Reader {
    /// Creates a reader of the messages of `group` for the device `device`.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn new(group: Group, device: DeviceId) -> Self {
        Self::with(group, Some(device))
    }

    /// Creates a reader of the messages of `group` for every Device ID, for one that listens
    /// and is not itself addressed, such as a monitor or a follower of a source.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::{Group, sysex7};
    /// use tutti_universal_sysex::universal::Reader;
    ///
    /// let group = Group::new(0).unwrap();
    /// let mut reader = Reader::for_any_device(group);
    /// let bytes = [0xF0, 0x7F, 0x05, 0x04, 0x01, 0x7F, 0x7F, 0xF7]; // for device 5
    /// let message = sysex7::Message::try_from(&bytes[..]).unwrap();
    /// assert!(message.packets(group).any(|packet| reader.push(packet).is_some()));
    /// assert_eq!(reader.device(), None);
    /// ```
    #[must_use]
    pub fn for_any_device(group: Group) -> Self {
        Self::with(group, None)
    }

    fn with(group: Group, device: Option<DeviceId>) -> Self {
        Self {
            group,
            device,
            assembler: sysex7::Assembler::with_single_message(
                vec![0; MAX_MESSAGE].into_boxed_slice(),
            ),
            undelivered: Losses::ZERO,
        }
    }

    /// Returns the group whose packets this reader takes.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::universal::Reader;
    ///
    /// let group = Group::new(3).unwrap();
    /// assert_eq!(Reader::new(group, DeviceId::DEFAULT).group(), group);
    /// ```
    #[must_use]
    pub fn group(&self) -> Group {
        self.group
    }

    /// Returns the device ID this reader accepts, besides the all-call, or `None` for one that
    /// accepts every ID.
    #[must_use]
    pub fn device(&self) -> Option<DeviceId> {
        self.device
    }

    /// Takes one UMP packet, and returns a message if this packet completed one for this device.
    ///
    /// A packet of another group is skipped. Every packet of this group is taken, because a message
    /// of the group that is not a continuation ends an open SysEx message (M2-104 section 7.7.1).
    ///
    /// You get a [`Received::Message`], or a [`Received::CommandErrors`] for a Machine Control
    /// command message with an error. It never returns a Machine Control Response. A message it
    /// cannot deliver is counted in [`losses`](Self::losses). See
    /// [the type's example](Self#examples).
    pub fn push(&mut self, ump: Ump) -> Option<Received> {
        if ump.group().is_some_and(|g| g != self.group) {
            return None;
        }
        let Step::Complete(message) = self.assembler.push(ump) else {
            return None;
        };
        let (device_id, received) = match read(message) {
            Read::Universal(addressed) => (addressed.device_id, Received::Message(addressed)),
            Read::MachineControlErrors {
                device_id,
                commands,
            } => (
                device_id,
                Received::CommandErrors {
                    device_id,
                    commands,
                },
            ),
            Read::BadChecksum(BadChecksum { device_id, .. })
            | Read::BadShowControlChecksum {
                bad: BadChecksum { device_id, .. },
                ..
            }
            | Read::Malformed { device_id, .. } => {
                self.lose_if_for_us(device_id);
                return None;
            }
            // A header that names no one is counted, as the message may be ours.
            Read::HeaderTruncated => {
                self.undelivered += Losses::lost(1);
                return None;
            }
            // A response comes from a device and is no one's to receive; a manufacturer's
            // message is not Universal, and a sub-ID not recognised is ignored. None is a
            // message of this reader's to deliver.
            Read::MachineControlResponse { .. } | Read::Unrecognized | Read::Manufacturer => {
                return None;
            }
        };
        self.is_for_us(device_id).then_some(received)
    }

    /// Counts one loss when `recipient` names this reader's device.
    fn lose_if_for_us(&mut self, recipient: Recipient) {
        if self.is_for_us(recipient) {
            self.undelivered += Losses::lost(1);
        }
    }

    /// Whether a header names this reader's device or all.
    fn is_for_us(&self, recipient: Recipient) -> bool {
        match recipient {
            Recipient::AllCall => true,
            Recipient::Device(device) => self.device.is_none_or(|own| own == device),
        }
    }

    /// Returns how many messages for this device could not be returned. For a reader
    /// [for any device](Self::for_any_device), every recipient is its own.
    ///
    /// # What is counted
    ///
    /// - A message dropped whole while being put together: too long, cut off by another message of
    ///   the group, or half received at a [`reset`](Self::reset).
    /// - A complete message for this device or for all that is not returned: its checksum failed
    ///   ([`Read::BadChecksum`], [`Read::BadShowControlChecksum`]) or its body does not parse
    ///   ([`Read::Malformed`]).
    /// - A message cut before its device ID ([`Read::HeaderTruncated`]), since it may be yours.
    ///
    /// # What is not counted
    ///
    /// - A message for another device.
    /// - A sub-ID the reader does not read ([`Read::Unrecognized`], such as MIDI-CI), which a
    ///   receiver ignores.
    /// - A manufacturer's System Exclusive ([`Read::Manufacturer`]).
    /// - A Machine Control Response ([`Read::MachineControlResponse`]). It is valid, but it is a
    ///   device's to send, and [`Universal`](super::Universal) holds only messages an application
    ///   can send.
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.assembler.losses() + self.undelivered
    }

    /// Returns whether a message is half received.
    ///
    /// A snapshot of the stream taken now could not be resumed from here by a jump, so take it at
    /// another point.
    #[must_use]
    pub fn is_receiving(&self) -> bool {
        self.assembler.open_packets() > 0
    }

    /// Throws away a half-received message and counts it as dropped.
    ///
    /// Call it after you have lost packets, so that the next one is not joined to the earlier ones.
    pub fn reset(&mut self) {
        self.assembler.reset();
    }
}

impl Clone for Reader {
    /// Returns a reader of the same group and device with nothing half received.
    fn clone(&self) -> Self {
        Self::with(self.group, self.device)
    }
}
