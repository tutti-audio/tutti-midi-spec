//! The COMMAND ERROR field, the error level and the error halt (RP-013 pp.51 to 54).

use tutti_midi1::U7;
use tutti_universal_sysex::machine_control::{
    Command, CommandError, ErrorCode, ErrorCommand, ErrorFlags, ErrorKind, ErrorReport, Fragment,
    Sequence,
};

/// The most bytes of the command at fault a COMMAND ERROR response has room for.
const COMMAND_BYTES: usize = 40;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Errors {
    /// The error level: codes up to it are enabled.
    pub(crate) level: U7,
    error: ErrorKind,
    command: Option<ErrorCommand>,
    halted: bool,
    procedure_error: bool,
    event_error: bool,
    sent: bool,
}

impl Errors {
    /// The state at power up and after MMC RESET.
    pub(crate) const fn new() -> Self {
        Self {
            level: U7::MIN,
            error: ErrorKind::NoErrors,
            command: None,
            halted: false,
            procedure_error: false,
            event_error: false,
            sent: false,
        }
    }

    pub(crate) const fn is_halted(&self) -> bool {
        self.halted
    }

    /// COMMAND ERROR RESET.
    pub(crate) fn resume(&mut self) {
        self.halted = false;
    }

    /// Records `error`, and returns whether it is enabled, which halts.
    pub(crate) fn record(&mut self, error: Fault) -> bool {
        self.error = error.error;
        self.command = error.command;
        self.procedure_error = error.procedure_error;
        self.event_error = error.event_error;
        self.sent = false;
        let enabled = error.error.get() <= self.level.get();
        self.halted |= enabled;
        enabled
    }

    /// The field as it is sent now, which it then has been.
    pub(crate) fn report(&mut self, unsolicited: bool) -> ErrorReport {
        let report = ErrorReport {
            flags: ErrorFlags {
                halted: self.halted,
                procedure_error: self.procedure_error,
                event_error: self.event_error,
                unsolicited,
                sent_before: self.sent,
            },
            level: self.level,
            error: ErrorCode::Kind(self.error),
            command: self.command,
        };
        self.sent = true;
        report
    }
}

/// What is wrong with a command: the content of the COMMAND ERROR field it makes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fault {
    error: ErrorKind,
    command: Option<ErrorCommand>,
    procedure_error: bool,
    event_error: bool,
}

impl From<CommandError> for Fault {
    fn from(error: CommandError) -> Self {
        Self {
            error: error.error,
            command: error.command,
            procedure_error: error.procedure_error,
            event_error: error.event_error,
        }
    }
}

impl Fault {
    /// An error that names no command.
    pub(crate) const fn without_command(error: ErrorKind) -> Self {
        Self {
            error,
            command: None,
            procedure_error: false,
            event_error: false,
        }
    }

    /// The fault, as one of a command a PROCEDURE \[ASSEMBLE\] holds (flag `b`, p.53).
    pub(crate) fn in_procedure(self) -> Self {
        Self {
            procedure_error: true,
            ..self
        }
    }

    /// The fault, as one of the command an EVENT \[DEFINE\] holds (flag `c`, p.53).
    pub(crate) fn in_event(self) -> Self {
        Self {
            event_error: true,
            ..self
        }
    }

    /// The error `error` of `command`, with the byte at `offset` at fault.
    pub(crate) fn new(error: ErrorKind, command: &Command, offset: u8) -> Self {
        let mut written = Sequence::new();
        let command = written.push(command).ok().and_then(|()| {
            let bytes = written.as_slice();
            let fragment = Fragment::new(&bytes[..bytes.len().min(COMMAND_BYTES)])?;
            Some(ErrorCommand {
                offset: U7::masked(offset),
                command: fragment,
            })
        });
        Self {
            command,
            ..Self::without_command(error)
        }
    }
}
