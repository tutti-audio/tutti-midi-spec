//! MIDI Machine Control (RP-013, section "Universal System Exclusive Format", p.2): Universal Real Time System Exclusive
//! sub-ID#1 `06`, the commands a controller sends, and `07`, the responses a
//! device sends back.
//!
//! [`read()`](fn@crate::read) turns a message into
//! [`MachineControl`](crate::universal::RealTime::MachineControl) (a
//! `Sequence<Command>` list) or
//! [`Read::MachineControlResponse`](crate::universal::Read::MachineControlResponse)
//! (a `Sequence<InformationField>` list). Each list holds the validated bytes of one message and
//! yields typed [`Command`]s or [`InformationField`]s; it allocates nothing and is
//! `Copy`.
//!
//! # Addressing
//!
//! A command's device ID says who should obey it (RP-013 p.5): `0x7F`
//! means all devices, and any other value is one device or a group of devices (a group is set up
//! with the GROUP command). Both are a
//! [`Recipient`]. A response's device ID is its source and
//! is always one device's own ([`DeviceId`]); a
//! response from `7F` does not read.
//!
//! # What is read
//!
//! Every command of RP-013 pp.15 and 20 to 43 and every response and
//! information field of pp.16 and 44 to 74 is a variant of [`Command`] or
//! [`InformationField`]. A code the specification leaves undefined is kept as
//! [`ReservedCommand`] or [`OtherField`], skipped by the length its code gives
//! (RP-013 p.6), including the extension sets (`00 nn`, `00 00 nn`). A response
//! that is not a whole number of well-formed fields, or is longer than
//! [`MAX_DATA`] bytes, is [`Read::Malformed`](crate::universal::Read::Malformed),
//! and so is a command message with no command.
//!
//! # Command errors
//!
//! A command message with a command in error is
//! [`Read::MachineControlErrors`](crate::universal::Read::MachineControlErrors). Its
//! [`CommandString`] yields, in order, each command that reads and the
//! [`CommandError`] of each that does not, as RP-013 pp.52 and 53 handle them: a
//! major error ends the string, and after any other the string goes on at the next
//! command. A device in its default state takes every command and passes over the
//! errors (p.6):
//!
//! ```
//! use tutti_universal_sysex::{Read, read};
//! use tutti_universal_sysex::machine_control::{Command, ErrorKind};
//!
//! // PLAY, a LOCATE with a sub-command no table defines, STOP.
//! let bytes = [0xF0, 0x7F, 0x7F, 0x06, 0x02, 0x44, 0x01, 0x05, 0x01, 0xF7];
//! let message = tutti_ump::sysex7::Message::try_from(&bytes[..]).unwrap();
//! let Read::MachineControlErrors { commands, .. } = read(message) else { panic!() };
//! let taken: Vec<_> = commands.iter().filter_map(Result::ok).collect();
//! assert_eq!(taken, [Command::Play, Command::Stop]);
//! let error = commands.iter().find_map(Result::err).unwrap();
//! assert_eq!(error.error, ErrorKind::UnrecognizedSubCommand);
//! ```
//!
//! # Writing
//!
//! [`Sequence::<Command>::payload`] and [`Sequence::<InformationField>::payload`] build the payload of a message,
//! the bytes between `F0` and `F7`, which tutti-ump's `tutti_ump::sysex7::Packets` packs.
//!
//! ```
//! use tutti_universal_sysex::Recipient;
//! use tutti_universal_sysex::machine_control::{Command, Sequence};
//!
//! let mut commands = Sequence::<Command>::new();
//! commands.push(&Command::DeferredPlay).unwrap();
//! assert_eq!(commands.payload(Recipient::AllCall), [0x7F, 0x7F, 0x06, 0x03]);
//! ```

mod command;
mod command_string;
mod field;
mod flags;
pub mod generator;
pub mod mtc;
mod read;
mod segmentation;
mod values;
mod write;

use core::fmt;
use core::hash::{Hash, Hasher};
use core::marker::PhantomData;

