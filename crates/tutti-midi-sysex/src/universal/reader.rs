//! [`UniversalReader`]: an instrument's edge for Universal System Exclusive.

use alloc::boxed::Box;

use tutti_ump::sysex::Sysex7Assembler;
use tutti_ump::{MidiGroup, Step, U7, Ump};
use tutti_units::Losses;

use super::{Addressed, BadChecksum, UNIVERSAL_MAX_PAYLOAD, Universal, UniversalRead, read};
use crate::device_id::{Addressee, Recipient, SysexDeviceId};

/// A Universal message a receiver heard, and who it was addressed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Heard {
    /// All devices, or this one.
    pub destination: Addressee,
    /// The message.
    pub message: Universal,
}

/// The longest message the reader takes in, `F0` and `F7` included: a Single
/// Note Tuning Change of 127 changes with a bank is 517 bytes, a Key-Based
/// Tuning Dump 409.
const MAX_MESSAGE: usize = 528;

// The longest message the crate writes, `F0` and `F7` around it, fits the reader's room.
const _: () = assert!(UNIVERSAL_MAX_PAYLOAD + 2 <= MAX_MESSAGE);

/// An instrument's edge for Universal System Exclusive: one Group's UMPs in,
/// the messages addressed to the instrument out. It has the shape of ump's assemblers:
/// [`push`](Self::push) takes one UMP, [`dropped`](Self::dropped) counts the messages lost,
/// [`lost_tail`](Self::lost_tail) and [`reset`](Self::reset) end the open ones.
///
/// It owns its reassembly buffer, sized once, and allocates nothing after
/// [`new`](Self::new). A message longer than it reads is dropped whole and
/// counted ([`dropped`](Self::dropped)), as `Sysex7Assembler` does.
///
/// Unlike the assembler it has no `begin_block`: what [`push`](Self::push) returns is a
/// [`Heard`] that holds its values and borrows nothing from the buffer, so each UMP is its
/// own block and the reader starts it itself.
#[derive(Debug)]
pub struct UniversalReader {
    group: MidiGroup,
    device: SysexDeviceId,
    assembler: Sysex7Assembler<Box<[u8]>>,
    undelivered: Losses,
}

impl UniversalReader {
    /// A reader of `group`'s System Exclusive for the device `device`.
    ///
    /// # Panics
    ///
    /// Never: one lane is within the assembler's limit.
    #[must_use]
    pub fn new(group: MidiGroup, device: SysexDeviceId) -> Self {
        Self {
            group,
            device,
            assembler: Sysex7Assembler::boxed(MAX_MESSAGE, 1, 1).expect("one lane"),
            undelivered: Losses::ZERO,
        }
    }

    /// The device id the reader answers to besides the all-call.
    #[must_use]
    pub fn device(&self) -> SysexDeviceId {
        self.device
    }

    /// Takes in one UMP. A packet of another Group is not this reader's and is
    /// skipped; every UMP of its own Group is taken, because a message of the
    /// Group that is not a Continue ends an open SysEx (M2-104 section 7.7.1).
    /// Returns the Universal message that UMP completed, if it was addressed to
    /// this device or to all: a sendable [`Universal`] message, never a Machine
    /// Control Response or a truncated command. A message it cannot deliver is counted
    /// ([`dropped`](Self::dropped)).
    pub fn push(&mut self, ump: Ump) -> Option<Heard> {
        if ump.group().is_some_and(|g| g != self.group) {
            return None;
        }
        self.assembler.begin_block();
        let Step::Complete(done) = self.assembler.push(ump) else {
            return None;
        };
        let message = self.assembler.message(done);
        // The Device ID of a Universal header, when the message got that far.
        let header = message
            .payload()
            .bytes()
            .get(1)
            .and_then(|&byte| U7::new(byte))
            .map(Recipient::from);
        let (recipient, message) = match read(message) {
            UniversalRead::Universal(Addressed {
                destination,
                message,
            }) => (destination, message),
            UniversalRead::BadChecksum(BadChecksum { destination, .. })
            | UniversalRead::MachineControlTruncated { destination, .. } => {
                self.lose_if_for_us(destination);
                return None;
            }
            // A message of a kind it reads that does not parse: a header that names no one
            // is counted, as it may be ours.
            UniversalRead::Malformed => {
                if header.is_none_or(|destination| self.is_for_us(destination).is_some()) {
                    self.undelivered += Losses::lost(1);
                }
                return None;
            }
            // A response comes from a device and is no one's to receive; a manufacturer's
            // message is not Universal, and a sub-ID not recognised is ignored. None is a
            // message of this reader's to deliver.
            UniversalRead::MachineControlResponse { .. }
            | UniversalRead::Unrecognized
            | UniversalRead::Foreign => return None,
        };
        let destination = self.is_for_us(recipient)?;
        Some(Heard {
            destination,
            message,
        })
    }

    /// Counts one loss when `recipient` names this reader's device.
    fn lose_if_for_us(&mut self, recipient: Recipient) {
        if self.is_for_us(recipient).is_some() {
            self.undelivered += Losses::lost(1);
        }
    }

    /// Who a header names, if it names this reader's device.
    fn is_for_us(&self, recipient: Recipient) -> Option<Addressee> {
        match recipient {
            Recipient::AllCall => Some(Addressee::AllCall),
            Recipient::Device(device) if device == self.device => Some(Addressee::Own),
            Recipient::Device(_) => None,
        }
    }

    /// What the reader did not pass on, each [lost](Losses::lost) once:
    ///
    /// - a message dropped whole by the reassembly (too long, cut by another message of
    ///   the Group, or open at a [`reset`](Self::reset));
    /// - a message that completed, is addressed to this device or to all, and is not
    ///   delivered: a dump that failed its checksum ([`UniversalRead::BadChecksum`]), a
    ///   truncated Machine Control command ([`UniversalRead::MachineControlTruncated`]), and
    ///   a Universal message of a kind the reader reads that does not parse
    ///   ([`UniversalRead::Malformed`]; one whose header is cut before its Device ID counts too).
    ///
    /// Not losses: a message addressed to another device, a Universal message whose sub-ID the
    /// reader does not read ([`UniversalRead::Unrecognized`]: MIDI-CI, File Dump, ...;
    /// a receiver ignores an ID it does not recognise), a manufacturer's System Exclusive
    /// ([`UniversalRead::Foreign`]), and a Machine Control Response
    /// ([`UniversalRead::MachineControlResponse`]). A response is a valid message a device
    /// sends to its controller, and an instrument's reader has no type to deliver one in
    /// ([`Universal`] holds only what an app sends), so it is refused by type rather than
    /// lost.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.assembler.dropped() + self.undelivered
    }

    /// An upstream queue dropped UMPs after the ones just pushed: the open message is dropped,
    /// counted, so a later UMP is not spliced onto it (`Sysex7Assembler::lost_tail`).
    pub fn lost_tail(&mut self) {
        self.assembler.lost_tail();
    }

    /// The consumer was reset: the open message is dropped, counted
    /// (`Sysex7Assembler::reset`).
    pub fn reset(&mut self) {
        self.assembler.reset();
    }
}

impl Clone for UniversalReader {
    /// A reader of the same Group and device with nothing open: a copy of an
    /// instrument starts between messages.
    fn clone(&self) -> Self {
        Self::new(self.group, self.device)
    }
}
