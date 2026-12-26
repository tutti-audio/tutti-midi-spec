//! The device: [`ControlledDevice`], what it takes and what it asks.

use alloc::collections::VecDeque;

use arrayvec::ArrayVec;
use tutti_midi1::U7;
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_universal_sysex::general_information;
use tutti_universal_sysex::machine_control::{
    Command, CommandString, ErrorKind, InformationField, InformationFieldName, Payload,
    Reassembler, Sequence, SupportBitmap, SystemMaster,
};
use tutti_universal_sysex::universal::{NonRealTime, RealTime};
use tutti_universal_sysex::{Addressed, DeviceId, Read, Recipient, Universal};

use crate::config::Config;
use crate::errors::{Errors, Fault};
use crate::groups::Groups;
use crate::support;

/// The commands a device supports.
const COMMANDS: [u8; 9] = [0x0C, 0x0D, 0x40, 0x42, 0x49, 0x52, 0x53, 0x7C, 0x7F];

/// The information fields a device supports.
const FIELDS: [u8; 3] = [0x40, 0x43, 0x44];

/// The fields of those that a controller can write.
const WRITABLE: [u8; 1] = [0x44];

/// The outputs of one command that are not responses, at most.
const OUTPUTS: usize = 4;

/// The names one READ can list.
const ANSWERS: usize = 48;

/// Something the application must do, from [`ControlledDevice::poll`].
///
/// Specification: RP-013.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Output {
    /// Send this response to the controller. An application with no way back drops it.
    Send(Payload),
    /// Send this General Information Identity Reply from the device's ID (RP-013 p.49).
    SendIdentity(IdentityReply),
    /// MMC RESET: the device is as at power up, and so should be what the application did for
    /// it.
    Reset,
}

/// A message there is no room for: none of its commands was taken.
///
/// The device records the Receive buffer overflow error (RP-013 p.52).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("no room for the commands of the message")]
pub struct QueueFull;

/// The responses not yet sent. Each name is listed once, so a controller that asks faster than
/// the answers are taken grows nothing.
#[derive(Debug, Default)]
struct Answers {
    fields: ArrayVec<u8, ANSWERS>,
    unsupported: Sequence<InformationFieldName>,
}

impl Answers {
    fn add_field(&mut self, code: u8) {
        if !self.fields.contains(&code) {
            // Every supported field has one place, and there are fewer than `ANSWERS`.
            let added = self.fields.try_push(code);
            debug_assert!(added.is_ok());
        }
    }

    fn add_unsupported(&mut self, name: InformationFieldName) {
        if !self.unsupported.iter().any(|listed| listed == name) {
            // What one message has no room for is answered by the READ that asks again.
            let _ = self.unsupported.push(&name);
        }
    }
}

/// The Controlled Device of RP-013: the end a controller tells what to do.
///
/// Give it each received message with [`receive`](Self::receive) and then take what it asks with
/// [`poll`](Self::poll) until it gives `None`. It reads no clock, and after [`new`](Self::new)
/// nothing it does allocates.
///
/// See the [crate documentation](crate) for an example.
#[derive(Debug)]
pub struct ControlledDevice {
    config: Config,
    groups: Groups,
    segments: Reassembler<Command>,
    commands: SupportBitmap,
    fields: SupportBitmap,
    /// The commands and errors waiting, in the order they arrived. One place past the capacity is
    /// for the error of a message refused or a segment lost.
    queue: VecDeque<Result<Command, Fault>>,
    outputs: ArrayVec<Output, OUTPUTS>,
    errors: Errors,
    /// An enabled error was recorded and its field is not yet sent.
    error_unsent: bool,
    answers: Answers,
    identity_asked: bool,
    /// The controller sent WAIT and not yet RESUME.
    controller_waiting: bool,
    /// A WAIT or RESUME response to send.
    handshake: Option<InformationField>,
    /// The controller was asked to wait and not yet to resume.
    wait_sent: bool,
    system_master: bool,
}