use tutti_midi1::U7;
use tutti_midi1::data_format::first_non_seven_bit;

use crate::device_id::{DeviceId, Recipient};

/// The data bytes of `bytes`, or `None` when one has its top bit set: the wire's edge, where
/// bytes become [`U7`].
fn data_bytes<const N: usize>(bytes: [u8; N]) -> Option<[U7; N]> {
    let mut out = [U7::MIN; N];
    for (slot, byte) in out.iter_mut().zip(bytes) {
        *slot = U7::new(byte)?;
    }
    Some(out)
}

pub use command::{
    Arithmetic, Command, Event, Group, Locate, MaskedWrite, Move, Procedure, ReservedCommand,
    SystemMaster, Update,
};
pub use command_string::{CommandError, CommandString, Commands};
pub use field::{
    ChaseMode, CommandSuccess, ControlDisable, ErrorCode, ErrorCommand, ErrorFlags, ErrorKind,
    ErrorReport, EventDirection, EventFlags, EventResponse, FastMode, GlobalMonitor,
    InformationField, LifterDefeat, McpSuccess, McsSuccess, MotionControlProcess,
    MotionControlState, MotionControlTally, OtherField, PlaySpeedReference, ProcedureResponse,
    RecordActivity, RecordMode, RecordMonitor, RecordStatus, ResolvedPlayMode, Segment,
    SegmentCount, SegmentPlace, Signature, StopMode, SupportBitmap, TimeCodeName, TimeCodeSource,
    VitcInsertEnable,
};
pub use segmentation::{MAX_SEGMENTED, MAX_SEGMENTS, Reassembler, SegmentError, Segments, Text};
pub use values::{
    AudioTrack, CodeStatus, Direction, Extension, Fragment, InformationFieldName,
    MAX_TRACK_BITMAP_BYTES, Mantissa, Position, PositionError, SEGMENT_BYTES, SegmentBytes,
    Selection, Shift, ShortFrames, Sign, Slot, Speed, StandardShortTimeCode, StandardTimeCode,
    StandardTrackBitmap, Step, StepCount, Subframes, TimeLabel, TimeTail, Track, UserBitFlags,
    UserBits,
};

pub(crate) use read::{commands, fields};

/// The most bytes a message holds after its sub-ID (RP-013 p.2).
pub const MAX_DATA: usize = 48;

/// Bytes a Machine Control message, or a string that goes in segments, cannot hold.
///
/// Specification: RP-013 p.2, the length of the MMC System Exclusive data field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum BytesError {
    /// More bytes than the message or string holds: [`MAX_DATA`] for a message,
    /// [`MAX_SEGMENTED`] for a segmented string.
    #[error("a Machine Control message or string holds at most {max} bytes")]
    TooLong {
        /// The most bytes it holds.
        max: usize,
    },
    /// A byte above 127, which no data byte is.
    #[error("a Machine Control message or string holds data bytes, each below 128")]
    NotSevenBit,
    /// A COMMAND SEGMENT beside another command: it is the only command of its message
    /// (RP-013 p.40).
    #[error("a command segment is the only command of its message")]
    SegmentNotAlone,
    /// A command that a receiver would read as in error: a PROCEDURE or EVENT definition
    /// holding what it may not (`46` to `49`), an EVENT without exactly one command (`42`),
    /// or a COMMAND SEGMENT inside a definition (`09`) (RP-013 pp.34 to 40). It holds the
    /// code a receiver would give.
    #[error("a command a receiver would read as in error: {0:?}")]
    CommandInError(ErrorKind),
}

/// Up to [`MAX_DATA`] data bytes, each a [`U7`].
///
/// Specification: RP-013 p.2, the length of the MMC System Exclusive data field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Bytes {
    buffer: [U7; MAX_DATA],
    len: u8,
}

impl Bytes {
    pub(crate) const EMPTY: Self = Self {
        buffer: [U7::MIN; MAX_DATA],
        len: 0,
    };

