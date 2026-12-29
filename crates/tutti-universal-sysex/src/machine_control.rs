//! Remote control of a tape machine or recorder over MIDI: play, stop, record, locate to a time.
//!
//! This is MIDI Machine Control (MMC). A *controller* (a mixing desk, a sequencer) tells a *device*
//! (a tape machine, a hard disk recorder) what to do, and the device can report back what it is
//! doing. These are MIDI System Exclusive (SysEx) messages: bytes that start with `F0`, end with
//! `F7` and hold only values below 128 in between.
//!
//! A [`Command`] is what the controller says, such as PLAY. An [`InformationField`] is one value of
//! the device, such as its record status. It comes back in a *response*, and a controller can also
//! load it with the WRITE command. One message carries a list of either, a [`Sequence`].
//!
//! The specification is RP-013, section "Universal System Exclusive Format" (p.2). Commands are
//! Universal Real Time sub-ID#1 `06` and responses are `07`.
//!
//! # Examples
//!
//! Telling every device to start playing once any move in progress has finished:
//!
//! ```
//! use tutti_universal_sysex::Recipient;
//! use tutti_universal_sysex::machine_control::{Command, Sequence};
//!
//! let mut commands = Sequence::<Command>::new();
//! commands.push(&Command::DeferredPlay).unwrap();
//! // These are the bytes between `F0` and `F7`.
//! assert_eq!(commands.payload(Recipient::AllCall), [0x7F, 0x7F, 0x06, 0x03]);
//! ```
//!
//! tutti-ump's `tutti_ump::sysex7::Packets` packs such a payload for sending.
//!
//! # Reading a message
//!
//! [`read()`](fn@crate::read) turns a received message into one of three things:
//!
//! - [`MachineControl`](crate::universal::RealTime::MachineControl): the commands, all of them
//!   good.
//! - [`Read::MachineControlResponse`](crate::universal::Read::MachineControlResponse): a device's
//!   information fields.
//! - [`Read::MachineControlErrors`](crate::universal::Read::MachineControlErrors): commands of
//!   which at least one is in error, as a [`CommandString`].
//!
//! A list holds its own copy of the message bytes, so reading allocates nothing and the list is
//! `Copy`.
//!
//! # Who a message is for
//!
//! Each message has a device ID (RP-013 p.5). In a command it names the [`Recipient`]: `0x7F` means
//! all devices, and any other value is one device or a group of them, set up with the GROUP
//! command.
//!
//! In a response it names the sender, which is always one device's own [`DeviceId`]. A response
//! from `7F` does not read.
//!
//! # Commands in error
//!
//! A [`CommandString`] yields, in order, each command that reads and a [`CommandError`] for each
//! that does not. A major error ends the string. After any other error it goes on at the next
//! command (RP-013 pp.52 and 53).
//!
//! A device in its default state takes every good command and passes over the errors (p.6):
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
//! # Codes the specification leaves undefined
//!
//! Every command of RP-013 pp.15 and 20 to 43 is a variant of [`Command`]. Every response and
//! information field of pp.16 and 44 to 74 is a variant of [`InformationField`].
//!
//! A code the specification leaves undefined is kept as a [`ReservedCommand`] or an [`OtherField`].
//! Its code says how many bytes to skip (p.6), including in the extension sets (`00 nn`,
//! `00 00 nn`).
//!
//! # Limits
//!
//! A message holds at most [`MAX_DATA`] (48) bytes after the sub-ID. A longer response, or one that
//! is not a whole number of well-formed fields, is
//! [`Read::Malformed`](crate::universal::Read::Malformed). So is a command message with no command.
//!
//! A longer list is sent in pieces, with [`Segments`] on one side and a [`Reassembler`] on the
//! other.

