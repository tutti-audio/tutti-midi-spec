//! Moving a sample or a file from one device to another: the Sample Dump and File Dump
//! handshakes (M1 pp.35 to 39 and 41 to 46), both ends.
//!
//! The messages are the codec's ([`sample_dump`](crate::sample_dump),
//! [`file_dump`](crate::file_dump)). This module has the state machines that send them in order:
//! [`sample::Sender`] and [`sample::Receiver`], [`file::Sender`] and [`file::Receiver`]. They
//! number the packets, write and check the checksums, send again, wait and give up.
//!
//! An engine sends nothing and reads no clock. You hand it each SysEx message that arrives, as
//! the bytes between `F0` and `F7`, and the current [`Instant`](tutti_ump::Instant); it adds
//! [`Action`]s to a collection you pass in. Call `on_timeout` when its `deadline` has passed.
//! A call adds two actions at most.
//!
//! The data is never kept a second time. A sender pulls each word or byte once from a
//! [`Source`] (any iterator is one) and a receiver pushes it into a [`Sink`] as it arrives.
//! Nothing here allocates.
//!
//! A handshake is closed loop. A sender that gets no reply in the time the specification gives
//! takes the link as one-way (open loop) and goes on, so a sender that is
//! [done](Action::Done) has sent everything, not proven that it arrived.

pub mod file;
pub mod sample;

use core::convert::Infallible;

use tutti_midi1::U7;
use tutti_ump::sysex7;

use crate::universal::{NonRealTime, Read, Universal};
use crate::{Addressed, Recipient};

/// The longest dump message: a File Dump header with a name of 128 characters.
const MAX_BYTES: usize = 13 + crate::file_dump::NAME_MAX_BYTES;

/// One SysEx message to send: the bytes between `F0` and `F7`.
///
/// [`sysex7::Packets::from_part`] packs them into UMP packets as they are.
///
/// # Examples
///
/// ```
/// use tutti_ump::Instant;
/// use tutti_universal_sysex::dumps::{Action, sample};
/// use tutti_universal_sysex::{DeviceId, Recipient};
///
/// let id = Recipient::Device(DeviceId::DEFAULT);
/// let mut out = Vec::new();
/// let mut receiver = sample::Receiver::<fn(u64, &[_]) -> _>::new(id, core::time::Duration::from_secs(1));
/// receiver.request(tutti_midi1::U14::new(5).unwrap(), Instant::from_micros(0), &mut out);
/// let [Action::Send(request)] = &out[..] else { panic!("one request") };
/// let bytes: Vec<u8> = request.as_slice().iter().map(|byte| byte.get()).collect();
/// assert_eq!(bytes, [0x7E, 0x00, 0x03, 0x05, 0x00]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SysEx {
    // Unused bytes are zero, so that equality is that of the messages.
    bytes: [U7; MAX_BYTES],
    len: usize,
}

impl SysEx {
    /// Returns the bytes, each a 7-bit value.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        &self.bytes[..self.len]
    }
}

/// Something you must do after calling an engine of this module. `H` is what a receiver is
/// offered; a sender is offered nothing.
///
/// Specification: M1 pp.35 to 46; the state machine is this crate's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action<H = Infallible> {
    /// Send this SysEx message to the other device. The bytes are those between `F0` and `F7`.
    Send(SysEx),
    /// A dump header arrived. Answer it with `accept`, `wait` or `refuse`.
    Offered(H),
    /// The transfer is over.
    Done(Result<Transfer, Failure>),
}

/// What a transfer that ended well moved, in words for a sample and in bytes for a file.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::dumps::Transfer;
///
/// let whole = Transfer {
///     count: 80,
///     missing: 0,
///     damaged: 0,
/// };
/// assert!(whole.is_complete());
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Transfer {
    /// How many were sent, or given to the sink.
    pub count: u64,
    /// How many a sample receiver never got, because packets were lost on the way. Their
    /// positions were skipped, so what follows them is in its place. Zero everywhere else.
    pub missing: u64,
    /// How many of the `count` words a sample receiver stored from a packet whose checksum was
    /// wrong, because the sender went on without sending it again (M1 p.39). Zero everywhere
    /// else.
    pub damaged: u64,
}

impl Transfer {
    /// Returns whether every one arrived and passed its checksum.
    #[must_use]
    pub const fn is_complete(self) -> bool {
        self.missing == 0 && self.damaged == 0
    }
}

/// Why a transfer ended without its data.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::dumps::Failure;
///
/// assert_eq!(Failure::Full.to_string(), "the receiver has no room");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Failure {
    /// The other end sent CANCEL.
    #[error("the other device cancelled")]
    Cancelled,
    /// You called `cancel` or `refuse`.
    #[error("stopped by this end")]
    Stopped,
    /// Nothing came in time.
    #[error("no reply in time")]
    NoReply,
    /// A packet or a handshake had another number than the transfer was at.
    #[error("a packet number out of turn")]
    WrongNumber,
    /// The same file packet was wrong three times in a row.
    #[error("the same packet was wrong three times")]
    BadData,
    /// The sink had no room.
    #[error("the receiver has no room")]
    Full,
    /// The source failed, ended early or gave a word its format cannot hold.
    #[error("the data could not be read")]
    Source,
    /// The file had another length than its header gave.
    #[error("the file's length differs from the header's")]
    Length,
    /// A dump message that is no handshake came while the sender was told to wait.
    #[error("a message out of turn while waiting")]
    Unexpected,
}