    /// The bytes of the wire, checked once: each below 128 and at most
    /// [`MAX_DATA`].
    pub(crate) fn from_wire(bytes: &[u8]) -> Result<Self, BytesError> {
        let mut out = Self::EMPTY;
        out.extend(bytes)?;
        Ok(out)
    }

    pub(crate) fn from_seven(bytes: &[U7]) -> Result<Self, BytesError> {
        let mut out = Self::EMPTY;
        out.extend_seven(bytes)?;
        Ok(out)
    }

    pub(crate) fn as_slice(&self) -> &[U7] {
        &self.buffer[..usize::from(self.len)]
    }

    /// The bytes as they are on the wire.
    pub(crate) fn wire(&self) -> &[u8] {
        bytemuck::cast_slice(self.as_slice())
    }

    pub(crate) const fn len(&self) -> u8 {
        self.len
    }

    pub(crate) fn push(&mut self, byte: u8) -> Result<(), BytesError> {
        self.extend(&[byte])
    }

    /// Appends wire bytes, none of them changed when one is refused.
    pub(crate) fn extend(&mut self, bytes: &[u8]) -> Result<(), BytesError> {
        let end = self.end_after(bytes.len())?;
        if first_non_seven_bit(bytes).is_some() {
            return Err(BytesError::NotSevenBit);
        }
        for (slot, &byte) in self.buffer[usize::from(self.len)..end.0]
            .iter_mut()
            .zip(bytes)
        {
            *slot = U7::masked(byte);
        }
        self.len = end.1;
        Ok(())
    }

    pub(crate) fn extend_seven(&mut self, bytes: &[U7]) -> Result<(), BytesError> {
        let end = self.end_after(bytes.len())?;
        self.buffer[usize::from(self.len)..end.0].copy_from_slice(bytes);
        self.len = end.1;
        Ok(())
    }

    /// The length after `more` bytes, as an index and as the stored count.
    fn end_after(&self, more: usize) -> Result<(usize, u8), BytesError> {
        let end = usize::from(self.len) + more;
        u8::try_from(end)
            .ok()
            .filter(|&len| usize::from(len) <= MAX_DATA)
            .map(|len| (end, len))
            .ok_or(BytesError::TooLong { max: MAX_DATA })
    }
}

mod sealed {
    use super::{Bytes, BytesError, read};

    /// What a [`Sequence`](super::Sequence) can hold: read from and written to
    /// the wire.
    pub trait Sealed: Sized {
        fn parse(input: &mut &[u8]) -> read::ReadResult<Self>;
        fn write(&self, out: &mut Bytes) -> Result<(), BytesError>;
        /// The error a receiver would read in `written`, the bytes of one item.
        fn refusal(_written: &[u8]) -> Option<super::ErrorKind> {
            None
        }
        /// Whether this is a COMMAND SEGMENT, which shares a message with nothing.
        fn is_command_segment(&self) -> bool {
            false
        }
    }
}

/// A type that a [`Sequence`] can hold. You cannot implement this trait; it is implemented for
/// [`Command`], [`InformationField`], [`InformationFieldName`] and [`Recipient`].
///
/// Specification: RP-013 section "Command Message Syntax" and "Response Message Syntax".
pub trait Item: sealed::Sealed {}

impl sealed::Sealed for Command {
    fn parse(input: &mut &[u8]) -> read::ReadResult<Self> {
        read::command(input)
    }
    fn write(&self, out: &mut Bytes) -> Result<(), BytesError> {
        write::command(self, out)
    }
    fn refusal(written: &[u8]) -> Option<ErrorKind> {
        Commands::over(written)
            .find_map(Result::err)
            .map(|error| error.error)
    }
    fn is_command_segment(&self) -> bool {
        matches!(self, Self::CommandSegment(_))
    }
}
impl Item for Command {}

impl sealed::Sealed for InformationField {
    fn parse(input: &mut &[u8]) -> read::ReadResult<Self> {
        read::info_field(input)
    }
    fn write(&self, out: &mut Bytes) -> Result<(), BytesError> {
        write::info_field(self, out)
    }
}
impl Item for InformationField {}

