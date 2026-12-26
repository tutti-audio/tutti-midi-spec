//! The device: [`ControlledDevice`], what it takes and what it asks.

use alloc::collections::VecDeque;

use arrayvec::ArrayVec;
use tutti_midi1::U7;
use tutti_midi1::data_types::U4;
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_ump::Instant;
use tutti_universal_sysex::general_information;
use tutti_universal_sysex::machine_control::{
    Arithmetic, Command, CommandString, ControlDisable, Direction, ErrorKind, InformationField,
    InformationFieldName, LifterDefeat, Locate, MotionControlProcess, Move, Payload, Position,
    Reassembler, Sequence, Sign, Speed, Step, SupportBitmap, SystemMaster, TimeCodeName,
    TimeCodeSource, Update, UserBitFlags, UserBits,
};
use tutti_universal_sysex::mtc::Moment;
use tutti_universal_sysex::universal::{NonRealTime, RealTime};
use tutti_universal_sysex::{Addressed, DeviceId, Read, Recipient, Universal};

use crate::config::Config;
use crate::errors::{Errors, Fault};
use crate::groups::Groups;
use crate::motion::{Motion, Transport, still};
use crate::registers::{Register, Registers};
use crate::support;
use crate::updates::Updates;

/// The commands a device supports.
const COMMANDS: [u8; 29] = [
    0x01, 0x02, 0x03, 0x04, 0x05, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x40, 0x42, 0x43, 0x44, 0x45, 0x46,
    0x47, 0x48, 0x49, 0x4C, 0x4D, 0x4E, 0x4F, 0x52, 0x53, 0x54, 0x7C, 0x7F,
    // MASKED WRITE is for track bitmaps, of which there are none yet.
    0x41,
];

/// The information fields a device supports: the time codes `01` to `0F`, their short forms `21`
/// to `2F`, and the rest.
const FIELDS: [u8; 43] = [
    0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x21,
    0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2A, 0x2B, 0x2C, 0x2D, 0x2E, 0x2F, 0x40, 0x41,
    0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x54, 0x56, 0x57, 0x58,
];

/// The commands of transport control and synchronization, which CONTROL DISABLE turns off (pp.17
/// and 18).
const CONTROL_COMMANDS: [u8; 16] = [
    0x01, 0x02, 0x03, 0x04, 0x05, 0x09, 0x0A, 0x0B, 0x0D, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x54,
];

/// The fields a WRITE to which is also off then: REQUESTED OFFSET, FIXED SPEED and LIFTER
/// DEFEAT.
const CONTROL_FIELDS: [u8; 3] = [0x03, 0x56, 0x57];

/// The fields a controller can write that are not time codes.
const WRITABLE: [u8; 8] = [0x41, 0x44, 0x45, 0x46, 0x54, 0x56, 0x57, 0x58];

/// The settings one command can change that the application must hear of: SELECTED TIME CODE,
/// TIME STANDARD, SELECTED TIME CODE SOURCE, FIXED SPEED and LIFTER DEFEAT.
const OUTPUTS: usize = 5;

/// STEP LENGTH at power up: half a frame (p.65).
const DEFAULT_STEP_LENGTH: U7 = U7::masked(50);

/// FIXED SPEED at power up: the medium or standard one (p.65).
const STANDARD_SPEED: U7 = U7::masked(0x40);

/// The fields that can wait to be sent: every one.
const ANSWERS: usize = FIELDS.len();

/// Something the application must do, from [`ControlledDevice::poll`].
///
/// Specification: RP-013.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Output {
    /// Send this response to the controller. An application with no way back drops it.
    Send(Payload),
    /// Send this General Information Identity Reply from the device's ID (RP-013 p.49).
    SendIdentity(IdentityReply),
    /// The controller changed this field, which the application acts on: SELECTED TIME CODE (set
    /// the position counter to it), TIME STANDARD, SELECTED TIME CODE SOURCE, FIXED SPEED or
    /// LIFTER DEFEAT.
    Setting(InformationField),
    /// Move the transport. Then say where it is with
    /// [`set_position`](ControlledDevice::set_position), or that it cannot with
    /// [`mark_failed`](ControlledDevice::mark_failed).
    Move(Motion),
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

/// A field to send.
#[derive(Clone, Copy, Debug)]
struct Answer {
    code: u8,
    /// UPDATE asked for it, so what is sent is what later changes are told from.
    updates: bool,
}