/// A source that could not be read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, thiserror::Error)]
#[error("the data could not be read")]
pub struct Unreadable;

/// Where a sender takes its data from, in order. Every iterator is one.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::dumps::Source;
///
/// let mut bytes = [1_u8, 2, 3].into_iter();
/// let mut buffer = [0; 2];
/// assert_eq!(bytes.read(&mut buffer), Ok(2));
/// assert_eq!(bytes.read(&mut buffer), Ok(1));
/// assert_eq!(bytes.read(&mut buffer), Ok(0));
/// ```
pub trait Source<T> {
    /// Fills the start of `into` with what comes next and returns how much; 0 is the end.
    ///
    /// # Errors
    ///
    /// [`Unreadable`] ends the transfer with a CANCEL.
    fn read(&mut self, into: &mut [T]) -> Result<usize, Unreadable>;
}

impl<T, I: Iterator<Item = T>> Source<T> for I {
    fn read(&mut self, into: &mut [T]) -> Result<usize, Unreadable> {
        let mut filled = 0;
        for (slot, value) in into.iter_mut().zip(self) {
            *slot = value;
            filled += 1;
        }
        Ok(filled)
    }
}

/// What a [`Sink`] did with a packet's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stored {
    /// It is stored: the receiver asks for the next packet.
    Stored,
    /// It is taken, and storing it takes a while: the receiver sends WAIT, and you call
    /// `stored` when it is done.
    Busy,
    /// There is no room: the receiver sends CANCEL.
    Full,
}

/// Where a receiver puts the data. Every `FnMut(u64, &[T]) -> Stored` is one.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::dumps::{Sink, Stored};
///
/// let mut room = [0_u8; 4];
/// let mut sink = |at: u64, data: &[u8]| {
///     let at = at as usize;
///     match room.get_mut(at..at + data.len()) {
///         Some(part) => {
///             part.copy_from_slice(data);
///             Stored::Stored
///         }
///         None => Stored::Full,
///     }
/// };
/// assert_eq!(sink.store(2, &[7, 8]), Stored::Stored);
/// assert_eq!(sink.store(4, &[9]), Stored::Full);
/// ```
pub trait Sink<T> {
    /// Takes `data`, whose first item is number `at` of the whole.
    fn store(&mut self, at: u64, data: &[T]) -> Stored;
}

impl<T, F: FnMut(u64, &[T]) -> Stored> Sink<T> for F {
    fn store(&mut self, at: u64, data: &[T]) -> Stored {
        self(at, data)
    }
}

/// A SysEx message that arrived, as an engine takes it.
enum Arrived<'a, M> {
    /// A dump message of this engine's kind for this device.
    Message(M),
    /// A data packet for this device with a wrong checksum or length, as it arrived.
    BadPacket(&'a [u8]),
    /// Anything else.
    Other,
}

/// Reads a message for the device `ours`, keeping what `dump` takes. `packet` is what a data
/// packet starts with after the device id: its sub-IDs.
fn arrived<'a, M>(
    message: sysex7::Payload<'a>,
    ours: Recipient,
    packet: &[u8],
    dump: fn(NonRealTime) -> Option<M>,
) -> Arrived<'a, M> {
    let for_us = |to: Recipient| {
        matches!(to, Recipient::AllCall) || matches!(ours, Recipient::AllCall) || to == ours
    };
    let bytes = message.bytes();
    let bad_packet = bytes.get(2..).is_some_and(|body| body.starts_with(packet));
    match crate::universal::read(message) {
        Read::Universal(Addressed {
            device_id,
            message: Universal::NonRealTime(message),
        }) if for_us(device_id) => dump(message).map_or(Arrived::Other, Arrived::Message),
        Read::BadChecksum(bad) if bad_packet && for_us(bad.device_id) => Arrived::BadPacket(bytes),
        Read::Malformed { device_id, .. } if bad_packet && for_us(device_id) => {
            Arrived::BadPacket(bytes)
        }
        _ => Arrived::Other,
    }
}

fn sysex(to: Recipient, message: NonRealTime) -> SysEx {
    let payload = Addressed {
        device_id: to,
        message: Universal::NonRealTime(message),
    }
    .payload();
    let mut bytes = [U7::MIN; MAX_BYTES];
    let len = payload.as_slice().len();
    // A dump message is at most `MAX_BYTES` long: its parts are bounded by their types.
    bytes[..len].copy_from_slice(payload.as_slice());
    SysEx { bytes, len }
}

/// The packet number after `number` (M1 pp.39 and 43: 7F is followed by 00).
const fn after(number: U7) -> U7 {
    U7::masked(number.get().wrapping_add(1))
}

/// How many packets `number` is after `expected`, counting round from 7F to 00.
const fn ahead(number: U7, expected: U7) -> u8 {
    (number.get() + 128 - expected.get()) % 128
}