impl sealed::Sealed for InformationFieldName {
    fn parse(input: &mut &[u8]) -> read::ReadResult<Self> {
        read::name(input)
    }
    fn write(&self, out: &mut Bytes) -> Result<(), BytesError> {
        write::name(*self, out)
    }
}
impl Item for InformationFieldName {}

impl sealed::Sealed for Recipient {
    fn parse(input: &mut &[u8]) -> read::ReadResult<Self> {
        read::recipient(input)
    }
    fn write(&self, out: &mut Bytes) -> Result<(), BytesError> {
        write::recipient(*self, out)
    }
}
impl Item for Recipient {}

/// A list of Machine Control commands or information fields, stored in message form, in at most
/// [`MAX_DATA`] bytes. What it holds is checked when the list is built or read, so
/// [`iter`](Self::iter) cannot fail.
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::machine_control::{Command, Sequence};
///
/// let list = Sequence::<Command>::stop();
/// assert_eq!(list.iter().collect::<Vec<_>>(), [Command::Stop]);
/// ```
///
/// Specification: RP-013 section "Command Message Syntax" (`<command string>`) and "Response Message Syntax" (`<response string>`).
pub struct Sequence<T> {
    bytes: Bytes,
    item: PhantomData<fn() -> T>,
}

impl<T> Clone for Sequence<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Sequence<T> {}
impl<T> PartialEq for Sequence<T> {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}
impl<T> Eq for Sequence<T> {}
impl<T> Hash for Sequence<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.bytes.hash(state);
    }
}

impl<T: Item + fmt::Debug> fmt::Debug for Sequence<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl<T: Item> Default for Sequence<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Sequence<T> {
    pub(crate) const fn from_bytes(bytes: Bytes) -> Self {
        Self {
            bytes,
            item: PhantomData,
        }
    }
}

impl<T: Item> Sequence<T> {
    /// The empty list.
    #[must_use]
    pub const fn new() -> Self {
        Self::from_bytes(Bytes::EMPTY)
    }

    /// Adds `item` at the end.
    ///
    /// # Errors
    ///
    /// [`BytesError`] when it does not fit in [`MAX_DATA`] bytes, holds a
    /// byte above 127, would put a COMMAND SEGMENT beside another command, or is a
    /// command a receiver would read as in error
    /// ([`CommandInError`](BytesError::CommandInError): a definition that nests,
    /// RP-013 pp.34 to 37); the list is unchanged.
    pub fn push(&mut self, item: &T) -> Result<(), BytesError> {
        // A list that starts with a segment holds only that segment.
        let starts_with_segment = self
            .iter()
            .next()
            .is_some_and(|first| first.is_command_segment());
        if starts_with_segment || (item.is_command_segment() && !self.as_slice().is_empty()) {
            return Err(BytesError::SegmentNotAlone);
        }
        let mut grown = self.bytes;
        item.write(&mut grown)?;
        let written = grown.wire().get(self.bytes.wire().len()..);
        if let Some(error) = written.and_then(T::refusal) {
            return Err(BytesError::CommandInError(error));
        }
        self.bytes = grown;
        Ok(())
    }

    /// The items, in order.
    #[must_use]
    pub fn iter(&self) -> Items<'_, T> {
        Items {
            rest: self.bytes.wire(),
            item: PhantomData,
        }
    }

    /// The list as data bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        self.bytes.as_slice()
    }

    /// Whether the list is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.len() == 0
    }
}

impl<'a, T: Item> IntoIterator for &'a Sequence<T> {
    type Item = T;
    type IntoIter = Items<'a, T>;

    fn into_iter(self) -> Items<'a, T> {
        self.iter()
    }
}

/// The items of a [`Sequence`].
///
/// Specification: RP-013 section "Command Message Syntax" and "Response Message Syntax".
pub struct Items<'a, T> {
    rest: &'a [u8],
    item: PhantomData<fn() -> T>,
}

impl<T> fmt::Debug for Items<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Items")
            .field("rest", &self.rest.len())
            .finish()
    }
}