/// The responses not yet sent. Each name is listed once, so a controller that asks faster than
/// the answers are taken grows nothing.
#[derive(Debug, Default)]
struct Answers {
    fields: ArrayVec<Answer, ANSWERS>,
    unsupported: Sequence<InformationFieldName>,
}

impl Answers {
    fn add_field(&mut self, code: u8, updates: bool) {
        if let Some(answer) = self.fields.iter_mut().find(|answer| answer.code == code) {
            answer.updates |= updates;
        } else {
            // Every supported field has a place.
            let added = self.fields.try_push(Answer { code, updates });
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
    updates: Updates,
    registers: Registers,
    source: TimeCodeSource,
    user_bits: UserBits,
    transport: Transport,
    /// The motion state command an arriving process issued.
    issued: Option<Motion>,
    /// STEP LENGTH, in hundredths of a frame.
    step_length: U7,
    fixed_speed: U7,
    lifter: LifterDefeat,
    disabled: bool,
    /// The latest instant given.
    now: Instant,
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
            updates: Updates::new(),
            registers: Registers::new(config.time_standard),
            source: default_source(config),
            user_bits: UserBits {
                groups: [U4::MIN; 8],
                flags: UserBitFlags {
                    secondary_time_code: false,
                    group_flag_1: false,
                    group_flag_0: false,
                },
            },
            transport: Transport::new(Moment::wrapping(config.time_standard, 0.0), still()),
            issued: None,
            step_length: DEFAULT_STEP_LENGTH,
            fixed_speed: STANDARD_SPEED,
            lifter: LifterDefeat::NoDefeat,
            disabled: false,
            now: Instant::from_micros(0),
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

    /// Says where the transport is and how fast it moves: SELECTED TIME CODE, VELOCITY TALLY and
    /// how far the last command has got.
    ///
    /// Call it whenever either changes, and after doing what a [`Motion`] asked: a LOCATE ends,
    /// and a deferred play starts, when this says the transport has arrived and stands.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::{Config, ControlledDevice};
    /// use tutti_ump::Instant;
    /// use tutti_universal_sysex::DeviceId;
    /// use tutti_universal_sysex::machine_control::Speed;
    /// use tutti_universal_sysex::mtc::{Moment, Rate};
    ///
    /// let mut device = ControlledDevice::new(Config::new(DeviceId::new(1).unwrap()));
    /// let position = Moment::wrapping(Rate::Fps25, 250.0);
    /// device.set_position(position, Speed::PLAY, Instant::from_micros(0));
    /// ```
    pub fn set_position(&mut self, position: Moment, velocity: Speed, now: Instant) {
        self.now = now;
        let label = position.position().label;
        self.registers
            .take(Register::SELECTED, label, !self.config.time_code);
        // A deferred play behind the LOCATE in the queue was received during it, so it waits for
        // the arrival whether or not `poll` has come to it.
        if self.transport.is_locating()
            && !self.errors.is_halted()
            && matches!(
                self.queue.front(),
                Some(Ok(Command::DeferredPlay | Command::DeferredVariablePlay(_)))
            )
            && let Some(Ok(deferred)) = self.queue.pop_front()
        {
            self.carry_out(deferred);
        }
        if let Some(motion) = self.transport.moved(position, velocity) {
            self.issued = Some(motion);
        }
    }

    /// Says that the transport was moved at the device itself, by its own controls.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::{ControlledDevice, Motion};
    /// use tutti_ump::Instant;
    ///
    /// # fn stop_pressed(device: &mut ControlledDevice, now: Instant) {
    /// device.set_motion(Motion::Stop, now);
    /// # }
    /// ```
    pub fn set_motion(&mut self, motion: Motion, now: Instant) {
        self.now = now;
        match motion {
            Motion::Locate(_) | Motion::Chase => self.transport.start(motion),
            _ => self.transport.enter(motion),
        }
    }

    /// Says that the transport could not do `motion`: the MOTION CONTROL TALLY reads failure.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::{ControlledDevice, Motion};
    /// use tutti_ump::Instant;
    ///
    /// # fn no_tape(device: &mut ControlledDevice, now: Instant) {
    /// device.mark_failed(Motion::Play, now);
    /// # }
    /// ```
    pub fn mark_failed(&mut self, motion: Motion, now: Instant) {
        self.now = now;
        self.transport.fail(motion);
    }

    /// Sets the time code of the master the device follows: SELECTED MASTER CODE.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::ControlledDevice;
    /// use tutti_ump::Instant;
    /// use tutti_universal_sysex::mtc::Moment;
    ///
    /// # fn follow(device: &mut ControlledDevice, master: Moment, now: Instant) {
    /// device.set_master(master, now);
    /// # }
    /// ```
    pub fn set_master(&mut self, position: Moment, now: Instant) {
        self.now = now;
        let label = position.position().label;
        self.registers.take(Register::MASTER, label, false);
    }

    /// Sets the latest MIDI Time Code received: MIDI TIME CODE INPUT.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::ControlledDevice;
    /// use tutti_ump::Instant;
    /// use tutti_universal_sysex::mtc::Moment;
    ///
    /// # fn receive(device: &mut ControlledDevice, time_code: Moment, now: Instant) {
    /// device.set_time_code_input(time_code, now);
    /// # }
    /// ```
    pub fn set_time_code_input(&mut self, position: Moment, now: Instant) {
        self.now = now;
        let label = position.position().label;
        self.registers.take(Register::INPUT, label, false);
    }

    /// Sets the user bits last read from the selected time code source.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::ControlledDevice;
    /// use tutti_ump::Instant;
    /// use tutti_universal_sysex::machine_control::UserBits;
    ///
    /// # fn read(device: &mut ControlledDevice, bits: UserBits, now: Instant) {
    /// device.set_user_bits(bits, now);
    /// # }
    /// ```
    pub fn set_user_bits(&mut self, user_bits: UserBits, now: Instant) {
        self.now = now;
        self.user_bits = user_bits;
    }

    /// Returns when [`on_timeout`](Self::on_timeout) must be called: a field in the UPDATE list
    /// has changed and waits for the UPDATE RATE. `None` when nothing waits for time.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::{Config, ControlledDevice};
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// let device = ControlledDevice::new(Config::new(DeviceId::new(1).unwrap()));
    /// assert_eq!(device.deadline(), None);
    /// ```
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        let due = self.updates.due_at()?;
        let waits = !self.updates.is_due(self.now)
            && (0..self.updates.len()).any(|place| {
                self.updates
                    .changed(place, |code| self.current(code))
                    .is_some()
            });
        waits.then_some(due)
    }

    /// Says that the time is `now`. Then [`poll`](Self::poll).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::ControlledDevice;
    /// use tutti_ump::Instant;
    ///
    /// # fn wake(device: &mut ControlledDevice, now: Instant) {
    /// device.on_timeout(now);
    /// while let Some(output) = device.poll() {
    ///     // Do what `output` asks.
    /// }
    /// # }
    /// ```
    pub fn on_timeout(&mut self, now: Instant) {
        self.now = now;
    }

    /// Takes a message received at `now`. A message that is not for this device changes nothing.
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
    /// use tutti_ump::{Instant, sysex7};
    /// use tutti_universal_sysex::{DeviceId, read};
    ///
    /// let config = Config::new(DeviceId::new(5).unwrap()).with_command_capacity(1);
    /// let mut device = ControlledDevice::new(config);
    /// // Two commands: COMMAND ERROR RESET and MMC RESET.
    /// let bytes = [0xF0, 0x7F, 0x05, 0x06, 0x0C, 0x0D, 0xF7];
    /// let message = read(sysex7::Message::try_from(&bytes[..])?);
    /// assert_eq!(
    ///     device.receive(&message, Instant::from_micros(0)),
    ///     Err(QueueFull)
    /// );
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn receive(&mut self, message: &Read, now: Instant) -> Result<(), QueueFull> {
        self.now = now;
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
            if let Some(motion) = self.issued.take() {
                return Some(Output::Move(motion));
            }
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
        while let Some(&Answer { code, updates }) = self.answers.fields.first() {
            let Some(field) = self.current(code) else {
                self.answers.fields.remove(0);
                continue;
            };
            if response.push(&field).is_err() {
                if response.is_empty() {
                    self.answers.fields.remove(0);
                    continue;
                }
                return self.send(&response);
            }
            self.answers.fields.remove(0);
            self.sent(code);
            if updates {
                self.updates.record(long(code), self.full(long(code))?);
                self.updates.wait(self.now, self.registers.time_standard);
            }
        }
        if self.updates.is_due(self.now) {
            let mut full = false;
            for place in 0..self.updates.len() {
                let changed = self.updates.changed(place, |code| self.current(code));
                let Some((code, current, field)) = changed else {
                    continue;
                };
                if response.push(&field).is_err() {
                    // The rest goes at once, in the next message.
                    full = true;
                    break;
                }
                self.sent(code);
                self.updates.record(code, current);
            }
            if !full && !response.is_empty() {
                self.updates.wait(self.now, self.registers.time_standard);
            }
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

    /// The field `code` in full, a short code as its standard one.
    fn full(&self, code: u8) -> Option<InformationField> {
        self.current(long(code))
    }

    /// The field `code` as it is now.
    fn current(&self, code: u8) -> Option<InformationField> {
        if let Some(register) = Register::new(code) {
            return Some(self.registers.field(register, false));
        }
        if let Some(register) = Register::from_short(code) {
            return Some(self.registers.field(register, true));
        }
        Some(match code {
            0x40 => InformationField::Signature(support::signature(self.commands, self.fields)),
            0x41 => InformationField::UpdateRate(self.updates.rate),
            0x43 => {
                let mut errors = self.errors;
                InformationField::CommandError(errors.report(false))
            }
            0x44 => InformationField::CommandErrorLevel(self.errors.level),
            0x45 => InformationField::TimeStandard(self.registers.time_standard),
            0x46 => InformationField::SelectedTimeCodeSource(self.source),
            0x47 => InformationField::SelectedTimeCodeUserbits(self.user_bits),
            0x48 => {
                let deviation = self.registers.frames(Register::LOCK_DEVIATION);
                self.transport.tally(deviation)
            }
            0x49 => InformationField::VelocityTally(self.transport.velocity),
            0x54 => InformationField::StepLength(self.step_length),
            0x56 => InformationField::FixedSpeed(self.fixed_speed),
            0x57 => InformationField::LifterDefeat(self.lifter),
            0x58 => InformationField::ControlDisable(if self.disabled {
                ControlDisable::Disable
            } else {
                ControlDisable::Enable
            }),
            _ => return None,
        })
    }

    /// Records that the field `code` was sent.
    fn sent(&mut self, code: u8) {
        if code == 0x43 {
            let _ = self.errors.report(false);
        }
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
        if self.disabled && CONTROL_COMMANDS.contains(&support::code(&command)) {
            return;
        }
        match command {
            Command::Stop => self.go(Motion::Stop),
            Command::Play => self.go(Motion::Play),
            Command::FastForward => self.go(Motion::FastForward),
            Command::Rewind => self.go(Motion::Rewind),
            Command::Pause => self.go(Motion::Pause),
            Command::Eject => self.go(Motion::Eject),
            Command::VariablePlay(speed) => self.go(Motion::VariablePlay(speed)),
            Command::Search(speed) => self.go(Motion::Search(speed)),
            Command::Shuttle(speed) => self.go(Motion::Shuttle(speed)),
            Command::Step(step) => self.step(step),
            Command::DeferredPlay => {
                if let Some(motion) = self.transport.defer(None) {
                    self.ask(motion);
                }
            }
            Command::DeferredVariablePlay(speed) => {
                if let Some(motion) = self.transport.defer(Some(speed)) {
                    self.ask(motion);
                }
            }
            Command::Locate(locate) => self.locate(&command, locate),
            Command::Chase => self.chase(&command),
            Command::CommandErrorReset => {
                self.errors.resume();
                self.error_unsent = false;
            }
            Command::MmcReset => self.reset(),
            Command::Write(fields) => self.write(&command, &fields),
            Command::Read(names) => {
                for name in names.iter() {
                    if let Some(code) = self.supported(name) {
                        self.answers.add_field(code, false);
                    }
                }
            }
            Command::Update(update) => self.update(&update),
            Command::Move(Move {
                destination,
                source,
            }) => {
                if let Some([to, from]) = self.registers_of(&command, [destination, source]) {
                    self.registers.copy(to, from);
                    self.tell(to);
                }
            }
            Command::Add(sum) => self.calculate(&command, sum, false),
            Command::Subtract(difference) => self.calculate(&command, difference, true),
            Command::DropFrameAdjust(name) => {
                if let Some([register]) = self.registers_of(&command, [name]) {
                    self.registers.adjust_to_drop_frame(register);
                    self.tell(register);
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

    fn ask(&mut self, motion: Motion) {
        let pushed = self.outputs.try_push(Output::Move(motion));
        debug_assert!(pushed.is_ok(), "one command gives at most `OUTPUTS`");
    }

    /// A motion state command.
    fn go(&mut self, motion: Motion) {
        self.transport.enter(motion);
        self.ask(motion);
    }

    fn step(&mut self, step: Step) {
        let length = f64::from(self.step_length.get()) / 100.0;
        let frames = f64::from(step.count().get()) * length;
        let motion = self.transport.step(match step.direction() {
            Direction::Forward => frames,
            Direction::Reverse => -frames,
        });
        self.ask(motion);
    }

    /// LOCATE goes to the time of a register or of its own data, copied now (p.28), read at the
    /// frame rate that time names.
    fn locate(&mut self, command: &Command, locate: Locate) {
        let (frames, rate, blank) = match locate {
            Locate::Field(name) => {
                let register = Register::new(support::code(&name))
                    .filter(|register| register.is_general_purpose());
                let Some(register) = register else {
                    // The name follows the command code, the count and the sub-command.
                    let error = ErrorKind::UnsupportedFieldInCommandData;
                    self.raise(Fault::new(error, command, 3));
                    return;
                };
                let label = self.registers.get(register).label;
                (
                    self.registers.frames(register),
                    label.time_code().rate(),
                    label.is_blank(),
                )
            }
            Locate::Target(target) => (
                position_frames(target),
                target.label.time_code().rate(),
                target.label.is_blank(),
            ),
        };
        if blank {
            self.transport.refuse(MotionControlProcess::Locate);
            self.raise(Fault::new(ErrorKind::BlankTimeCode, command, 0));
            return;
        }
        let motion = Motion::Locate(Moment::wrapping(rate, frames));
        self.transport.start(motion);
        self.ask(motion);
    }

    /// CHASE needs a REQUESTED OFFSET, a position and a master's time code (p.25).
    fn chase(&mut self, command: &Command) {
        let needed = [
            Register::REQUESTED_OFFSET,
            Register::SELECTED,
            Register::MASTER,
        ];
        if needed
            .into_iter()
            .any(|register| self.registers.is_blank(register))
        {
            self.transport.refuse(MotionControlProcess::Chase);
            self.raise(Fault::new(ErrorKind::BlankTimeCode, command, 0));
            return;
        }
        self.transport.start(Motion::Chase);
        self.ask(Motion::Chase);
    }

    /// The code of `name` if the device has that field. Otherwise a RESPONSE ERROR names it.
    fn supported(&mut self, name: InformationFieldName) -> Option<u8> {
        let code = support::code(&name);
        if support::supports(self.fields, code) {
            Some(code)
        } else {
            self.answers.add_unsupported(name);
            None
        }
    }

    fn update(&mut self, update: &Update) {
        match update {
            Update::Begin(names) => {
                for name in names.iter() {
                    if let Some(code) = self.supported(name) {
                        // The first response is in full, whichever name asked (p.27).
                        self.updates.add(long(code));
                        self.answers.add_field(long(code), true);
                    }
                }
            }
            Update::End(names) => {
                for name in names.iter() {
                    match support::code(&name) {
                        0x7F => self.updates.clear(),
                        code => self.updates.remove(long(code)),
                    }
                }
            }
        }
    }

    /// The time code fields `names` of an arithmetic command, the first of them written to.
    fn registers_of<const N: usize>(
        &mut self,
        command: &Command,
        names: [InformationFieldName; N],
    ) -> Option<[Register; N]> {
        let mut registers = [Register::SELECTED; N];
        // The command code and the count come before the first name.
        for (offset, (name, register)) in (2..).zip(names.into_iter().zip(&mut registers)) {
            match Register::new(support::code(&name)) {
                Some(found) if offset > 2 || found.is_writable() => *register = found,
                _ => {
                    let error = ErrorKind::UnsupportedFieldInCommandData;
                    self.raise(Fault::new(error, command, offset));
                    return None;
                }
            }
        }
        Some(registers)
    }

    fn calculate(&mut self, command: &Command, sum: Arithmetic, subtract: bool) {
        let names = [sum.destination, sum.first, sum.second];
        if let Some([to, first, second]) = self.registers_of(command, names) {
            self.registers.add(to, first, second, subtract);
            self.tell(to);
        }
    }

    /// Tells the application that `register` changed, if it acts on it.
    fn tell(&mut self, register: Register) {
        if register == Register::SELECTED {
            let code = self.registers.get(register);
            self.setting(InformationField::TimeCode(
                TimeCodeName::SelectedTimeCode,
                code,
            ));
        }
    }

    /// Asks the application to take `setting`, in place of an earlier one of the same field.
    fn setting(&mut self, setting: InformationField) {
        let same = |output: &&mut Output| {
            matches!(output, Output::Setting(earlier)
                if support::code(earlier) == support::code(&setting))
        };
        if let Some(earlier) = self.outputs.iter_mut().find(same) {
            *earlier = Output::Setting(setting);
        } else {
            let pushed = self.outputs.try_push(Output::Setting(setting));
            debug_assert!(pushed.is_ok(), "one command gives at most `OUTPUTS`");
        }
    }

    /// WRITE: a command with a field in error changes nothing (RP-013 p.53).
    fn write(&mut self, command: &Command, fields: &Sequence<InformationField>) {
        // The command code and the count come before the first name.
        let mut before = Sequence::new();
        for field in fields.iter() {
            let code = support::code(&field);
            let writable =
                WRITABLE.contains(&code) || Register::new(code).is_some_and(Register::is_writable);
            let error = if !support::supports(self.fields, code) {
                Some(ErrorKind::WriteToUnsupportedField)
            } else if !writable {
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
            if !(self.disabled && CONTROL_FIELDS.contains(&support::code(&field))) {
                self.load(field);
            }
        }
    }

    fn load(&mut self, field: InformationField) {
        match field {
            InformationField::CommandErrorLevel(level) => self.errors.level = level,
            InformationField::UpdateRate(rate) => self.updates.rate = rate,
            InformationField::StepLength(length) => self.step_length = length,
            InformationField::FixedSpeed(speed) => {
                let standard = STANDARD_SPEED.get();
                let slowest = standard.saturating_sub(self.config.slower_speeds);
                // `7F` is the local choice, not a speed.
                let fastest = standard.saturating_add(self.config.faster_speeds).min(0x7E);
                self.fixed_speed = if speed == U7::MAX {
                    STANDARD_SPEED
                } else {
                    U7::masked(speed.get().clamp(slowest, fastest))
                };
                self.setting(InformationField::FixedSpeed(self.fixed_speed));
            }
            InformationField::LifterDefeat(lifter) => {
                self.lifter = match lifter {
                    LifterDefeat::Local => LifterDefeat::NoDefeat,
                    other => other,
                };
                self.setting(InformationField::LifterDefeat(self.lifter));
            }
            InformationField::ControlDisable(control) => {
                self.disabled = control == ControlDisable::Disable;
            }
            InformationField::TimeStandard(rate) => {
                self.registers.time_standard = rate;
                self.setting(field);
            }
            InformationField::SelectedTimeCodeSource(source) => {
                self.source = match source {
                    TimeCodeSource::Local => default_source(self.config),
                    // With no VITC, a choice that needs it falls back to LTC (p.55).
                    TimeCodeSource::Vitc | TimeCodeSource::AutoVitcLtc if !self.config.vitc => {
                        TimeCodeSource::Ltc
                    }
                    other => other,
                };
                self.setting(InformationField::SelectedTimeCodeSource(self.source));
            }
            InformationField::TimeCode(name, code) => {
                let register = Register::new(support::code(&InformationFieldName::from(name)));
                if let Some(register) = register {
                    self.registers.write(register, code);
                    self.tell(register);
                }
            }
            _ => {}
        }
    }

    /// MMC RESET: as at power up (RP-013 p.25).
    fn reset(&mut self) {
        self.groups = Groups::default();
        self.errors = Errors::new();
        self.error_unsent = false;
        self.answers = Answers::default();
        self.updates = Updates::new();
        self.registers = Registers::new(self.config.time_standard);
        self.source = default_source(self.config);
        self.transport = Transport::new(self.transport.position, self.transport.velocity);
        self.issued = None;
        self.step_length = DEFAULT_STEP_LENGTH;
        self.fixed_speed = STANDARD_SPEED;
        self.lifter = LifterDefeat::NoDefeat;
        self.disabled = false;
        self.controller_waiting = false;
        let pushed = self.outputs.try_push(Output::Reset);
        debug_assert!(pushed.is_ok(), "one command gives at most `OUTPUTS`");
    }
}

/// The standard code of `code`, which may be a time code's short one.
fn long(code: u8) -> u8 {
    Register::from_short(code).map_or(code, |_| code - 0x20)
}

/// The tape counter with no time code to read, and LTC otherwise (RP-013 p.55).
fn default_source(config: Config) -> TimeCodeSource {
    if config.time_code {
        TimeCodeSource::Ltc
    } else {
        TimeCodeSource::TapeCounter
    }
}

/// The frames from zero to `position`, negative with its sign.
fn position_frames(position: Position) -> f64 {
    let frames = position.label.time_code().frame_count() as f64
        + f64::from(position.subframes.get()) / 100.0;
    match position.label.sign() {
        Sign::Positive => frames,
        Sign::Negative => -frames,
    }
}