mod command;
mod command_string;
mod controller;
mod field;
mod flags;
pub mod generator;
mod groups;
pub mod mtc;
mod names;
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
pub use controller::{
    Controller, ControllerConfig, ControllerError, ControllerEvent, GroupNumber, Response,
};
pub use field::{
    ChaseMode, CommandSuccess, ControlDisable, ErrorCode, ErrorCommand, ErrorFlags, ErrorKind,
    ErrorReport, EventDirection, EventFlags, EventResponse, FastMode, GlobalMonitor,
    InformationField, LifterDefeat, McpSuccess, McsSuccess, MotionControlProcess,
    MotionControlState, MotionControlTally, OtherField, PlaySpeedReference, ProcedureResponse,
    RecordActivity, RecordMode, RecordMonitor, RecordStatus, Register, ResolvedPlayMode, Segment,
    SegmentCount, SegmentPlace, Signature, SignatureBytes, StopMode, SupportBitmap, TimeCodeName,
    TimeCodeSource, TriggerSource, VitcControl, VitcFirstLine, VitcInsertEnable, VitcSecondLine,
};
pub use names::{CommandName, InformationFieldName, MessageType};
pub use segmentation::{MAX_SEGMENTED, MAX_SEGMENTS, Reassembler, SegmentError, Segments, Text};
pub use values::{
    AudioTrack, CodeStatus, Direction, Extension, Fragment, MAX_TRACK_BITMAP_BYTES, Mantissa,
    Position, PositionError, SEGMENT_BYTES, SegmentBytes, Selection, Shift, ShortFrames, Sign,
    Slot, Speed, StandardShortTimeCode, StandardTimeCode, StandardTrackBitmap, Step, StepCount,
    Subframes, TimeLabel, TimeTail, Track, UserBitFlags, UserBits,
};

pub(crate) use read::{commands, fields};

/// The most bytes a message holds after its sub-ID (RP-013 p.2).
pub const MAX_DATA: usize = 48;

/// Why bytes or a command cannot go into a Machine Control message or a segmented string.
///
/// Specification: RP-013 p.2, the length of the MMC System Exclusive data field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum BytesError {
    /// There are more bytes than fit: [`MAX_DATA`] for a message, [`MAX_SEGMENTED`] for a segmented
    /// string, and less for a part such as a [`Fragment`].
    #[error("a Machine Control message or string holds at most {max} bytes")]
    TooLong {
        /// The most bytes that fit.
        max: usize,
    },
    /// A byte is above 127, which no byte inside a SysEx message may be.
    #[error("a Machine Control message or string holds data bytes, each below 128")]
    NotSevenBit,
    /// A command or field that goes in a message of its own would share one.
    ///
    /// These are COMMAND SEGMENT and RESPONSE SEGMENT (RP-013 pp.40 and 73), WAIT and RESUME
    /// (p.2) and, by this crate's choice, ASSIGN SYSTEM MASTER, which is addressed to every
    /// device (p.31).
    #[error("this command or field goes in a message of its own")]
    NotAlone,
    /// A response holds the "local" value, which a WRITE may set and no response reports
    /// (RP-013 p.55).
    #[error("a response reports no value that only a WRITE may hold")]
    WriteOnlyValue,
    /// A receiver would read the command as in error. It holds the error code the receiver would
    /// give.
    ///
    /// Examples are a PROCEDURE or EVENT definition holding a command it may not (`46` to `49`), an
    /// EVENT without exactly one command (`42`), or a COMMAND SEGMENT inside a definition (`09`)
    /// (RP-013 pp.34 to 40).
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
        /// Whether this shares a message with nothing.
        fn goes_alone(&self) -> bool {
            false
        }
    }
}

