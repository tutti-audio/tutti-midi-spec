//! A received command string, one command at a time, with RP-013's error handling
//! (pp.6 and 51 to 54): each command that reads, and for each that does not, the error a
//! COMMAND ERROR names.
//!
//! A major error (`01` to `09`, p.52) ends the string. After any other error the string goes on
//! at the next message boundary (p.53): the byte after the faulty command's data.

use core::fmt;

use tutti_midi1::U7;

use super::command::Command;
use super::field::{ErrorCommand, ErrorKind};
use super::read;
use super::values::{Extension, Fragment, InformationFieldName, Slot};
use super::{Bytes, MAX_DATA};
use crate::universal::MalformedError;

/// The most bytes of the faulty command a [`CommandError`] keeps: with the seven bytes before
/// them, the COMMAND ERROR field fills one message (RP-013 p.52 allows the cut).
const MAX_ERROR_COMMAND: usize = MAX_DATA - 7;

/// The offset of an error whose byte is not known (RP-013 p.52).
const UNKNOWN: usize = 0x7F;

/// A command of a received command string that is in error: what COMMAND ERROR (`43`) says of
/// it. The command is not to be executed (RP-013 pp.52 and 53).
///
/// The reader finds what the bytes alone show: errors `01` to `09`, `41`, `42`, `46` to `49`
/// and `62`. The others (`20` to `26`, `40`, `43` to `45`, `60`, `61` and `63`) depend on what
/// the device supports and keeps, and are for your application to raise. So are the Error halt
/// flag and the COMMAND ERROR LEVEL: where `error.get()` is not above your level, stop at this
/// error and take no command after it (p.52).
///
/// Specification: RP-013 pp.51 to 54, COMMAND ERROR and its code list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("a Machine Control command in error: {error:?}")]
#[non_exhaustive]
pub struct CommandError {
    /// The error code.
    pub error: ErrorKind,
    /// The command at fault and the offset in it of the byte in error, cut where it is longer
    /// than one COMMAND ERROR holds. `None` for a receive buffer overflow (`01`) and a
    /// command sysex length error (`02`), which name no command (p.52).
    pub command: Option<ErrorCommand>,
    /// The error was found pre-checking the commands of a PROCEDURE \[ASSEMBLE\] (flag `b`).
    pub procedure_error: bool,
    /// The error was found pre-checking the command of an EVENT \[DEFINE\] (flag `c`).
    pub event_error: bool,
}

impl CommandError {
    /// Whether this is a major error (`01` to `09`), which ends its command string.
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

    /// How the bytes themselves are wrong: [`MalformedError::Truncated`] for a string that ends
    /// inside a command (`02` and `03`), [`MalformedError::Field`] otherwise.
    #[must_use]
    pub const fn cause(&self) -> MalformedError {
        match self.error {
            ErrorKind::CommandSysexLength | ErrorKind::CommandCount => MalformedError::Truncated,
            _ => MalformedError::Field,
        }
    }
}

/// The commands of a received command string, in order: each command that is error free, and
/// the [`CommandError`] of each that is not. It ends after a major error.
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

/// The command string of one message that has a command in error, kept inline.
/// [`iter`](Self::iter) gives its commands and errors in order.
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

    /// The commands and errors, in order.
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
        let offset = if self.offset == UNKNOWN {
            UNKNOWN
        } else {
            self.offset + by
        };
        Self { offset, ..self }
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
            return Step::failed(bytes.len(), ErrorKind::CommandSysexLength, UNKNOWN);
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
    let mut input = bytes.get(..len).unwrap_or(bytes);
    let parsed = read::command(&mut input);
    if let Some(error) = nesting(code, data, within).filter(|_| base) {
        return Step::failed(len, error, 0);
    }
    // What a definition holds is checked before the definition itself (pp.34, 36 and 53).
    let inner = pre_check(code, data).filter(|_| base);
    let command = match (inner, parsed) {
        (Some(found), _) => Err(found.shifted(header)),
        (None, Ok(command)) => Ok(command),
        (None, Err(_)) if !base || !(0x40..=0x55).contains(&code) => {
            Err(Found::new(ErrorKind::UnsupportedCommand, 0))
        }
        (None, Err(_)) => Err(diagnose(code, data).shifted(header)),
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
        (0x50, &[3, id]) => within
            .procedure
            .filter(|&procedure| Slot::new(id) == Some(procedure))
            .map(|_| ErrorKind::RecursiveProcedureExecute),
        _ => None,
    }
}

