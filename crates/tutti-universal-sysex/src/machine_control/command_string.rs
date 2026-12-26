//! The commands of a received message, one at a time, with RP-013's error handling (pp.6 and 51 to
//! 54).
//!
//! A major error (`01` to `09`, p.52) ends the string. After any other error the string goes on at
//! the next message boundary (p.53): the byte after the faulty command's data.

use core::fmt;

use tutti_midi1::U7;

use super::command::Command;
use super::field::{ErrorCommand, ErrorKind};
use super::names::InformationFieldName;
use super::read::{self, Reject};
use super::values::{Extension, Fragment, Slot};
use super::{Bytes, MAX_DATA};
use crate::universal::MalformedError;

/// The most bytes of the faulty command a [`CommandError`] keeps: with the seven bytes before
/// them, the COMMAND ERROR field fills one message (RP-013 p.52 allows the cut).
const MAX_ERROR_COMMAND: usize = MAX_DATA - 7;

/// Why one command of a received message cannot be carried out.
///
/// It holds what the COMMAND ERROR field (`43`) reports to the controller. The command is not to be
/// executed (RP-013 pp.52 and 53).
///
/// # Examples
///
/// A LOCATE that claims 5 bytes of data but gets 1:
///
/// ```
/// use tutti_universal_sysex::{Read, read};
/// use tutti_universal_sysex::machine_control::ErrorKind;
/// use tutti_universal_sysex::universal::MalformedError;
///
/// let bytes = [0xF0, 0x7F, 0x7F, 0x06, 0x02, 0x44, 0x05, 0x01, 0xF7];
/// let message = tutti_ump::sysex7::Message::try_from(&bytes[..]).unwrap();
/// let Read::MachineControlErrors { commands, .. } = read(message) else { panic!() };
///
/// let error = commands.iter().find_map(Result::err).unwrap();
/// assert_eq!(error.error, ErrorKind::CommandCount);
/// assert!(error.is_major()); // nothing after it is read
/// assert_eq!(error.cause(), MalformedError::Truncated);
/// ```
///
/// # Where the error is
///
/// The offset in [`command`](Self::command) is that of the byte that caused the error, counted from
/// the command's first byte (p.52):
///
/// - a value no reading allows: the first byte after which nothing that follows could make the data
///   read;
/// - data that ends before its layout is complete: the count byte that cut it there;
/// - data past its layout: the first byte past it;
/// - a count that runs past what holds it, a sub-command, a reserved name: that byte;
/// - a command a definition may not hold: that command's first byte.
///
/// # Errors your application raises
///
/// Reading finds what the bytes alone show: errors `01` to `09`, `41`, `42`, `46` to `49` and `62`.
///
/// The others (`20` to `26`, `40`, `43` to `45`, `60`, `61` and `63`) depend on what the device
/// supports and stores, so your application raises them.
///
/// So are the error halt flag and the COMMAND ERROR LEVEL. Where `error.get()` is not above your
/// level, stop at this error and take no command after it (p.52).
///
/// Specification: RP-013 pp.51 to 54, COMMAND ERROR and its code list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a Machine Control command in error: {error:?}")]
#[non_exhaustive]
pub struct CommandError {
    /// The error code.
    pub error: ErrorKind,
    /// The command at fault and the offset in it of the byte in error. A command longer than one
    /// COMMAND ERROR field holds is cut short.
    ///
    /// `None` for a receive buffer overflow (`01`) and a command sysex length error (`02`), which
    /// name no command (p.52).
    pub command: Option<ErrorCommand>,
    /// The error was found while checking the commands of a PROCEDURE \[ASSEMBLE\] (flag `b`).
    pub procedure_error: bool,
    /// The error was found while checking the command of an EVENT \[DEFINE\] (flag `c`).
    pub event_error: bool,
}

impl CommandError {
    /// Returns `true` for a major error (`01` to `09`), which ends its command string.
    ///
    /// The [type's example](Self#examples) shows one.
    #[must_use]
    pub const fn is_major(&self) -> bool {
        matches!(
            self.error,
            ErrorKind::ReceiveBufferOverflow
                | ErrorKind::CommandSysexLength
                | ErrorKind::CommandCount
                | ErrorKind::FieldCountDuringWrite
                | ErrorKind::IllegalGroupName
                | ErrorKind::IllegalProcedureName
                | ErrorKind::IllegalEventName
                | ErrorKind::IllegalNameExtension
                | ErrorKind::Segmentation
        )
    }