impl<'a, T> Items<'a, T> {
    /// The items of `rest`, which the caller has validated.
    pub(crate) const fn over(rest: &'a [u8]) -> Self {
        Self {
            rest,
            item: PhantomData,
        }
    }
}

impl<T: Item> Iterator for Items<'_, T> {
    type Item = T;

    fn next(&mut self) -> Option<T> {
        if self.rest.is_empty() {
            return None;
        }
        // The bytes were validated as a whole list when the list was made.
        match T::parse(&mut self.rest) {
            Ok(item) => Some(item),
            Err(_) => {
                self.rest = &[];
                None
            }
        }
    }
}

impl<T: Item> core::iter::FusedIterator for Items<'_, T> {}

impl Sequence<Command> {
    /// Returns a list with one STOP command.
    #[must_use]
    pub fn stop() -> Self {
        Self::from_commands(&[Command::Stop])
    }

    /// Returns a list with one PLAY command.
    #[must_use]
    pub fn play() -> Self {
        Self::from_commands(&[Command::Play])
    }

    /// Returns a list that moves the device to `target` (LOCATE).
    #[must_use]
    pub fn locate(target: Position) -> Self {
        Self::from_commands(&[Command::Locate(Locate::Target(target))])
    }

    /// Returns a list that moves the device to `target` and starts playing once it arrives
    /// (LOCATE, then DEFERRED PLAY).
    #[must_use]
    pub fn locate_then_play(target: Position) -> Self {
        Self::from_commands(&[
            Command::Locate(Locate::Target(target)),
            Command::DeferredPlay,
        ])
    }

    // The list of `commands`, which the callers keep to a few bytes each.
    fn from_commands(commands: &[Command]) -> Self {
        let mut list = Self::new();
        for command in commands {
            let pushed = list.push(command);
            debug_assert!(pushed.is_ok(), "the callers' commands fit 48 bytes");
        }
        list
    }

    /// The payload of the Command message to `to`: a device, a group or all
    /// (`7F device 06 commands`), the bytes between `F0` and `F7`. It goes out
    /// as SysEx7 through [`sysex7::Packets::from_payload`](tutti_ump::sysex7::Packets::from_payload).
    #[must_use]
    pub fn payload(&self, destination: Recipient) -> Payload {
        Payload::framed(destination.device_byte().get(), 0x06, &self.bytes)
    }
}

impl Sequence<InformationField> {
    /// The payload of the Response message from `source` (`7F source 07
    /// fields`), the bytes between `F0` and `F7`.
    #[must_use]
    pub fn payload(&self, source: DeviceId) -> Payload {
        Payload::framed(source.get(), 0x07, &self.bytes)
    }
}

/// The payload of one Machine Control message: `7F`, a device ID, the
/// sub-ID and up to [`MAX_DATA`] data bytes, kept inline so that building
/// and sending one allocates nothing.
///
/// Specification: RP-013 section "Universal System Exclusive Format".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Payload {
    buffer: [u8; 3 + MAX_DATA],
    len: u8,
}

impl Payload {
    /// `7F`, the device ID, the sub-ID and the data.
    fn framed(device: u8, sub_id: u8, data: &Bytes) -> Self {
        let mut buffer = [0; 3 + MAX_DATA];
        buffer[..3].copy_from_slice(&[0x7F, device, sub_id]);
        buffer[3..3 + usize::from(data.len())].copy_from_slice(data.wire());
        Self {
            buffer,
            // `Bytes` holds at most `MAX_DATA` bytes.
            len: 3 + data.len(),
        }
    }

    /// The bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.buffer[..usize::from(self.len)]
    }
}

impl AsRef<[u8]> for Payload {
    fn as_ref(&self) -> &[u8] {
        self.as_bytes()
    }
}

impl<const N: usize> PartialEq<[u8; N]> for Payload {
    fn eq(&self, other: &[u8; N]) -> bool {
        self.as_bytes() == other
    }
}

#[cfg(test)]
mod tests;