impl ControlledDevice {
    /// Creates a device.
    ///
    /// See the [crate documentation](crate) for an example.
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self {
            groups: Groups::default(),
            segments: Reassembler::new(),
            commands: support::commands(&COMMANDS),
            fields: support::names(&FIELDS),
            queue: VecDeque::with_capacity(config.command_capacity.saturating_add(1)),
            outputs: ArrayVec::new(),
            errors: Errors::new(),
            error_unsent: false,
            answers: Answers::default(),
            identity_asked: false,
            controller_waiting: false,
            handshake: None,
            wait_sent: false,
            system_master: false,
            config,
        }
    }

    /// Returns the device's ID.
    #[must_use]
    pub const fn id(&self) -> DeviceId {
        self.config.id
    }

    /// Returns whether the device is the system master (RP-013 p.31).
    #[must_use]
    pub const fn is_system_master(&self) -> bool {
        self.system_master
    }

    /// Takes a received message. A message that is not for this device changes nothing.
    ///
    /// WAIT and RESUME act at once. Every other command waits for [`poll`](Self::poll).
    ///
    /// # Errors
    ///
    /// [`QueueFull`] if the commands of the message do not all fit with those waiting. None of
    /// them is taken.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::{Config, ControlledDevice, QueueFull};
    /// use tutti_ump::sysex7;
    /// use tutti_universal_sysex::{DeviceId, read};
    ///
    /// let config = Config::new(DeviceId::new(5).unwrap()).with_command_capacity(1);
    /// let mut device = ControlledDevice::new(config);
    /// // Two commands: COMMAND ERROR RESET and MMC RESET.
    /// let bytes = [0xF0, 0x7F, 0x05, 0x06, 0x0C, 0x0D, 0xF7];
    /// let message = read(sysex7::Message::try_from(&bytes[..])?);
    /// assert_eq!(device.receive(&message), Err(QueueFull));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn receive(&mut self, message: &Read) -> Result<(), QueueFull> {
        if let Read::Universal(Addressed {
            device_id,
            message:
                Universal::NonRealTime(NonRealTime::GeneralInformation(
                    general_information::Message::IdentityRequest,
                )),
        }) = message
        {
            self.identity_asked |= self.config.identity.is_some() && self.is_addressed(*device_id);
            return Ok(());
        }
        let commands = match message {
            Read::Universal(Addressed {
                device_id,
                message: Universal::RealTime(RealTime::MachineControl(commands)),
            }) if self.is_addressed(*device_id) => commands.commands(),
            Read::MachineControlErrors {
                device_id,
                commands,
            } if self.is_addressed(*device_id) => CommandString::iter(commands),
            _ => return Ok(()),
        };
        let mut segment_lost = false;
        let mut fits = true;
        match self.segments.push_message(commands) {
            // A string still being joined.
            Ok(None) => {}
            Ok(Some(commands)) => {
                let is_handshake = |command: &Result<Command, _>| {
                    matches!(command, Ok(Command::Wait | Command::Resume))
                };
                let incoming = commands
                    .clone()
                    .filter(|command| !is_handshake(command))
                    .count();
                fits = incoming
                    <= self
                        .config
                        .command_capacity
                        .saturating_sub(self.queue.len());
                if fits {
                    for command in commands {
                        match command {
                            Ok(Command::Wait) => self.controller_waiting = true,
                            Ok(Command::Resume) => self.controller_waiting = false,
                            other => self.queue.push_back(other.map_err(Fault::from)),
                        }
                    }
                }
            }
            Err(_) => segment_lost = true,
        }
        if !fits {
            self.queue_fault(ErrorKind::ReceiveBufferOverflow);
        }
        if segment_lost {
            self.queue_fault(ErrorKind::Segmentation);
        }
        // More than half full: ask the controller to hold on until the queue is empty.
        if self.queue.len() > self.config.command_capacity / 2 && !self.wait_sent {
            self.wait_sent = true;
            self.handshake = Some(InformationField::Wait);
        }
        if fits { Ok(()) } else { Err(QueueFull) }
    }

    /// Whether a message to `to` is for this device: to every device, to its ID, or to a group
    /// it is in once the commands waiting are carried out.
    fn is_addressed(&self, to: Recipient) -> bool {
        let Recipient::Device(to) = to else {
            return true;
        };
        let Config { id, groups, .. } = self.config;
        to == id
            || self
                .queue
                .iter()
                .flatten()
                .fold(self.groups, |joined, command| {
                    joined.after(command, id, groups).unwrap_or(joined)
                })
                .contains(to)
    }

    fn queue_fault(&mut self, error: ErrorKind) {
        if self.queue.len() <= self.config.command_capacity {
            self.queue.push_back(Err(Fault::without_command(error)));
        }
    }

    /// Returns the next thing the application must do, or `None` when nothing waits.
    ///
    /// When what one command asked has all been taken, this carries out the next.
    ///
    /// See the [crate documentation](crate) for an example.
    pub fn poll(&mut self) -> Option<Output> {
        loop {
            if !self.outputs.is_empty() {
                return Some(self.outputs.remove(0));
            }
            if let Some(output) = self.next_send() {
                return Some(output);
            }
            let next = self.queue.pop_front()?;
            // An error halt discards everything up to a reset.
            let resets = matches!(next, Ok(Command::CommandErrorReset | Command::MmcReset));
            if !self.errors.is_halted() || resets {
                match next {
                    Ok(command) => self.carry_out(command),
                    Err(fault) => self.raise(fault),
                }
            }
        }
    }

    /// The next response: its own handshake first, and nothing else while the controller waits.
    fn next_send(&mut self) -> Option<Output> {
        if core::mem::take(&mut self.identity_asked)
            && let Some(reply) = self.config.identity
        {
            return Some(Output::SendIdentity(reply));
        }
        if self.handshake.is_none() && self.wait_sent && self.queue.is_empty() {
            self.wait_sent = false;
            self.handshake = Some(InformationField::Resume);
        }
        let mut response = Sequence::new();
        if let Some(handshake) = self.handshake.take() {
            response.push(&handshake).ok()?;
            return self.send(&response);
        }
        if self.controller_waiting {
            return None;
        }
        if core::mem::take(&mut self.error_unsent) {
            let report = self.errors.report(true);
            response
                .push(&InformationField::CommandError(report))
                .ok()?;
            return self.send(&response);
        }
        if !self.answers.unsupported.is_empty() {
            let names = core::mem::take(&mut self.answers.unsupported);
            response
                .push(&InformationField::ResponseError(names))
                .ok()?;
            return self.send(&response);
        }
        // As many fields as one message holds.
        while let Some(&code) = self.answers.fields.first() {
            let sent_before = self.errors;
            let Some(field) = self.field(code) else {
                self.answers.fields.remove(0);
                continue;
            };
            if response.push(&field).is_err() {
                self.errors = sent_before;
                if response.is_empty() {
                    self.answers.fields.remove(0);
                    continue;
                }
                break;
            }
            self.answers.fields.remove(0);
        }
        if response.is_empty() {
            None
        } else {
            self.send(&response)
        }
    }

    fn send(&self, response: &Sequence<InformationField>) -> Option<Output> {
        response.payload(self.config.id).ok().map(Output::Send)
    }

    /// The field `code` as it is now.
    fn field(&mut self, code: u8) -> Option<InformationField> {
        Some(match code {
            0x40 => InformationField::Signature(support::signature(self.commands, self.fields)),
            0x43 => InformationField::CommandError(self.errors.report(false)),
            0x44 => InformationField::CommandErrorLevel(self.errors.level),
            _ => return None,
        })
    }

    fn raise(&mut self, fault: Fault) {
        if self.errors.record(fault) {
            self.error_unsent = true;
        }
    }

    fn carry_out(&mut self, command: Command) {
        if !support::supports(self.commands, support::code(&command)) {
            self.raise(Fault::new(ErrorKind::UnsupportedCommand, &command, 0));
            return;
        }
        match command {
            Command::CommandErrorReset => {
                self.errors.resume();
                self.error_unsent = false;
            }
            Command::MmcReset => self.reset(),
            Command::Write(fields) => self.write(&command, &fields),
            Command::Read(names) => {
                for name in names.iter() {
                    let code = support::code(&name);
                    if support::supports(self.fields, code) {
                        self.answers.add_field(code);
                    } else {
                        self.answers.add_unsupported(name);
                    }
                }
            }
            Command::AssignSystemMaster(master) => {
                self.system_master = master == SystemMaster::Device(self.config.id);
            }
            Command::Group(_) => self.join(&command),
            // WAIT, RESUME and COMMAND SEGMENT are taken in as they arrive.
            _ => {}
        }
    }

    fn join(&mut self, command: &Command) {
        match self
            .groups
            .after(command, self.config.id, self.config.groups)
        {
            Some(groups) => self.groups = groups,
            // No byte of the command is at fault (RP-013 p.52).
            None => self.raise(Fault::new(
                ErrorKind::GroupBufferOverflow,
                command,
                U7::MAX.get(),
            )),
        }
    }

    /// WRITE: a command with a field in error changes nothing (RP-013 p.53).
    fn write(&mut self, command: &Command, fields: &Sequence<InformationField>) {
        // The command code and the count come before the first name.
        let mut before = Sequence::new();
        for field in fields.iter() {
            let code = support::code(&field);
            let error = if !support::supports(self.fields, code) {
                Some(ErrorKind::WriteToUnsupportedField)
            } else if !WRITABLE.contains(&code) {
                Some(ErrorKind::WriteToReadOnlyField)
            } else {
                None
            };
            if let Some(error) = error {
                let offset = u8::try_from(2 + before.as_slice().len()).unwrap_or(U7::MAX.get());
                self.raise(Fault::new(error, command, offset));
                return;
            }
            let _ = before.push(&field);
        }
        for field in fields.iter() {
            if let InformationField::CommandErrorLevel(level) = field {
                self.errors.level = level;
            }
        }
    }

    /// MMC RESET: as at power up (RP-013 p.25).
    fn reset(&mut self) {
        self.groups = Groups::default();
        self.errors = Errors::new();
        self.error_unsent = false;
        self.answers = Answers::default();
        self.controller_waiting = false;
        let pushed = self.outputs.try_push(Output::Reset);
        debug_assert!(pushed.is_ok(), "one command gives at most `OUTPUTS`");
    }
}