    /// Returns how the bytes are wrong: cut off, or holding a bad value.
    ///
    /// It is [`MalformedError::Truncated`] for a string that ends inside a command (`02` and `03`),
    /// and [`MalformedError::Field`] otherwise. The [type's example](Self#examples) shows one.
    #[must_use]
    pub const fn cause(&self) -> MalformedError {
        match self.error {
            ErrorKind::CommandSysexLength | ErrorKind::CommandCount => MalformedError::Truncated,
            _ => MalformedError::Field,
        }
    }
}

/// An iterator over a received command string: each good command, and a [`CommandError`] for each
/// bad one.
///
/// It ends after a major error. A [`CommandString`] and a [`Reassembler`](super::Reassembler)
/// return it.
///
/// Specification: RP-013 pp.6 and 52 to 53.
#[derive(Clone)]
pub struct Commands<'a> {
    rest: &'a [u8],
    at_start: bool,
    overflow: bool,
}

impl<'a> Commands<'a> {
    pub(super) const fn over(rest: &'a [u8]) -> Self {
        Self {
            rest,
            at_start: true,
            overflow: false,
        }
    }
}

impl fmt::Debug for Commands<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.clone()).finish()
    }
}

impl Iterator for Commands<'_> {
    type Item = Result<Command, CommandError>;

    fn next(&mut self) -> Option<Self::Item> {
        if core::mem::take(&mut self.overflow) {
            return Some(Err(
                Found::new(ErrorKind::ReceiveBufferOverflow, 0).report(&[])
            ));
        }
        if self.rest.is_empty() {
            return None;
        }
        let whole = self.rest;
        let Step { len, command } = step(whole, self.at_start, Within::default());
        self.at_start = false;
        let (command, rest) = match command {
            Ok(command) => (Ok(command), whole.get(len..)),
            Err(found) => {
                let error = found.report(whole.get(..len).unwrap_or(whole));
                let rest = if error.is_major() {
                    None
                } else {
                    whole.get(len..)
                };
                (Err(error), rest)
            }
        };
        self.rest = rest.unwrap_or_default();
        Some(command)
    }
}

impl core::iter::FusedIterator for Commands<'_> {}

/// The commands of one received message in which at least one command is in error.
///
/// [`read()`](fn@crate::read) returns it in
/// [`Read::MachineControlErrors`](crate::universal::Read::MachineControlErrors). A message longer
/// than [`MAX_DATA`] bytes is not stored: it gives a single receive buffer overflow error.
///
/// # Examples
///
/// The good commands still come through:
///
/// ```
/// use tutti_universal_sysex::{Read, read};
/// use tutti_universal_sysex::machine_control::{Command, ErrorKind};
///
/// // STOP, then a LOCATE with an unknown sub-command 05.
/// let bytes = [0xF0, 0x7F, 0x7F, 0x06, 0x01, 0x44, 0x01, 0x05, 0xF7];
/// let message = tutti_ump::sysex7::Message::try_from(&bytes[..]).unwrap();
/// let Read::MachineControlErrors { commands, .. } = read(message) else { panic!() };
///
/// let mut items = commands.iter();
/// assert_eq!(items.next(), Some(Ok(Command::Stop)));
/// let error = items.next().unwrap().unwrap_err();
/// assert_eq!(error.error, ErrorKind::UnrecognizedSubCommand);
/// // The third byte of the LOCATE, at offset 2, is the sub-command.
/// assert_eq!(error.command.map(|c| c.offset.get()), Some(2));
/// assert_eq!(items.next(), None);
/// ```
///
/// Specification: RP-013 pp.6 and 52 to 53.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct CommandString {
    bytes: Bytes,
    /// The message was longer than [`MAX_DATA`] bytes: none of it is kept.
    overflow: bool,
}

impl CommandString {
    /// The bytes of a message as `bytes` keeps them.
    pub(super) const fn new(bytes: Bytes) -> Self {
        Self {
            bytes,
            overflow: false,
        }
    }

    /// A message longer than a receiver takes in (RP-013 p.2).
    pub(super) const fn overflow() -> Self {
        Self {
            bytes: Bytes::EMPTY,
            overflow: true,
        }
    }

    /// Returns an iterator over the commands and errors, in order.
    #[must_use]
    pub fn iter(&self) -> Commands<'_> {
        Commands {
            overflow: self.overflow,
            ..Commands::over(self.bytes.wire())
        }
    }
}

impl<'a> IntoIterator for &'a CommandString {
    type Item = Result<Command, CommandError>;
    type IntoIter = Commands<'a>;

    fn into_iter(self) -> Commands<'a> {
        self.iter()
    }
}

impl fmt::Debug for CommandString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

/// An error and where in its command it lies, before the command's bytes are copied.
#[derive(Clone, Copy)]
struct Found {
    error: ErrorKind,
    offset: usize,
    procedure_error: bool,
    event_error: bool,
}

