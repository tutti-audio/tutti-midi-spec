//! [`Reader`]: receives the Universal System Exclusive messages for one device from a UMP stream.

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

/// What a [`Reader`] returns for one message that is for its device.
///
/// Specification: M1 p.34, and RP-013 pp.6 and 52 to 53 for the commands in error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[expect(
    clippy::large_enum_variant,
    reason = "returned on the audio thread, where boxing would allocate"
)]
pub enum Received {
    /// A message that read.
    Message(Addressed),
    /// A Machine Control Command message with a command in error: the device
    /// takes the commands that read, as RP-013 p.6 says, and answers the errors.
    CommandErrors {
        /// Where the message was going.
        device_id: Recipient,
        /// The commands and errors.
        commands: CommandString,
    },
}

/// Receives Universal System Exclusive messages for one device from a UMP stream. Feed it each
/// UMP of one group with [`push`](Self::push); it reassembles the packets of a message and
/// returns the message, as a [`Received`], if it is addressed to this device or to all devices.
/// [`dropped`](Self::dropped) counts the messages it could not return, and
/// [`reset`](Self::reset) discards the message being reassembled.
///
/// It allocates its reassembly buffer once, in [`new`](Self::new), and nothing afterwards. A
/// message longer than the buffer is dropped whole and counted, as
/// `tutti_ump::sysex7::Assembler` does.
///
/// What [`push`](Self::push) returns holds its values and does not borrow from the buffer.
///
/// # Examples
///
/// ```
/// use tutti_ump::{Group, sysex7};
/// use tutti_universal_sysex::DeviceId;
/// use tutti_universal_sysex::universal::Reader;
///
/// let group = Group::new(0).unwrap();
/// let mut reader = Reader::new(group, DeviceId::new(0x10).unwrap());
/// // Master Volume to all devices, sent as one SysEx7 packet.
/// let bytes = [0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F, 0xF7];
/// let message = sysex7::Message::try_from(&bytes[..]).unwrap();
/// let mut received = 0;
/// for packet in message.packets(group) {
///     received += usize::from(reader.push(packet).is_some());
/// }
/// assert_eq!(received, 1);
/// ```
///
/// Specification: M1 p.34 (Universal System Exclusive) and p.40 (device ID); the reader over UMP packets is this crate's.
#[derive(Debug)]
pub struct Reader {
    group: Group,
    device: DeviceId,
    assembler: sysex7::Assembler<Box<[u8]>>,
    undelivered: Losses,
}

impl Reader {
    /// Creates a reader of the System Exclusive messages of `group` for the device `device`.
    #[must_use]
    pub fn new(group: Group, device: DeviceId) -> Self {
        Self {
            group,
            device,
            assembler: sysex7::Assembler::with_single_message(
                vec![0; MAX_MESSAGE].into_boxed_slice(),
            ),
            undelivered: Losses::ZERO,
        }
    }

    /// The device id the reader answers to besides the all-call.
    #[must_use]
    pub fn device(&self) -> DeviceId {
        self.device
    }

    /// Takes in one UMP. A packet of another Group is not this reader's and is
    /// skipped; every UMP of its own Group is taken, because a message of the
    /// Group that is not a Continue ends an open SysEx (M2-104 section 7.7.1).
    /// Returns the message that UMP completed, if it was addressed to this device
    /// or to all: a sendable [`Universal`](super::Universal) message
    /// ([`Received::Message`]), or a Machine Control Command message with a command
    /// in error ([`Received::CommandErrors`]). It never returns a Machine Control
    /// Response. A message it cannot deliver is counted
    /// ([`dropped`](Self::dropped)).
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
            Recipient::Device(device) => device == self.device,
        }
    }

    /// Returns how many messages addressed to this device could not be returned, each counted
    /// once. The count includes:
    ///
    /// - a message dropped whole by the reassembly (too long, cut by another message of
    ///   the Group, or open at a [`reset`](Self::reset));
    /// - a message that completed, is addressed to this device or to all, and is not
    ///   delivered: a dump that failed its checksum ([`Read::BadChecksum`]) and
    ///   a Universal message of a kind the reader reads that does not parse
    ///   ([`Read::Malformed`]; one whose header is cut before its Device ID,
    ///   [`Read::HeaderTruncated`], counts too).
    ///
    /// The count leaves out: a message addressed to another device, a Universal message whose sub-ID the
    /// reader does not read ([`Read::Unrecognized`]: a MIDI-CI message, for example;
    /// a receiver ignores a message it does not recognise), a manufacturer's System Exclusive
    /// ([`Read::Manufacturer`]), and a Machine Control Response
    /// ([`Read::MachineControlResponse`]). A response is a valid message a device
    /// sends to its controller, and [`Universal`](super::Universal) holds only messages an
    /// application can send, so a reader has no type to return one in.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.assembler.dropped() + self.undelivered
    }

    /// Whether a message is part way through: its first packet has come and its last has not.
    /// A receiver's checkpoint taken now would be of a place in the stream that a jump cannot
    /// start from, so take it at another.
    #[must_use]
    pub fn is_receiving(&self) -> bool {
        self.assembler.open_packets() > 0
    }

    /// Discards the message being reassembled, counting it as dropped. Call it after you have
    /// lost UMPs, so that the next packet is not joined to the earlier ones.
    pub fn reset(&mut self) {
        self.assembler.reset();
    }
}

impl Clone for Reader {
    /// A reader of the same Group and device with nothing open: a copy of an
    /// instrument starts between messages.
    fn clone(&self) -> Self {
        Self::new(self.group, self.device)
    }
}