/// A type that a [`Sequence`] can hold.
///
/// It is implemented for [`Command`], [`InformationField`], [`InformationFieldName`] and
/// [`Recipient`], and you cannot implement it for other types.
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
    fn goes_alone(&self) -> bool {
        self.goes_alone()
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
    fn goes_alone(&self) -> bool {
        self.goes_alone()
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

/// The list of commands or information fields that one Machine Control message carries.
///
/// The list is stored as message bytes, at most [`MAX_DATA`] of them, and iterating it gives back
/// typed values.
///
/// # Examples
///
/// A device told to stop, then rewind:
///
/// ```
/// use tutti_universal_sysex::machine_control::{Command, Sequence};
///
/// let mut list = Sequence::<Command>::stop();
/// list.push(&Command::Rewind).unwrap();
/// assert_eq!(list.iter().collect::<Vec<_>>(), [Command::Stop, Command::Rewind]);
/// ```
///
/// Specification: RP-013 section "Command Message Syntax" (`<command string>`) and "Response
/// Message Syntax" (`<response string>`).
pub struct Sequence<T> {
    // As received, so data a later version added to a counted item is kept, and two lists are
    // equal when their bytes are.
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
    /// Creates an empty list.
    #[must_use]
    pub const fn new() -> Self {
        Self::from_bytes(Bytes::EMPTY)
    }

    /// Appends `item` to the end of the list.
    ///
    /// # Errors
    ///
    /// The list is unchanged on an error.
    ///
    /// - [`BytesError::TooLong`] if the item does not fit in [`MAX_DATA`] bytes.
    /// - [`BytesError::NotSevenBit`] if it holds a byte above 127.
    /// - [`BytesError::NotAlone`] if the item, or the one already in the list, goes in a message
    ///   of its own.
    /// - [`BytesError::CommandInError`] if it is a command that a receiver would read as in error,
    ///   such as a definition that nests (RP-013 pp.34 to 37).
    ///
    /// # Examples
    ///
    /// PLAY takes one byte, so 48 of them fill a message:
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{BytesError, Command, MAX_DATA, Sequence};
    ///
    /// let mut list = Sequence::<Command>::new();
    /// for _ in 0..MAX_DATA {
    ///     list.push(&Command::Play).unwrap();
    /// }
    /// assert_eq!(list.push(&Command::Play), Err(BytesError::TooLong { max: 48 }));
    /// assert_eq!(list.iter().count(), 48);
    /// ```
    pub fn push(&mut self, item: &T) -> Result<(), BytesError> {
        // A list that starts with an item that goes alone holds only that item.
        let starts_alone = self.iter().next().is_some_and(|first| first.goes_alone());
        if starts_alone || (item.goes_alone() && !self.as_slice().is_empty()) {
            return Err(BytesError::NotAlone);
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

    /// Returns an iterator over the items, in order.
    #[must_use]
    pub fn iter(&self) -> Items<'_, T> {
        Items {
            rest: self.bytes.wire(),
            item: PhantomData,
        }
    }

    /// Returns the list as the bytes it takes in a message.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        self.bytes.as_slice()
    }

    /// Returns `true` if the list has no items.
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

/// An iterator over the items of a [`Sequence`] or a [`Text`].
///
/// Specification: RP-013 section "Command Message Syntax" and "Response Message Syntax".
#[derive(Clone)]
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
    /// Returns the list's commands as a [`Commands`], the form a [`Reassembler`] takes.
    #[must_use]
    pub fn commands(&self) -> Commands<'_> {
        Commands::over(self.bytes.wire())
    }

    /// Returns a list with one STOP command.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::Recipient;
    /// use tutti_universal_sysex::machine_control::Sequence;
    ///
    /// assert_eq!(Sequence::stop().payload(Recipient::AllCall), [0x7F, 0x7F, 0x06, 0x01]);
    /// ```
    #[must_use]
    pub fn stop() -> Self {
        Self::from_commands(&[Command::Stop])
    }

    /// Returns a list with one PLAY command.
    ///
    /// It is used like [`stop`](Self::stop).
    #[must_use]
    pub fn play() -> Self {
        Self::from_commands(&[Command::Play])
    }

    /// Returns a list that moves the device to the time `target` (LOCATE).
    ///
    /// # Examples
    ///
    /// Sending every device to 10 seconds in, at 30 frames a second:
    ///
    /// ```
    /// use tutti_universal_sysex::Recipient;
    /// use tutti_universal_sysex::machine_control::{Position, Sequence};
    /// use tutti_universal_sysex::mtc::Rate;
    /// use tutti_units::TimecodeFrames;
    ///
    /// let target = Position::from_frames(300, TimecodeFrames::ZERO, Rate::Fps30).unwrap();
    /// let payload = Sequence::locate(target).payload(Recipient::AllCall);
    /// // LOCATE, 6 bytes, "to a target": hours (with the rate), minutes, seconds, frames, subframes.
    /// assert_eq!(payload.as_bytes()[3..], [0x44, 0x06, 0x01, 0x60, 0, 10, 0, 0]);
    /// ```
    #[must_use]
    pub fn locate(target: Position) -> Self {
        Self::from_commands(&[Command::Locate(Locate::Target(target))])
    }

    /// Returns a list that moves the device to `target` and starts playing once it gets there.
    ///
    /// The list is LOCATE followed by DEFERRED PLAY.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{Command, Locate, Position, Sequence};
    /// use tutti_universal_sysex::mtc::Rate;
    /// use tutti_units::TimecodeFrames;
    ///
    /// let target = Position::from_frames(300, TimecodeFrames::ZERO, Rate::Fps30).unwrap();
    /// let list = Sequence::locate_then_play(target);
    /// assert_eq!(
    ///     list.iter().collect::<Vec<_>>(),
    ///     [Command::Locate(Locate::Target(target)), Command::DeferredPlay],
    /// );
    /// ```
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

    /// Returns the bytes of the Command message to `destination`, without the `F0` and `F7`.
    ///
    /// `destination` is one device, a group, or all devices. WAIT, RESUME and ASSIGN SYSTEM
    /// MASTER always go to all devices, whatever `destination` says (RP-013 pp.2 and 31).
    ///
    /// Each of these is alone in its message. A list that was read can break that rule: it keeps
    /// `destination`, since its other commands are not for every device.
    ///
    /// The bytes are `7F`, the device ID, `06` and the commands. Send them as SysEx7 with
    /// [`sysex7::Packets::from_payload`](tutti_ump::sysex7::Packets::from_payload).
    ///
    /// # Examples
    ///
    /// PLAY to device 5 only:
    ///
    /// ```
    /// use tutti_universal_sysex::{DeviceId, Recipient};
    /// use tutti_universal_sysex::machine_control::Sequence;
    ///
    /// let to = Recipient::Device(DeviceId::new(5).unwrap());
    /// assert_eq!(Sequence::play().payload(to), [0x7F, 0x05, 0x06, 0x02]);
    /// ```
    #[must_use]
    pub fn payload(&self, destination: Recipient) -> Payload {
        let mut commands = self.iter();
        let destination = match (commands.next(), commands.next()) {
            (Some(Command::Wait | Command::Resume | Command::AssignSystemMaster(_)), None) => {
                Recipient::AllCall
            }
            _ => destination,
        };
        Payload::framed(destination.device_byte().get(), 0x06, &self.bytes)
    }
}

impl Sequence<InformationField> {
    /// Returns the bytes of the Response message from the device `source`, without the `F0` and
    /// `F7`.
    ///
    /// The bytes are `7F`, the device ID, `07` and the fields.
    ///
    /// # Errors
    ///
    /// Returns [`BytesError::WriteOnlyValue`] if a field holds the "local" value, which only
    /// a WRITE may.
    ///
    /// # Examples
    ///
    /// Device 1 reporting that its record mode is "insert":
    ///
    /// ```
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::machine_control::{InformationField, RecordMode, Sequence};
    ///
    /// let mut fields = Sequence::<InformationField>::new();
    /// fields.push(&InformationField::RecordMode(RecordMode::Insert)).unwrap();
    /// let source = DeviceId::new(1).unwrap();
    /// assert_eq!(fields.payload(source)?, [0x7F, 0x01, 0x07, 0x4C, 0x01, 0x01]);
    /// # Ok::<(), tutti_universal_sysex::machine_control::BytesError>(())
    /// ```
    pub fn payload(&self, source: DeviceId) -> Result<Payload, BytesError> {
        if self.iter().any(|field| field.is_write_only()) {
            return Err(BytesError::WriteOnlyValue);
        }
        Ok(Payload::framed(source.get(), 0x07, &self.bytes))
    }
}

/// The bytes of one Machine Control message, without the `F0` and `F7`.
///
/// They are `7F`, a device ID, the sub-ID and up to [`MAX_DATA`] data bytes. They are stored
/// inline, so building and sending one allocates nothing.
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

    /// Returns the bytes.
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