impl Found {
    const fn new(error: ErrorKind, offset: usize) -> Self {
        Self {
            error,
            offset,
            procedure_error: false,
            event_error: false,
        }
    }

    /// The same error, `by` bytes further into an outer command.
    fn shifted(self, by: usize) -> Self {
        Self {
            offset: self.offset + by,
            ..self
        }
    }

    /// The error of `command`, the bytes of the command at fault.
    fn report(self, command: &[u8]) -> CommandError {
        let named = !matches!(
            self.error,
            ErrorKind::ReceiveBufferOverflow | ErrorKind::CommandSysexLength
        );
        let command = named.then(|| {
            let mut kept = [U7::MIN; MAX_ERROR_COMMAND];
            let len = command.len().min(MAX_ERROR_COMMAND);
            for (slot, &byte) in kept.iter_mut().zip(command) {
                *slot = U7::masked(byte);
            }
            ErrorCommand {
                // A command that is read has at most 48 data bytes before the one at fault,
                // so the offset is below `7F`.
                offset: u8::try_from(self.offset)
                    .ok()
                    .and_then(U7::new)
                    .unwrap_or(U7::MAX),
                // At most `MAX_ERROR_COMMAND` bytes, which a fragment holds.
                command: kept
                    .get(..len)
                    .and_then(Fragment::new)
                    .unwrap_or_else(Fragment::empty),
            }
        });
        CommandError {
            error: self.error,
            command,
            procedure_error: self.procedure_error,
            event_error: self.event_error,
        }
    }
}

/// The definitions a command is inside of.
#[derive(Clone, Copy, Default)]
struct Within {
    procedure: Option<Slot>,
    event: bool,
}

/// One command off the front of a string: the bytes it takes, to the next boundary, and what
/// they are.
struct Step {
    len: usize,
    command: Result<Command, Found>,
}

impl Step {
    fn failed(len: usize, error: ErrorKind, offset: usize) -> Self {
        Self {
            len,
            command: Err(Found::new(error, offset)),
        }
    }
}

/// The name at the front of `bytes` and its length, or the error and the bytes it covers.
fn name_at(bytes: &[u8]) -> Result<(InformationFieldName, usize), (ErrorKind, usize)> {
    let mut input = bytes;
    match read::name(&mut input) {
        Ok(name) => Ok((name, bytes.len() - input.len())),
        Err(MalformedError::Truncated) => Err((ErrorKind::CommandSysexLength, bytes.len())),
        // `00 00 00` where a name was due (p.52).
        Err(_) => Err((ErrorKind::IllegalNameExtension, bytes.len().min(3))),
    }
}

/// The command at the front of `bytes`, which is not empty.
fn step(bytes: &[u8], at_start: bool, within: Within) -> Step {
    let (name, named) = match name_at(bytes) {
        Ok(name) => name,
        Err((error, len)) => return Step::failed(len, error, len.saturating_sub(1)),
    };
    let base = name.extension() == Extension::Base;
    let code = name.code().get();
    let mut len = named;
    let mut header = named;
    let mut data: &[u8] = &[];
    if read::is_counted(code) {
        let after = bytes.get(named..).unwrap_or_default();
        let Some((&count, after)) = after.split_first() else {
            return Step::failed(bytes.len(), ErrorKind::CommandSysexLength, 0);
        };
        // COMMAND SEGMENT: the first command of its sysex, its count all that is left (p.40).
        if base && code == 0x53 {
            if !at_start {
                return Step::failed(bytes.len(), ErrorKind::Segmentation, 0);
            }
            if usize::from(count) != after.len() {
                return Step::failed(bytes.len(), ErrorKind::Segmentation, named);
            }
        }
        let Some(counted) = after.get(..usize::from(count)) else {
            return Step::failed(bytes.len(), ErrorKind::CommandCount, named);
        };
        header += 1;
        len = header + counted.len();
        data = counted;
    }
    let parsed = read::command_at(bytes.get(..len).unwrap_or(bytes));
    if let Some(error) = nesting(code, data, within).filter(|_| base) {
        return Step::failed(len, error, 0);
    }
    // What a definition holds is checked before the definition itself (pp.34, 36 and 53).
    let inner = pre_check(code, data, header).filter(|_| base);
    let command = match (inner, parsed) {
        (Some(found), _) => Err(found),
        (None, Ok(command)) => Ok(command),
        (None, Err(_)) if !base || !(0x40..=0x55).contains(&code) => {
            Err(Found::new(ErrorKind::UnsupportedCommand, 0))
        }
        (None, Err(reject)) => Err(diagnose(code, data, header, len, reject)),
    };
    Step { len, command }
}