/// The first error in the commands a PROCEDURE \[ASSEMBLE\] or EVENT \[DEFINE\] carries, offset
/// from the start of the command's data.
fn pre_check(code: u8, data: &[u8]) -> Option<Found> {
    match (code, data) {
        (0x50, [0, id, body @ ..]) => {
            let within = Within {
                procedure: Some(Slot::new(*id)?),
                event: false,
            };
            let (found, at) = first_error(body, within)?;
            Some(Found {
                procedure_error: true,
                ..found.shifted(2 + at)
            })
        }
        (0x51, [0, id, _, body @ ..]) => {
            Slot::new(*id)?;
            // The trigger source and time names come before the command.
            let (_, source) = name_at(body).ok()?;
            let (_, time) = name_at(body.get(source..)?).ok()?;
            let at = source + time;
            let within = Within {
                procedure: None,
                event: true,
            };
            let (found, inner) = first_error(body.get(at..)?, within)?;
            Some(Found {
                event_error: true,
                ..found.shifted(3 + at + inner)
            })
        }
        _ => None,
    }
}

/// The first error of a definition's commands and where its command starts in them.
fn first_error(body: &[u8], within: Within) -> Option<(Found, usize)> {
    let mut at = 0;
    while let Some(rest) = body.get(at..).filter(|rest| !rest.is_empty()) {
        let step = step(rest, false, within);
        if let Err(mut found) = step.command {
            // The sysex does not end here, the definition does.
            if found.error == ErrorKind::CommandSysexLength {
                found = Found::new(ErrorKind::UnrecognizedCommandData, UNKNOWN);
            }
            return Some((found, at));
        }
        at += step.len;
    }
    None
}

/// The error of names that are due at the front of `data`, `count` of them.
fn bad_name(data: &[u8], count: usize) -> Option<Found> {
    let mut at = 0;
    for _ in 0..count {
        match name_at(data.get(at..)?) {
            Ok((_, len)) => at += len,
            Err((ErrorKind::IllegalNameExtension, len)) => {
                return Some(Found::new(ErrorKind::IllegalNameExtension, at + len - 1));
            }
            Err(_) => return None,
        }
    }
    None
}

/// The error of a WRITE whose data does not read (`04`, `08` or `62`).
fn write_error(data: &[u8]) -> Found {
    let mut at = 0;
    while let Some(rest) = data.get(at..).filter(|rest| !rest.is_empty()) {
        let (name, named) = match name_at(rest) {
            Ok(name) => name,
            Err((ErrorKind::IllegalNameExtension, len)) => {
                return Found::new(ErrorKind::IllegalNameExtension, at + len - 1);
            }
            Err(_) => break,
        };
        if read::is_counted(name.code().get()) {
            let count = rest.get(named).map(|&count| usize::from(count));
            if count.is_none_or(|count| count > rest.len() - named - 1) {
                return Found::new(ErrorKind::FieldCountDuringWrite, at + named);
            }
        }
        let mut input = rest;
        if read::info_field(&mut input).is_err() {
            break;
        }
        at = data.len() - input.len();
    }
    Found::new(ErrorKind::UnrecognizedFieldData, UNKNOWN)
}

/// The error of a command of this crate's table whose data does not read, offset from the
/// start of the data.
fn diagnose(code: u8, data: &[u8]) -> Found {
    use ErrorKind as E;
    let unrecognized = Found::new(E::UnrecognizedCommandData, UNKNOWN);
    // The commands with a sub-command, and the last one each defines.
    let last_sub = match code {
        0x43 | 0x44 | 0x52 => Some(1),
        0x50 | 0x51 => Some(3),
        _ => None,
    };
    if let (Some(last), Some(&sub)) = (last_sub, data.first())
        && sub > last
    {
        return Found::new(E::UnrecognizedSubCommand, 0);
    }
    let names = |skip: usize, count: usize| {
        data.get(skip..)
            .and_then(|rest| bad_name(rest, count))
            .map(|found| found.shifted(skip))
    };
    let found = match (code, data) {
        (0x40, _) => Some(write_error(data)),
        // Names to the end of the data.
        (0x42, _) => names(0, data.len()),
        (0x43, _) => names(1, data.len()),
        (0x41 | 0x4F, _) => names(0, 1),
        (0x4C, _) => names(0, 2),
        (0x4D | 0x4E, _) => names(0, 3),
        (0x44, [0, ..]) => names(1, 1),
        // `7F` where one procedure, event or group is named (pp.34, 36, 38 and 39).
        (0x50, [0 | 3, 0x7F, ..]) => Some(Found::new(E::IllegalProcedureName, 1)),
        (0x51, [0 | 3, 0x7F, ..]) => Some(Found::new(E::IllegalEventName, 1)),
        (0x51, [0, _, _, ..]) => names(3, 2),
        (0x52, [0, 0x7F, ..]) => Some(Found::new(E::IllegalGroupName, 1)),
        _ => None,
    };
    found.unwrap_or(unrecognized)
}