/// The error of a PROCEDURE or EVENT command where a definition may not hold it (pp.34
/// and 37).
fn nesting(code: u8, data: &[u8], within: Within) -> Option<ErrorKind> {
    match (code, data) {
        (0x50, [0, ..]) if within.event => Some(ErrorKind::ProcedureAssembleInEventDefine),
        (0x50, [0, ..]) if within.procedure.is_some() => Some(ErrorKind::NestedProcedureAssemble),
        (0x51, [0, ..]) if within.event => Some(ErrorKind::NestedEventDefine),
        (0x50, &[3, id, ..]) => within
            .procedure
            .filter(|&procedure| Slot::new(id) == Some(procedure))
            .map(|_| ErrorKind::RecursiveProcedureExecute),
        _ => None,
    }
}

/// The first error in the commands a PROCEDURE \[ASSEMBLE\] or EVENT \[DEFINE\] carries, offset
/// from the start of that command, whose data starts at `header`.
fn pre_check(code: u8, data: &[u8], header: usize) -> Option<Found> {
    // Where the commands start in the data, and what they are inside of.
    let (start, within) = match (code, data) {
        (0x50, &[0, id, ..]) => (
            2,
            Within {
                procedure: Some(Slot::new(id)?),
                event: false,
            },
        ),
        (0x51, [0, id, _, rest @ ..]) => {
            Slot::new(*id)?;
            // The trigger source and time names come before the command.
            let (_, source) = name_at(rest).ok()?;
            let (_, time) = name_at(rest.get(source..)?).ok()?;
            (
                3 + source + time,
                Within {
                    procedure: None,
                    event: true,
                },
            )
        }
        _ => return None,
    };
    let (found, at) = first_error(data.get(start..)?, within)?;
    let found = match at {
        Some(at) => found.shifted(header + start + at),
        // The definition's count ends it inside a command.
        None => Found::new(ErrorKind::UnrecognizedCommandData, header - 1),
    };
    Some(Found {
        procedure_error: code == 0x50,
        event_error: code == 0x51,
        ..found
    })
}

/// The first error of a definition's commands and where its command starts in them, `None`
/// for a command the definition's end cuts.
fn first_error(body: &[u8], within: Within) -> Option<(Found, Option<usize>)> {
    let mut at = 0;
    while let Some(rest) = body.get(at..).filter(|rest| !rest.is_empty()) {
        let step = step(rest, false, within);
        if let Err(found) = step.command {
            // The sysex does not end here, the definition does.
            let cut = found.error == ErrorKind::CommandSysexLength;
            return Some((found, (!cut).then_some(at)));
        }
        at += step.len;
    }
    None
}

/// The error of a command of this crate's table whose data does not read, offset from the
/// start of the command, which is `len` bytes with its data at `header`; `reject` is where
/// its reading stopped, counted the same way.
fn diagnose(code: u8, data: &[u8], header: usize, len: usize, reject: Reject) -> Found {
    use ErrorKind as E;
    // The commands with a sub-command, and the last one each defines.
    let last_sub = match code {
        0x43 | 0x44 | 0x52 => Some(1),
        0x50 | 0x51 => Some(3),
        _ => None,
    };
    if let (Some(last), Some(&sub)) = (last_sub, data.first())
        && sub > last
    {
        return Found::new(E::UnrecognizedSubCommand, header);
    }
    // `7F` where one procedure, event or group is named (pp.34, 36, 38 and 39).
    let reserved_name = match (code, data) {
        (0x50, [0 | 3, 0x7F, ..]) => Some(E::IllegalProcedureName),
        (0x51, [0 | 3, 0x7F, ..]) => Some(E::IllegalEventName),
        (0x52, [0, 0x7F, ..]) => Some(E::IllegalGroupName),
        _ => None,
    };
    if let Some(error) = reserved_name {
        return Found::new(error, header + 1);
    }
    let unrecognized = if code == 0x40 {
        E::UnrecognizedFieldData
    } else {
        E::UnrecognizedCommandData
    };
    let (error, at) = match reject {
        // The count byte is the one before the data.
        Reject::Short => (unrecognized, header - 1),
        Reject::Value(at) => (unrecognized, at),
        Reject::Name(at) => (E::IllegalNameExtension, at),
        Reject::FieldCount(at) => (E::FieldCountDuringWrite, at),
        Reject::ReadOnly(at) => (E::WriteToReadOnlyField, at),
        Reject::Unsupported(at) => (E::UnsupportedFieldInCommandData, at),
        Reject::Trigger(at) => (E::EventTriggerUnavailable, at),
    };
    // A count that is missing would be past the command: the command's own count cut it.
    Found::new(error, if at < len { at } else { header - 1 })
}
