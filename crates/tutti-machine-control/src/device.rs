//! The device: [`ControlledDevice`], what it takes and what it asks.

use alloc::collections::VecDeque;
use core::time::Duration;

use arrayvec::ArrayVec;
use tutti_midi1::U7;
use tutti_midi1::data_types::U4;
use tutti_midi1::device_inquiry::IdentityReply;
use tutti_ump::{Group, Instant, Ump};
use tutti_universal_sysex::general_information;
use tutti_universal_sysex::machine_control::{
    Arithmetic, ChaseMode, Command, CommandName, CommandString, ControlDisable, Direction,
    ErrorKind, Event, EventFlags, EventResponse, FastMode, GlobalMonitor, InformationField,
    InformationFieldName, LifterDefeat, Locate, MaskedWrite, MessageType, MotionControlProcess,
    MotionControlState, Move, Payload, PlaySpeedReference, Position, Procedure, ProcedureResponse,
    Reassembler, RecordMode, RecordMonitor, Register as TimeRegister, ResolvedPlayMode, Selection,
    Sequence, Slot, Speed, StandardTrackBitmap, Step, StopMode, Subframes, SupportBitmap,
    SystemMaster, TimeCodeName, TimeCodeSource, TimeTail, TriggerSource, Update, UserBitFlags,
    UserBits, generator, mtc,
};
use tutti_universal_sysex::mtc::{Moment, Rate};
use tutti_universal_sysex::tutti_units::Losses;
use tutti_universal_sysex::universal::{NonRealTime, RealTime};
use tutti_universal_sysex::{Addressed, DeviceId, Read, Recipient, Universal};

use crate::config::{Config, Record, TimeCodeReader};
use crate::errors::{Errors, Fault};
use crate::generate::{self, CodeGenerator, SOURCE_TIMEOUT, Source, TimeCodeOut};
use crate::groups::Groups;
use crate::motion::{Motion, Transport};
use crate::record::{RecordCommand, Recorder, Recording};
use crate::registers::{REGISTERS, Register, Registers};
use crate::stored::{self, Store};
use crate::support;
use crate::updates::Updates;

/// The commands a device supports.
const COMMANDS: [CommandName; 28] = [
    CommandName::STOP,
    CommandName::PLAY,
    CommandName::DEFERRED_PLAY,
    CommandName::FAST_FORWARD,
    CommandName::REWIND,
    CommandName::PAUSE,
    CommandName::EJECT,
    CommandName::CHASE,
    CommandName::COMMAND_ERROR_RESET,
    CommandName::MMC_RESET,
    CommandName::WRITE,
    CommandName::READ,
    CommandName::UPDATE,
    CommandName::LOCATE,
    CommandName::VARIABLE_PLAY,
    CommandName::SEARCH,
    CommandName::SHUTTLE,
    CommandName::STEP,
    CommandName::ASSIGN_SYSTEM_MASTER,
    CommandName::MOVE,
    CommandName::ADD,
    CommandName::SUBTRACT,
    CommandName::DROP_FRAME_ADJUST,
    CommandName::GROUP,
    CommandName::COMMAND_SEGMENT,
    CommandName::DEFERRED_VARIABLE_PLAY,
    CommandName::WAIT,
    CommandName::RESUME,
];

/// The time code fields a device supports, each with its short form.
const TIME_CODES: [InformationFieldName; REGISTERS] = [
    InformationFieldName::SELECTED_TIME_CODE,
    InformationFieldName::SELECTED_MASTER_CODE,
    InformationFieldName::REQUESTED_OFFSET,
    InformationFieldName::ACTUAL_OFFSET,
    InformationFieldName::LOCK_DEVIATION,
    InformationFieldName::GENERATOR_TIME_CODE,
    InformationFieldName::MIDI_TIME_CODE_INPUT,
    InformationFieldName::GP0,
    InformationFieldName::GP1,
    InformationFieldName::GP2,
    InformationFieldName::GP3,
    InformationFieldName::GP4,
    InformationFieldName::GP5,
    InformationFieldName::GP6,
    InformationFieldName::GP7,
];

/// The other information fields a device supports.
const FIELDS: [InformationFieldName; 18] = [
    InformationFieldName::SIGNATURE,
    InformationFieldName::UPDATE_RATE,
    InformationFieldName::COMMAND_ERROR,
    InformationFieldName::COMMAND_ERROR_LEVEL,
    InformationFieldName::TIME_STANDARD,
    InformationFieldName::SELECTED_TIME_CODE_SOURCE,
    InformationFieldName::SELECTED_TIME_CODE_USERBITS,
    InformationFieldName::MOTION_CONTROL_TALLY,
    InformationFieldName::VELOCITY_TALLY,
    InformationFieldName::STOP_MODE,
    InformationFieldName::FAST_MODE,
    InformationFieldName::PLAY_SPEED_REFERENCE,
    InformationFieldName::RESOLVED_PLAY_MODE,
    InformationFieldName::CHASE_MODE,
    InformationFieldName::STEP_LENGTH,
    InformationFieldName::FIXED_SPEED,
    InformationFieldName::LIFTER_DEFEAT,
    InformationFieldName::CONTROL_DISABLE,
];

/// The commands of a device with record, by its own rules or the application's.
const RECORD_COMMANDS: [CommandName; 3] = [
    CommandName::RECORD_STROBE,
    CommandName::RECORD_EXIT,
    CommandName::RECORD_PAUSE,
];

/// The commands of a device with tracks, besides [`RECORD_COMMANDS`].
const TRACK_COMMANDS: [CommandName; 2] = [
    CommandName::RECORD_STROBE_VARIABLE,
    CommandName::MASKED_WRITE,
];

/// The fields of a device with tracks.
const TRACK_FIELDS: [InformationFieldName; 9] = [
    InformationFieldName::RECORD_MODE,
    InformationFieldName::RECORD_STATUS,
    InformationFieldName::TRACK_RECORD_STATUS,
    InformationFieldName::TRACK_RECORD_READY,
    InformationFieldName::GLOBAL_MONITOR,
    InformationFieldName::RECORD_MONITOR,
    InformationFieldName::TRACK_SYNC_MONITOR,
    InformationFieldName::TRACK_INPUT_MONITOR,
    InformationFieldName::TRACK_MUTE,
];

/// The most commands one command of the controller, or one event, grows into by way of
/// procedures and events: what ends procedures that execute each other.
const EXPANSION: usize = 256;

/// The commands of a device with a generator, and of one that sends MIDI Time Code.
const GENERATOR_COMMANDS: [CommandName; 1] = [CommandName::GENERATOR_COMMAND];
const TIME_CODE_COMMANDS: [CommandName; 1] = [CommandName::MIDI_TIME_CODE_COMMAND];

/// The fields of a device with a generator.
const GENERATOR_FIELDS: [InformationFieldName; 3] = [
    InformationFieldName::GENERATOR_COMMAND_TALLY,
    InformationFieldName::GENERATOR_SET_UP,
    InformationFieldName::GENERATOR_USERBITS,
];

/// The fields of a device that sends MIDI Time Code.
const TIME_CODE_FIELDS: [InformationFieldName; 2] = [
    InformationFieldName::MIDI_TIME_CODE_COMMAND_TALLY,
    InformationFieldName::MIDI_TIME_CODE_SET_UP,
];

/// What a stream of time code was last told to be.
#[derive(Clone, Copy, Debug)]
struct Heard {
    at: Instant,
    moving: bool,
    /// The time in hundredths of a frame of `rate`.
    hundredths: i64,
    rate: Rate,
}

/// The streams of time code an application tells of: the position, the master and the MIDI Time
/// Code input.
const POSITION: usize = 0;
const MASTER: usize = 1;
const INPUT: usize = 2;

/// The settings one command can change that the application must hear of: SELECTED TIME CODE,
/// TIME STANDARD, SELECTED TIME CODE SOURCE, STOP MODE, FAST MODE, PLAY SPEED REFERENCE, FIXED
/// SPEED, LIFTER DEFEAT, RESOLVED PLAY MODE, CHASE MODE, TRACK RECORD READY, GLOBAL MONITOR,
/// RECORD MONITOR, TRACK SYNC MONITOR, TRACK INPUT MONITOR, TRACK MUTE, GENERATOR SET UP and
/// MIDI TIME CODE SET UP.
const OUTPUTS: usize = 18;

/// Room for those, and for a change of what records that arrives while they wait.
const OUTPUT_PLACES: usize = OUTPUTS + 1;

/// STEP LENGTH at power up: half a frame (p.65).
const DEFAULT_STEP_LENGTH: U7 = U7::masked(50);

/// FIXED SPEED at power up: the medium or standard one (p.65).
const STANDARD_SPEED: U7 = U7::masked(0x40);

/// The fields that can wait to be sent: every one.
/// PROCEDURE RESPONSE and EVENT RESPONSE are the last two.
const ANSWERS: usize = 2 * TIME_CODES.len()
    + FIELDS.len()
    + TRACK_FIELDS.len()
    + GENERATOR_FIELDS.len()
    + TIME_CODE_FIELDS.len()
    + 2;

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
    /// the position counter to it), TIME STANDARD, SELECTED TIME CODE SOURCE, STOP MODE (whether
    /// to monitor after a STOP), FAST MODE, PLAY SPEED REFERENCE, FIXED SPEED, LIFTER DEFEAT,
    /// RESOLVED PLAY MODE, CHASE MODE, or, with tracks, TRACK RECORD READY, GLOBAL MONITOR,
    /// RECORD MONITOR, TRACK SYNC MONITOR, TRACK INPUT MONITOR or TRACK MUTE; or GENERATOR SET
    /// UP (whose frame references are the machine's to lock to) or MIDI TIME CODE SET UP (whose
    /// mute flag says which outputs leave the time code out).
    Setting(InformationField),
    /// With [a time code output](Config::with_time_code_output): send this packet at `at`.
    TimeCode {
        /// When it is due.
        at: Instant,
        /// The packet: part of a Quarter Frame set, or of a System Exclusive message.
        packet: Ump,
    },
    /// With [tracks](Config::with_tracks): what records, rehearses or waits in record-pause has
    /// changed. Punch in and out to match.
    Record(Recording),
    /// With [record commands](Config::with_record_commands): the controller sent one. What it
    /// does is the application's.
    RecordCommand(RecordCommand),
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

/// The settings a controller chooses and the application acts on. A WRITE of `7F`, which leaves
/// the choice to the device, takes the value at power up.
#[derive(Clone, Copy, Debug)]
struct Modes {
    stop: StopMode,
    fast: FastMode,
    play_speed_reference: PlaySpeedReference,
    resolved_play: ResolvedPlayMode,
    chase: ChaseMode,
}

impl Modes {
    /// No monitoring while stopped or winding, the device's own speed, and play and chase that
    /// resolve to no frame reference.
    const AT_POWER_UP: Self = Self {
        stop: StopMode::Disabled,
        fast: FastMode::Unmonitored,
        play_speed_reference: PlaySpeedReference::Internal,
        resolved_play: ResolvedPlayMode::Normal,
        chase: ChaseMode::AbsoluteStandard,
    };
}

/// What waits for [`ControlledDevice::poll`], with whom its message was to. Whether that is this
/// device is decided when it is carried out, by the groups as they are then.
#[derive(Clone, Copy, Debug)]
struct Waiting {
    to: Recipient,
    item: Item,
}

#[derive(Clone, Copy, Debug)]
enum Item {
    Command(Command),
    /// A command in error.
    Bad(Fault),
    /// An error that stands for no command waiting: the commands it lost are already counted.
    Lost(ErrorKind),
}

/// A field to send.
#[derive(Clone, Copy, Debug)]
struct Answer {
    name: InformationFieldName,
    /// UPDATE asked for it, so what is sent is what later changes are told from.
    updates: bool,
    /// Which of the procedures or events is next, for a response field that reads all of them.
    place: usize,
}

/// The responses not yet sent. Each name is listed once, so a controller that asks faster than
/// the answers are taken grows nothing.
#[derive(Debug, Default)]
struct Answers {
    fields: ArrayVec<Answer, ANSWERS>,
    unsupported: Sequence<InformationFieldName>,
}

impl Answers {
    fn add_field(&mut self, name: InformationFieldName, updates: bool) {
        if let Some(answer) = self.fields.iter_mut().find(|answer| answer.name == name) {
            answer.updates |= updates;
            answer.place = 0;
        } else {
            // Every supported field has a place.
            let added = self.fields.try_push(Answer {
                name,
                updates,
                place: 0,
            });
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
    queue: VecDeque<Waiting>,
    /// The commands of procedures and events being run, which go before the queue.
    run: VecDeque<Command>,
    /// How many commands the one now running has grown into.
    expanded: usize,
    procedures: Store<stored::Procedure>,
    events: Store<stored::Event>,
    outputs: ArrayVec<Output, OUTPUT_PLACES>,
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
    modes: Modes,
    /// The tracks, for a device that keeps the record rules.
    recorder: Option<Recorder>,
    generator: Option<CodeGenerator>,
    time_code: Option<TimeCodeOut>,
    /// Each stream of time code, by `POSITION`, `MASTER` and `INPUT`.
    heard: [Option<Heard>; 3],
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
    /// The commands not carried out.
    losses: Losses,
}

impl ControlledDevice {
    /// Creates a device.
    ///
    /// See the [crate documentation](crate) for an example.
    #[must_use]
    pub fn new(config: Config) -> Self {
        let (record, track_commands, track_fields): (&[_], &[_], &[_]) = match config.record {
            Record::None => (&[], &[], &[]),
            Record::Commands => (&RECORD_COMMANDS, &[], &[]),
            Record::Tracks(_) => (&RECORD_COMMANDS, &TRACK_COMMANDS, &TRACK_FIELDS),
        };
        let stored = [
            (config.procedures, CommandName::PROCEDURE),
            (config.events, CommandName::EVENT),
        ];
        let commands = record
            .iter()
            .chain(track_commands)
            .chain(
                stored
                    .iter()
                    .filter(|(room, _)| *room > 0)
                    .map(|(_, name)| name),
            )
            .chain(
                config
                    .generator
                    .then_some(GENERATOR_COMMANDS)
                    .iter()
                    .flatten(),
            )
            .chain(
                config
                    .time_code_output
                    .and(Some(TIME_CODE_COMMANDS.iter()))
                    .into_iter()
                    .flatten(),
            )
            .fold(support::commands(&COMMANDS), |bitmap, &name| {
                bitmap.with_command(name)
            });
        Self {
            groups: Groups::default(),
            segments: Reassembler::new(),
            commands,
            fields: support::fields(
                TIME_CODES
                    .into_iter()
                    .flat_map(|name| [Some(name), name.short_name()])
                    .flatten()
                    .chain(FIELDS)
                    .chain(track_fields.iter().copied())
                    .chain(
                        (config.procedures > 0).then_some(InformationFieldName::PROCEDURE_RESPONSE),
                    )
                    .chain((config.events > 0).then_some(InformationFieldName::EVENT_RESPONSE))
                    .chain(
                        config
                            .generator
                            .then_some(GENERATOR_FIELDS)
                            .into_iter()
                            .flatten(),
                    )
                    .chain(
                        config
                            .time_code_output
                            .and(Some(TIME_CODE_FIELDS))
                            .into_iter()
                            .flatten(),
                    ),
            ),
            queue: VecDeque::with_capacity(config.command_capacity.saturating_add(1)),
            run: VecDeque::with_capacity(EXPANSION),
            expanded: 0,
            procedures: Store::new(config.procedures),
            events: Store::new(config.events),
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
            transport: Transport::new(Moment::wrapping(config.time_standard, 0.0), Speed::STOPPED),
            issued: None,
            step_length: DEFAULT_STEP_LENGTH,
            fixed_speed: STANDARD_SPEED,
            lifter: LifterDefeat::NoDefeat,
            modes: Modes::AT_POWER_UP,
            recorder: recorder(config),
            generator: config.generator.then(CodeGenerator::new),
            time_code: config.time_code_output.map(TimeCodeOut::new),
            heard: [None; 3],
            disabled: false,
            now: Instant::from_micros(0),
            identity_asked: false,
            controller_waiting: false,
            handshake: None,
            wait_sent: false,
            system_master: false,
            losses: Losses::ZERO,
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

    /// Returns how many commands were not carried out, since [`new`](Self::new): each one in
    /// error (unsupported, bad data, a blank time code, a group past the capacity), each thrown
    /// away in an error halt, and those of a message refused with [`QueueFull`]. They are
    /// counted as [`refused`](Losses::refused).
    ///
    /// Commands for other devices and those CONTROL DISABLE ignores are not losses.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::{Config, ControlledDevice};
    /// use tutti_universal_sysex::DeviceId;
    ///
    /// let device = ControlledDevice::new(Config::new(DeviceId::new(1).unwrap()));
    /// assert_eq!(device.losses().refused, 0);
    /// ```
    #[must_use]
    pub const fn losses(&self) -> Losses {
        self.losses
    }

    /// Whether `position` is another time than the stream was last told to be at.
    fn has_moved(&self, stream: usize, position: Moment) -> bool {
        self.heard[stream].is_some_and(|heard| heard.hundredths != hundredths_of(position))
    }

    /// Loads the time a stream of time code has reached, and runs the events it passes. A stream
    /// with no `playing` of its own plays when it moves a second or less at once.
    fn load_stream(
        &mut self,
        stream: usize,
        source: TriggerSource,
        position: Moment,
        no_time_code: bool,
        moving: bool,
        playing: Option<bool>,
    ) {
        let register = match stream {
            POSITION => Register::SELECTED,
            MASTER => Register::MASTER,
            _ => Register::INPUT,
        };
        let label = position.position().label;
        self.registers.load_position(register, label, no_time_code);
        let to = hundredths_of(position);
        // A first reading reaches its own time alone.
        let from = self.heard[stream].map_or(to - 1, |heard| heard.hundredths);
        self.heard[stream] = Some(Heard {
            at: self.now,
            moving,
            hundredths: to,
            rate: position.rate,
        });
        self.trigger(source, (from, to), position.rate, playing);
    }

    /// Runs the events of `source` that its time, gone from `from` to `to`, has now reached.
    fn trigger(
        &mut self,
        source: TriggerSource,
        (from, to): (i64, i64),
        rate: Rate,
        playing: Option<bool>,
    ) {
        let day = i64::from(rate.frames_per_day()) * 100;
        let ahead = (to - from).rem_euclid(day);
        let second = i64::from(rate.labels_per_second()) * 100;
        let playing = playing.unwrap_or(ahead.min(day - ahead) <= second);
        if self.run.is_empty() {
            self.expanded = 0;
        }
        let mut lost = 0;
        let run = &mut self.run;
        let expanded = &mut self.expanded;
        self.events.retain(|event| {
            if event.source != source || !event.is_reached(from, to, day, playing) {
                return true;
            }
            if !expand(run, expanded, event.command, false) {
                lost += 1;
            }
            event.flags.keep
        });
        self.count_refused(lost);
    }

    fn count_refused(&mut self, commands: usize) {
        self.losses += Losses::refused(u64::try_from(commands).unwrap_or(u64::MAX));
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
        let tape = self.config.time_code.is_none();
        let playing = matches!(
            self.transport.state(),
            MotionControlState::Play | MotionControlState::VariablePlay
        ) && !velocity.is_stopped();
        let source = TriggerSource::SelectedTimeCode;
        let moving = !velocity.is_stopped();
        self.load_stream(POSITION, source, position, tape, moving, Some(playing));
        // A deferred play behind the LOCATE in the queue was received during it, so it waits for
        // the arrival whether or not `poll` has come to it.
        if self.transport.is_locating() && !self.errors.is_halted() {
            let deferred = |command: &Command| {
                matches!(
                    command,
                    Command::DeferredPlay | Command::DeferredVariablePlay(_)
                )
            };
            if let Some(&command) = self.run.front() {
                if deferred(&command) {
                    self.run.pop_front();
                    self.carry_out(command);
                }
            } else if let Some(&Waiting {
                to,
                item: Item::Command(command),
            }) = self.queue.front()
                && deferred(&command)
                && self.is_addressed(to)
            {
                self.queue.pop_front();
                self.carry_out(command);
            }
        }
        if let Some(motion) = self.transport.update_position(position, velocity) {
            self.change_record(|recorder| recorder.follow(motion));
            self.issued = Some(motion);
        }
        self.jam_from(InformationFieldName::SELECTED_TIME_CODE);
        self.advance();
    }

    /// Says whether the transport's play is locked to its frame reference. A device whose
    /// RESOLVED PLAY MODE is free resolve tallies a PLAY as not yet resolved until this says it
    /// is, and again after each new motion command.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::ControlledDevice;
    /// use tutti_ump::Instant;
    ///
    /// # fn locked(device: &mut ControlledDevice, now: Instant) {
    /// device.set_resolved(true, now);
    /// # }
    /// ```
    pub fn set_resolved(&mut self, resolved: bool, now: Instant) {
        self.now = now;
        self.transport.resolved = resolved;
    }

    /// Says whether the generator's external frame reference is gone, which its command tally
    /// flags.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_machine_control::ControlledDevice;
    /// use tutti_ump::Instant;
    ///
    /// # fn sync_lost(device: &mut ControlledDevice, now: Instant) {
    /// device.set_frame_reference_lost(true, now);
    /// # }
    /// ```
    pub fn set_frame_reference_lost(&mut self, lost: bool, now: Instant) {
        self.now = now;
        if let Some(generator) = &mut self.generator {
            generator.frame_sync_lost = lost;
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
        self.change_record(|recorder| recorder.follow(motion));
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
        let source = TriggerSource::SelectedMasterCode;
        let moving = self.has_moved(MASTER, position);
        self.load_stream(MASTER, source, position, false, moving, None);
        self.jam_from(InformationFieldName::SELECTED_MASTER_CODE);
        self.advance();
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
        let source = TriggerSource::MidiTimeCodeInput;
        let moving = self.has_moved(INPUT, position);
        self.load_stream(INPUT, source, position, false, moving, None);
        self.advance();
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
        self.advance();
    }

    /// Returns when [`on_timeout`](Self::on_timeout) must be called: a field in the UPDATE list
    /// has changed and waits for the UPDATE RATE, more MIDI Time Code is due, the generator
    /// reaches an event, or a time code source has said nothing for so long that it counts as
    /// stopped. `None` when nothing waits for time.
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
        let time_code = self.time_code.as_ref().and_then(TimeCodeOut::deadline);
        [
            self.update_deadline(),
            time_code,
            self.source_deadline(),
            self.event_deadline(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn update_deadline(&self) -> Option<Instant> {
        let due = self.updates.due_at()?;
        let running = self
            .generator
            .is_some_and(|generator| generator.is_running());
        let waits = !self.updates.is_due(self.now)
            && (0..self.updates.len()).any(|place| {
                (running
                    && self.updates.name(place) == Some(InformationFieldName::GENERATOR_TIME_CODE))
                    || self
                        .updates
                        .changed(place, |name| self.current_field(name))
                        .is_some()
            });
        waits.then_some(due)
    }

    /// When the source that copy/jam or the MIDI Time Code follows counts as gone.
    fn source_deadline(&self) -> Option<Instant> {
        let jamming = self
            .generator
            .filter(CodeGenerator::awaits_source)
            .map(|generator| generator.set_up.source);
        let following = self
            .time_code
            .as_ref()
            .filter(|out| out.is_following())
            .map(|out| out.set_up.source);
        let master = InformationFieldName::SELECTED_MASTER_CODE;
        let input = InformationFieldName::MIDI_TIME_CODE_INPUT;
        [
            (jamming, MASTER, master),
            (following, MASTER, master),
            (following, INPUT, input),
        ]
        .into_iter()
        .filter(|&(source, _, stream_of)| source == Some(stream_of))
        .filter_map(|(_, stream, _)| {
            let heard = self.heard[stream].filter(|heard| heard.moving)?;
            heard.at.checked_add(SOURCE_TIMEOUT)
        })
        .min()
    }

    /// When the running generator reaches the next of the events set on its time.
    fn event_deadline(&self) -> Option<Instant> {
        let generator = self.generator.filter(CodeGenerator::is_running)?;
        let rate = self
            .registers
            .get(Register::GENERATOR)
            .label
            .time_code()
            .rate();
        let now = generator.position(rate, self.now)?;
        let day = i64::from(rate.frames_per_day()) * 100;
        let ahead = self
            .events
            .items()
            .iter()
            .filter(|event| event.source == TriggerSource::GeneratorTimeCode)
            .map(|event| (event.time.to_hundredths() - now).rem_euclid(day))
            .filter(|&ahead| ahead > 0)
            .min()?;
        let seconds = ahead as f64 / 100.0 / generator.speed(rate);
        // A microsecond past, so that the time has been reached.
        self.now
            .checked_add(Duration::from_secs_f64(seconds) + Duration::from_micros(1))
    }

    /// Takes the time of `source`, if it is what copy/jam copies.
    fn jam_from(&mut self, source: InformationFieldName) {
        let stream = if source == InformationFieldName::SELECTED_MASTER_CODE {
            MASTER
        } else {
            POSITION
        };
        let now = self.now;
        let Some(heard) = self.heard[stream] else {
            return;
        };
        let Some(generator) = &mut self.generator else {
            return;
        };
        if !generator.is_jamming() || generator.set_up.source != source {
            return;
        }
        if heard.moving && now.saturating_duration_since(heard.at) < SOURCE_TIMEOUT {
            generator.jam(heard.hundredths, now);
            self.show_generator();
        } else {
            self.lose_source(now);
        }
    }

    /// The copy/jam source stopped or went at `when`.
    fn lose_source(&mut self, when: Instant) {
        let rate = self
            .registers
            .get(Register::GENERATOR)
            .label
            .time_code()
            .rate();
        let shown = self
            .generator
            .as_mut()
            .and_then(|generator| generator.lose_source(rate, when));
        if let Some(hundredths) = shown {
            let position = Position::from_hundredths(hundredths, rate);
            self.registers.show(Register::GENERATOR, position.into());
        }
    }

    /// Brings the generator and the MIDI Time Code up to now.
    fn advance(&mut self) {
        let now = self.now;
        // A master that says nothing is gone. The position is told when it changes.
        let master = InformationFieldName::SELECTED_MASTER_CODE;
        let gone = self
            .generator
            .filter(|generator| generator.awaits_source() && generator.set_up.source == master)
            .and_then(|_| self.heard[MASTER])
            .and_then(|heard| heard.at.checked_add(SOURCE_TIMEOUT))
            .filter(|&gone| gone <= now);
        if let Some(gone) = gone {
            self.lose_source(gone);
        }
        // A source that has said nothing for so long stands.
        for heard in self.heard.iter_mut().skip(MASTER).flatten() {
            if now.saturating_duration_since(heard.at) >= SOURCE_TIMEOUT {
                heard.moving = false;
            }
        }
        self.show_generator();
        let Some(out) = &self.time_code else {
            return;
        };
        let Some(source) = self.time_code_source(out.set_up.source) else {
            return;
        };
        let user_bits = match (&self.generator, out.set_up.source) {
            (Some(generator), InformationFieldName::GENERATOR_TIME_CODE) => generator.user_bits,
            _ => self.user_bits,
        };
        if let Some(out) = &mut self.time_code {
            out.advance(source, user_bits, now);
        }
    }

    /// GENERATOR TIME CODE is what the generator shows now (p.46), and passes the events set
    /// on it.
    fn show_generator(&mut self) {
        let rate = self
            .registers
            .get(Register::GENERATOR)
            .label
            .time_code()
            .rate();
        let now = self.now;
        let Some(hundredths) = self
            .generator
            .and_then(|generator| generator.position(rate, now))
        else {
            return;
        };
        let position = Position::from_hundredths(hundredths, rate);
        self.registers.show(Register::GENERATOR, position.into());
        let Some(generator) = &mut self.generator else {
            return;
        };
        let from = core::mem::replace(&mut generator.shown, hundredths);
        let source = TriggerSource::GeneratorTimeCode;
        self.trigger(source, (from, hundredths), rate, Some(true));
    }

    /// Where the source of the MIDI Time Code is, or `None` while it has no time.
    fn time_code_source(&self, source: InformationFieldName) -> Option<Source> {
        let register = Register::new(source)?;
        let code = self.registers.get(register);
        let stream = match source {
            InformationFieldName::SELECTED_TIME_CODE => POSITION,
            InformationFieldName::SELECTED_MASTER_CODE => MASTER,
            InformationFieldName::MIDI_TIME_CODE_INPUT => INPUT,
            _ => {
                let generator = self.generator?;
                let rate = code.label.time_code().rate();
                let ratio = if generator.is_running() { 1.0 } else { 0.0 };
                return Some(Source {
                    seconds: seconds_of(generator.shown, rate),
                    rate,
                    ratio,
                });
            }
        };
        let heard = self.heard[stream]?;
        let since = self.now.saturating_duration_since(heard.at);
        let ratio = if stream == POSITION {
            self.transport.velocity.to_ratio()
        } else if heard.moving && since < SOURCE_TIMEOUT {
            1.0
        } else {
            0.0
        };
        let seconds = seconds_of(heard.hundredths, heard.rate) + ratio * since.as_secs_f64();
        Some(Source {
            seconds: seconds.max(0.0),
            rate: heard.rate,
            ratio,
        })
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
        self.advance();
    }

    /// Takes a message received at `now`. A message that is not for this device changes nothing.
    ///
    /// WAIT and RESUME act at once. Every other command waits for [`poll`](Self::poll). A message
    /// to a group that only a waiting GROUP command would put the device in takes room too.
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
        self.advance();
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
        let (to, commands) = match message {
            Read::Universal(Addressed {
                device_id,
                message: Universal::RealTime(RealTime::MachineControl(commands)),
            }) => (*device_id, commands.commands()),
            Read::MachineControlErrors {
                device_id,
                commands,
            } => (*device_id, CommandString::iter(commands)),
            _ => return Ok(()),
        };
        if !self.may_be_addressed(to) {
            return Ok(());
        }
        // Groups change only as commands are carried out, never here.
        let addressed = self.is_addressed(to);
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
                        let item = match command {
                            Ok(command @ (Command::Wait | Command::Resume)) => {
                                if addressed {
                                    self.controller_waiting = command == Command::Wait;
                                }
                                continue;
                            }
                            Ok(command) => Item::Command(command),
                            Err(error) => Item::Bad(Fault::from(error)),
                        };
                        self.queue.push_back(Waiting { to, item });
                    }
                } else {
                    self.count_refused(incoming);
                }
            }
            Err(_) => segment_lost = true,
        }
        if !fits {
            self.queue_fault(to, ErrorKind::ReceiveBufferOverflow);
        }
        if segment_lost {
            self.count_refused(1);
            self.queue_fault(to, ErrorKind::Segmentation);
        }
        // More than half full: ask the controller to hold on until the queue is empty.
        if self.queue.len() > self.config.command_capacity / 2 && !self.wait_sent {
            self.wait_sent = true;
            self.handshake = Some(InformationField::Wait);
        }
        if fits { Ok(()) } else { Err(QueueFull) }
    }

    /// Whether a message to `to` is for this device as it is now: to every device, to its ID, or
    /// to a group it is in.
    fn is_addressed(&self, to: Recipient) -> bool {
        match to {
            Recipient::AllCall => true,
            Recipient::Device(to) => to == self.config.id || self.groups.contains(to),
        }
    }

    /// Whether a message to `to` may be for this device when its commands are carried out: it is
    /// now, or a GROUP command that waits would put the device in the group.
    fn may_be_addressed(&self, to: Recipient) -> bool {
        let Recipient::Device(group) = to else {
            return true;
        };
        self.is_addressed(to)
            || self.queue.iter().any(|waiting| {
                matches!(waiting.item, Item::Command(command @ Command::Group(_))
                    if Groups::default()
                        .after(&command, self.config.id, usize::MAX)
                        .is_some_and(|joined| joined.contains(group)))
            })
    }

    fn queue_fault(&mut self, to: Recipient, error: ErrorKind) {
        if self.queue.len() <= self.config.command_capacity {
            let item = Item::Lost(error);
            self.queue.push_back(Waiting { to, item });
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
            if let Some((at, packet)) = self.time_code.as_mut().and_then(TimeCodeOut::poll) {
                return Some(Output::TimeCode { at, packet });
            }
            if let Some(command) = self.run.pop_front() {
                if self.is_discarded(&Item::Command(command)) {
                    self.count_refused(1);
                } else {
                    self.carry_out(command);
                }
                continue;
            }
            let Waiting { to, item } = self.queue.pop_front()?;
            if !self.is_addressed(to) {
                continue;
            }
            self.expanded = 0;
            if self.is_discarded(&item) {
                if !matches!(item, Item::Lost(_)) {
                    self.count_refused(1);
                }
                continue;
            }
            match item {
                Item::Command(command) => self.carry_out(command),
                Item::Bad(fault) => self.refuse_command(fault),
                Item::Lost(error) => self.record_error(Fault::without_command(error)),
            }
        }
    }

    /// An error halt discards everything up to a reset.
    fn is_discarded(&self, item: &Item) -> bool {
        let resets = matches!(
            item,
            Item::Command(Command::CommandErrorReset | Command::MmcReset)
        );
        self.errors.is_halted() && !resets
    }

    /// The next response: its own handshake first, and nothing else while the controller waits.
    fn next_send(&mut self) -> Option<Output> {
        if core::mem::take(&mut self.identity_asked)
            && let Some(reply) = self.config.identity
        {
            return Some(Output::SendIdentity(reply));
        }
        let idle = self.queue.is_empty() && self.run.is_empty();
        if self.handshake.is_none() && self.wait_sent && idle {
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
        while let Some(&Answer {
            name,
            updates,
            place,
        }) = self.answers.fields.first()
        {
            let Some(field) = self.field_at(name, place) else {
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
            if self.has_more(name, place + 1) {
                if let Some(answer) = self.answers.fields.first_mut() {
                    answer.place += 1;
                }
                continue;
            }
            self.answers.fields.remove(0);
            self.mark_sent(name);
            if updates {
                let standard = name.standard_name();
                self.updates.record(standard, self.current_field(standard)?);
                self.updates.wait(self.now, self.registers.time_standard);
            }
        }
        if self.updates.is_due(self.now) {
            let mut full = false;
            for place in 0..self.updates.len() {
                let changed = self.updates.changed(place, |name| self.current_field(name));
                let Some((name, current, field)) = changed else {
                    continue;
                };
                if response.push(&field).is_err() {
                    // The rest goes at once, in the next message.
                    full = true;
                    break;
                }
                self.mark_sent(name);
                self.updates.record(name, current);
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

    /// The field `name` as it is now: for a response field that reads all of the procedures or
    /// events, the one at `place`.
    fn field_at(&self, name: InformationFieldName, place: usize) -> Option<InformationField> {
        Some(match name {
            InformationFieldName::PROCEDURE_RESPONSE if self.config.procedures > 0 => {
                let chosen = self.procedures.chosen_at(place);
                InformationField::ProcedureResponse(
                    chosen.map_or(ProcedureResponse::Invalid, stored::Procedure::response),
                )
            }
            InformationFieldName::EVENT_RESPONSE if self.config.events > 0 => {
                let chosen = self.events.chosen_at(place);
                InformationField::EventResponse(
                    chosen.map_or(EventResponse::Invalid, stored::Event::response),
                )
            }
            _ => return self.current_field(name),
        })
    }

    fn has_more(&self, name: InformationFieldName, place: usize) -> bool {
        match name {
            InformationFieldName::PROCEDURE_RESPONSE => self.procedures.chosen_at(place).is_some(),
            InformationFieldName::EVENT_RESPONSE => self.events.chosen_at(place).is_some(),
            _ => false,
        }
    }

    /// The field `name` as it is now.
    fn current_field(&self, name: InformationFieldName) -> Option<InformationField> {
        if let Some(register) = Register::new(name) {
            return Some(self.registers.field(register, false));
        }
        if let Some(register) = Register::from_short(name) {
            return Some(self.registers.field(register, true));
        }
        Some(match name {
            InformationFieldName::SIGNATURE => {
                InformationField::Signature(support::signature(self.commands, self.fields))
            }
            InformationFieldName::UPDATE_RATE => InformationField::UpdateRate(self.updates.rate),
            InformationFieldName::COMMAND_ERROR => {
                let mut errors = self.errors;
                InformationField::CommandError(errors.report(false))
            }
            InformationFieldName::COMMAND_ERROR_LEVEL => {
                InformationField::CommandErrorLevel(self.errors.level)
            }
            InformationFieldName::TIME_STANDARD => {
                InformationField::TimeStandard(self.registers.time_standard)
            }
            InformationFieldName::SELECTED_TIME_CODE_SOURCE => {
                InformationField::SelectedTimeCodeSource(self.source)
            }
            InformationFieldName::SELECTED_TIME_CODE_USERBITS => {
                InformationField::SelectedTimeCodeUserbits(self.user_bits)
            }
            InformationFieldName::MOTION_CONTROL_TALLY => {
                let deviation = self.registers.frames(Register::LOCK_DEVIATION);
                let free_resolve = self.modes.resolved_play == ResolvedPlayMode::FreeResolve;
                self.transport.tally(deviation, free_resolve)
            }
            InformationFieldName::VELOCITY_TALLY => {
                InformationField::VelocityTally(self.transport.velocity)
            }
            InformationFieldName::STOP_MODE => InformationField::StopMode(self.modes.stop),
            InformationFieldName::FAST_MODE => InformationField::FastMode(self.modes.fast),
            InformationFieldName::PLAY_SPEED_REFERENCE => {
                InformationField::PlaySpeedReference(self.modes.play_speed_reference)
            }
            InformationFieldName::RESOLVED_PLAY_MODE => {
                InformationField::ResolvedPlayMode(self.modes.resolved_play)
            }
            InformationFieldName::CHASE_MODE => InformationField::ChaseMode(self.modes.chase),
            InformationFieldName::STEP_LENGTH => InformationField::StepLength(self.step_length),
            InformationFieldName::FIXED_SPEED => InformationField::FixedSpeed(self.fixed_speed),
            InformationFieldName::LIFTER_DEFEAT => InformationField::LifterDefeat(self.lifter),
            InformationFieldName::CONTROL_DISABLE => {
                InformationField::ControlDisable(if self.disabled {
                    ControlDisable::Disable
                } else {
                    ControlDisable::Enable
                })
            }
            InformationFieldName::PROCEDURE_RESPONSE | InformationFieldName::EVENT_RESPONSE => {
                return self.field_at(name, 0);
            }
            InformationFieldName::GENERATOR_COMMAND_TALLY => {
                InformationField::GeneratorCommandTally(self.generator?.tally())
            }
            InformationFieldName::GENERATOR_SET_UP => {
                InformationField::GeneratorSetUp(self.generator?.set_up)
            }
            InformationFieldName::GENERATOR_USERBITS => {
                InformationField::GeneratorUserBits(self.generator?.user_bits)
            }
            InformationFieldName::MIDI_TIME_CODE_COMMAND_TALLY => {
                InformationField::MtcCommandTally(self.time_code.as_ref()?.tally())
            }
            InformationFieldName::MIDI_TIME_CODE_SET_UP => {
                InformationField::MtcSetUp(self.time_code.as_ref()?.set_up)
            }
            _ => return self.track_field(name),
        })
    }

    /// The field `name` of the tracks, as it is now.
    fn track_field(&self, name: InformationFieldName) -> Option<InformationField> {
        let recorder = self.recorder.as_ref()?;
        Some(match name {
            InformationFieldName::RECORD_MODE => InformationField::RecordMode(recorder.mode),
            InformationFieldName::RECORD_STATUS => {
                InformationField::RecordStatus(recorder.status())
            }
            InformationFieldName::TRACK_RECORD_STATUS => {
                InformationField::TrackRecordStatus(recorder.recording().tracks)
            }
            InformationFieldName::TRACK_RECORD_READY => {
                InformationField::TrackRecordReady(recorder.ready)
            }
            InformationFieldName::GLOBAL_MONITOR => {
                InformationField::GlobalMonitor(recorder.global_monitor)
            }
            InformationFieldName::RECORD_MONITOR => {
                InformationField::RecordMonitor(recorder.record_monitor)
            }
            InformationFieldName::TRACK_SYNC_MONITOR => {
                InformationField::TrackSyncMonitor(recorder.sync_monitor)
            }
            InformationFieldName::TRACK_INPUT_MONITOR => {
                InformationField::TrackInputMonitor(recorder.input_monitor)
            }
            InformationFieldName::TRACK_MUTE => InformationField::TrackMute(recorder.mute),
            _ => return None,
        })
    }

    /// Records that the field `name` was sent.
    fn mark_sent(&mut self, name: InformationFieldName) {
        if name == InformationFieldName::COMMAND_ERROR {
            let _ = self.errors.report(false);
        }
    }

    fn record_error(&mut self, fault: Fault) {
        if self.errors.record(fault) {
            self.error_unsent = true;
        }
    }

    /// A command that is not carried out for `fault`.
    fn refuse_command(&mut self, fault: Fault) {
        self.count_refused(1);
        self.record_error(fault);
    }

    fn carry_out(&mut self, command: Command) {
        let name = command.name();
        if !self.commands.supports_command(name) {
            self.refuse_command(Fault::new(ErrorKind::UnsupportedCommand, &command, 0));
            return;
        }
        if self.disabled && is_control(name.message_type()) {
            return;
        }
        match command {
            Command::Stop => self.command_motion(Motion::Stop),
            Command::Play => self.command_motion(Motion::Play),
            Command::FastForward => self.command_motion(Motion::FastForward),
            Command::Rewind => self.command_motion(Motion::Rewind),
            Command::Pause => self.command_motion(Motion::Pause),
            Command::Eject => self.command_motion(Motion::Eject),
            Command::VariablePlay(speed) => self.command_motion(Motion::VariablePlay(speed)),
            Command::Search(speed) => self.command_motion(Motion::Search(speed)),
            Command::Shuttle(speed) => self.command_motion(Motion::Shuttle(speed)),
            Command::Step(step) => self.step(step),
            Command::RecordStrobe => self.record_strobe(Motion::Play),
            Command::RecordStrobeVariable(speed) => {
                self.record_strobe(Motion::VariablePlay(speed));
            }
            Command::RecordExit => {
                self.hand_over(RecordCommand::Exit);
                self.change_record(Recorder::exit);
            }
            Command::RecordPause => {
                self.hand_over(RecordCommand::Pause);
                // Only from a PAUSE (RP-013 p.23).
                if self.transport.state() == MotionControlState::Pause {
                    self.change_record(Recorder::pause_record);
                }
            }
            Command::MaskedWrite(write) => self.masked_write(write),
            Command::DeferredPlay => {
                if let Some(motion) = self.transport.defer(None) {
                    self.change_record(|recorder| recorder.follow(motion));
                    self.request_motion(motion);
                }
            }
            Command::DeferredVariablePlay(speed) => {
                if let Some(motion) = self.transport.defer(Some(speed)) {
                    self.change_record(|recorder| recorder.follow(motion));
                    self.request_motion(motion);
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
                    if let Some(name) = self.supported(name) {
                        self.answers.add_field(name, false);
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
                    self.notify_setting(to);
                }
            }
            Command::Add(sum) => self.calculate(&command, sum, false),
            Command::Subtract(difference) => self.calculate(&command, difference, true),
            Command::DropFrameAdjust(name) => {
                if let Some([register]) = self.registers_of(&command, [name]) {
                    self.registers.adjust_to_drop_frame(register);
                    self.notify_setting(register);
                }
            }
            Command::AssignSystemMaster(master) => {
                self.system_master = master == SystemMaster::Device(self.config.id);
            }
            Command::Group(_) => self.apply_group(&command),
            Command::GeneratorCommand(action) => self.generator_command(action),
            Command::MidiTimeCodeCommand(action) => {
                if let Some(out) = &mut self.time_code {
                    match action {
                        mtc::Action::Off => out.off(),
                        mtc::Action::Follow => out.follow(),
                    }
                    self.advance();
                }
            }
            Command::Procedure(procedure) => self.procedure(&command, procedure),
            Command::Event(event) => self.event(&command, event),
            // WAIT, RESUME and COMMAND SEGMENT are taken in as they arrive.
            _ => {}
        }
    }

    /// Why the device cannot run `command`, which a procedure or an event is to hold (pp.34
    /// and 36).
    fn implementation_error(&self, command: &Command) -> Option<ErrorKind> {
        if !self.commands.supports_command(command.name()) {
            return Some(ErrorKind::UnsupportedCommand);
        }
        let unsupported = |name| !self.fields.supports(name);
        match command {
            Command::Read(names) | Command::Update(Update::Begin(names)) => names
                .iter()
                .any(unsupported)
                .then_some(ErrorKind::UnsupportedFieldInProcedure),
            Command::Write(fields) => fields.iter().find_map(|field| {
                if unsupported(field.name()) {
                    Some(ErrorKind::WriteToUnsupportedField)
                } else {
                    (!field.name().is_writable()).then_some(ErrorKind::WriteToReadOnlyField)
                }
            }),
            _ => None,
        }
    }

    fn generator_command(&mut self, action: generator::Action) {
        self.show_generator();
        let now = self.now;
        let Some(generator) = &mut self.generator else {
            return;
        };
        match action {
            generator::Action::Stop => generator.stop(),
            generator::Action::Run => generator.run(now),
            generator::Action::CopyJam => {
                generator.copy_jam(now);
                let source = generator.set_up.source;
                // A source that is moving is taken at once.
                let stream = if source == InformationFieldName::SELECTED_MASTER_CODE {
                    MASTER
                } else {
                    POSITION
                };
                if self.heard[stream].is_some_and(|heard| heard.moving) {
                    self.jam_from(source);
                }
            }
        }
        self.advance();
    }

    fn undefined_procedure(&mut self, command: &Command) {
        self.refuse_command(Fault::new(ErrorKind::UndefinedProcedure, command, 0));
    }

    fn procedure(&mut self, command: &Command, procedure: Procedure) {
        match procedure {
            Procedure::Assemble {
                procedure: name,
                commands,
            } => {
                // An earlier definition goes first (p.34).
                self.procedures.remove(name);
                for inner in commands.iter() {
                    if let Some(kind) = self.implementation_error(&inner) {
                        self.refuse_command(Fault::new(kind, &inner, 0).in_procedure());
                        return;
                    }
                }
                let item = stored::Procedure { name, commands };
                let response = InformationField::ProcedureResponse(item.response());
                if !fits(&response) || !self.procedures.define(item) {
                    let error = ErrorKind::ProcedureBufferOverflow;
                    self.refuse_command(Fault::new(error, command, 0));
                }
            }
            Procedure::Delete(selection) => {
                if self.procedures.has(selection) {
                    self.procedures.delete(selection);
                } else {
                    self.undefined_procedure(command);
                }
            }
            Procedure::Set(selection) => {
                self.procedures.chosen = Some(selection);
                if !self.procedures.has(selection) {
                    self.undefined_procedure(command);
                }
            }
            Procedure::Execute(name) => {
                let Some(&stored::Procedure { commands, .. }) = self.procedures.get(name) else {
                    self.undefined_procedure(command);
                    return;
                };
                if !expand(&mut self.run, &mut self.expanded, commands, true) {
                    let error = ErrorKind::ProcedureBufferOverflow;
                    self.refuse_command(Fault::new(error, command, 0));
                }
            }
        }
    }

    fn undefined_event(&mut self, command: &Command) {
        self.refuse_command(Fault::new(ErrorKind::UndefinedEvent, command, 0));
    }

    fn event(&mut self, command: &Command, event: Event) {
        match event {
            Event::Define {
                event: name,
                flags,
                trigger_source,
                time,
                command: inner,
            } => self.define_event(command, name, flags, trigger_source, time, inner),
            Event::Delete(selection) => {
                if self.events.has(selection) {
                    self.events.delete(selection);
                } else {
                    self.undefined_event(command);
                }
            }
            Event::Set(selection) => {
                self.events.chosen = Some(selection);
                if !self.events.has(selection) {
                    self.undefined_event(command);
                }
            }
            Event::Test(name) => {
                let Some(&stored::Event { command: inner, .. }) = self.events.get(name) else {
                    self.undefined_event(command);
                    return;
                };
                if !expand(&mut self.run, &mut self.expanded, inner, true) {
                    self.refuse_command(Fault::new(ErrorKind::EventBufferOverflow, command, 0));
                }
            }
        }
    }

    fn define_event(
        &mut self,
        command: &Command,
        name: Slot,
        flags: EventFlags,
        source: TriggerSource,
        time: TimeRegister,
        inner: Sequence<Command>,
    ) {
        // An earlier definition goes first (p.36).
        self.events.remove(name);
        for inner_command in inner.iter() {
            if let Some(kind) = self.implementation_error(&inner_command) {
                self.refuse_command(Fault::new(kind, &inner_command, 0).in_event());
                return;
            }
        }
        if source == TriggerSource::GeneratorTimeCode && self.generator.is_none() {
            let error = ErrorKind::EventTriggerUnavailable;
            self.refuse_command(Fault::new(error, command, 0));
            return;
        }
        let Some(register) = Register::new(InformationFieldName::from(time)) else {
            return;
        };
        let code = self.registers.get(register);
        if code.label.is_blank() {
            self.refuse_command(Fault::new(ErrorKind::BlankTimeCode, command, 0));
            return;
        }
        let subframes = match code.tail {
            TimeTail::Subframes(subframes) => subframes,
            TimeTail::Status(_) => Subframes::ZERO,
        };
        let item = stored::Event {
            name,
            flags,
            source,
            time: Position {
                label: code.label,
                subframes,
            },
            command: inner,
        };
        let response = InformationField::EventResponse(item.response());
        if !fits(&response) || !self.events.define(item) {
            self.refuse_command(Fault::new(ErrorKind::EventBufferOverflow, command, 0));
        }
    }

    fn apply_group(&mut self, command: &Command) {
        match self
            .groups
            .after(command, self.config.id, self.config.groups)
        {
            Some(groups) => self.groups = groups,
            // No byte of the command is at fault (RP-013 p.52).
            None => self.refuse_command(Fault::new(
                ErrorKind::GroupBufferOverflow,
                command,
                U7::MAX.get(),
            )),
        }
    }

    fn request_motion(&mut self, motion: Motion) {
        let pushed = self.outputs.try_push(Output::Move(motion));
        debug_assert!(pushed.is_ok(), "one command gives at most `OUTPUTS`");
    }

    /// A motion state command.
    fn command_motion(&mut self, motion: Motion) {
        self.change_record(|recorder| recorder.follow(motion));
        self.transport.enter(motion);
        self.request_motion(motion);
    }

    fn step(&mut self, step: Step) {
        let length = f64::from(self.step_length.get()) / 100.0;
        let frames = f64::from(step.count().get()) * length;
        let motion = self.transport.step(match step.direction() {
            Direction::Forward => frames,
            Direction::Reverse => -frames,
        });
        self.change_record(|recorder| recorder.follow(motion));
        self.request_motion(motion);
    }

    /// Hands a record command to an application with rules of its own.
    fn hand_over(&mut self, command: RecordCommand) {
        if self.config.record == Record::Commands {
            let pushed = self.outputs.try_push(Output::RecordCommand(command));
            debug_assert!(pushed.is_ok(), "one command gives at most `OUTPUTS`");
        }
    }

    /// Changes what records, and says so if it did. An earlier change not yet taken gives way.
    fn change_record(&mut self, change: impl FnOnce(&mut Recorder)) {
        let Some(recorder) = &mut self.recorder else {
            return;
        };
        let before = recorder.recording();
        change(recorder);
        let after = recorder.recording();
        if before == after {
            return;
        }
        let same = |output: &&mut Output| matches!(output, Output::Record(_));
        if let Some(earlier) = self.outputs.iter_mut().find(same) {
            *earlier = Output::Record(after);
        } else {
            let pushed = self.outputs.try_push(Output::Record(after));
            debug_assert!(pushed.is_ok(), "one command gives at most `OUTPUTS`");
        }
    }

    /// RECORD STROBE, and with a VARIABLE PLAY `motion` RECORD STROBE VARIABLE. It is taken in
    /// play, and from a complete stop or record-pause, which it leaves with `motion` (p.22).
    fn record_strobe(&mut self, motion: Motion) {
        self.hand_over(RecordCommand::Strobe);
        let Some(recorder) = &self.recorder else {
            return;
        };
        let playing = matches!(
            self.transport.state(),
            MotionControlState::Play | MotionControlState::VariablePlay
        );
        if !playing {
            if !recorder.is_record_paused() && !self.transport.is_completely_stopped() {
                return;
            }
            self.transport.enter(motion);
            self.request_motion(motion);
        }
        self.change_record(Recorder::strobe);
    }

    /// MASKED WRITE: the codec takes it for a track bitmap alone.
    fn masked_write(&mut self, write: MaskedWrite) {
        let Some(recorder) = &self.recorder else {
            return;
        };
        if self.disabled && is_control(write.field.message_type()) {
            return;
        }
        let changed =
            |bitmap: StandardTrackBitmap| bitmap.masked(write.byte, write.mask, write.data);
        let field = match write.field {
            InformationFieldName::TRACK_RECORD_READY => {
                InformationField::TrackRecordReady(changed(recorder.ready))
            }
            InformationFieldName::TRACK_SYNC_MONITOR => {
                InformationField::TrackSyncMonitor(changed(recorder.sync_monitor))
            }
            InformationFieldName::TRACK_INPUT_MONITOR => {
                InformationField::TrackInputMonitor(changed(recorder.input_monitor))
            }
            InformationFieldName::TRACK_MUTE => InformationField::TrackMute(changed(recorder.mute)),
            _ => return,
        };
        self.load(field);
    }

    /// LOCATE goes to the time of a register or of its own data, copied now (p.28), read at the
    /// frame rate that time names.
    fn locate(&mut self, command: &Command, locate: Locate) {
        let (frames, rate, blank) = match locate {
            Locate::Field(name) => {
                let register = Register::new(name).filter(|register| register.is_general_purpose());
                let Some(register) = register else {
                    // The name follows the command code, the count and the sub-command.
                    let error = ErrorKind::UnsupportedFieldInCommandData;
                    self.refuse_command(Fault::new(error, command, 3));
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
                target.to_hundredths() as f64 / 100.0,
                target.label.time_code().rate(),
                target.label.is_blank(),
            ),
        };
        if blank {
            self.transport
                .mark_process_failed(MotionControlProcess::Locate);
            self.refuse_command(Fault::new(ErrorKind::BlankTimeCode, command, 0));
            return;
        }
        let motion = Motion::Locate(Moment::wrapping(rate, frames));
        self.change_record(|recorder| recorder.follow(motion));
        self.transport.start(motion);
        self.request_motion(motion);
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
            self.transport
                .mark_process_failed(MotionControlProcess::Chase);
            self.refuse_command(Fault::new(ErrorKind::BlankTimeCode, command, 0));
            return;
        }
        self.change_record(|recorder| recorder.follow(Motion::Chase));
        self.transport.start(Motion::Chase);
        self.request_motion(Motion::Chase);
    }

    /// `name` if the device has that field. Otherwise a RESPONSE ERROR names it.
    fn supported(&mut self, name: InformationFieldName) -> Option<InformationFieldName> {
        if self.fields.supports(name) {
            Some(name)
        } else {
            self.answers.add_unsupported(name);
            None
        }
    }

    fn update(&mut self, update: &Update) {
        match update {
            Update::Begin(names) => {
                for name in names.iter() {
                    if let Some(name) = self.supported(name) {
                        // The first response is in full, whichever name asked (p.27).
                        let standard = name.standard_name();
                        self.updates.add(standard);
                        self.answers.add_field(standard, true);
                    }
                }
            }
            Update::End(names) => {
                for name in names.iter() {
                    match name {
                        InformationFieldName::ALL => self.updates.clear(),
                        name => self.updates.remove(name.standard_name()),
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
            match Register::new(name) {
                Some(found) if offset > 2 || name.is_writable() => *register = found,
                _ => {
                    let error = ErrorKind::UnsupportedFieldInCommandData;
                    self.refuse_command(Fault::new(error, command, offset));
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
            self.notify_setting(to);
        }
    }

    /// Tells the application that `register` changed, if it acts on it.
    fn notify_setting(&mut self, register: Register) {
        if register == Register::GENERATOR {
            let written = self.registers.get(register).to_hundredths();
            if let Some(generator) = &mut self.generator {
                generator.written(written, self.now);
            }
        }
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
                if earlier.name() == setting.name())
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
            let name = field.name();
            let error = if !self.fields.supports(name) {
                Some(ErrorKind::WriteToUnsupportedField)
            } else if !name.is_writable() {
                Some(ErrorKind::WriteToReadOnlyField)
            } else if !has_source(&field) {
                Some(ErrorKind::UnsupportedFieldInFieldData)
            } else {
                None
            };
            if let Some(error) = error {
                let offset = u8::try_from(2 + before.as_slice().len()).unwrap_or(U7::MAX.get());
                self.refuse_command(Fault::new(error, command, offset));
                return;
            }
            let _ = before.push(&field);
        }
        for field in fields.iter() {
            let name = field.name();
            // CONTROL DISABLE itself can always be written (p.66).
            let off = self.disabled
                && name != InformationFieldName::CONTROL_DISABLE
                && is_control(name.message_type());
            if !off {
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
            InformationField::StopMode(mode) => {
                self.modes.stop = match mode {
                    StopMode::Local => Modes::AT_POWER_UP.stop,
                    other => other,
                };
                self.setting(InformationField::StopMode(self.modes.stop));
            }
            InformationField::FastMode(mode) => {
                self.modes.fast = match mode {
                    FastMode::Local => Modes::AT_POWER_UP.fast,
                    other => other,
                };
                self.setting(InformationField::FastMode(self.modes.fast));
            }
            InformationField::PlaySpeedReference(reference) => {
                self.modes.play_speed_reference = match reference {
                    PlaySpeedReference::Local => Modes::AT_POWER_UP.play_speed_reference,
                    other => other,
                };
                let reference = self.modes.play_speed_reference;
                self.setting(InformationField::PlaySpeedReference(reference));
            }
            InformationField::ResolvedPlayMode(mode) => {
                self.modes.resolved_play = match mode {
                    ResolvedPlayMode::Local => Modes::AT_POWER_UP.resolved_play,
                    other => other,
                };
                self.setting(InformationField::ResolvedPlayMode(self.modes.resolved_play));
            }
            InformationField::ChaseMode(mode) => {
                self.modes.chase = match mode {
                    ChaseMode::Local => Modes::AT_POWER_UP.chase,
                    other => other,
                };
                self.setting(InformationField::ChaseMode(self.modes.chase));
            }
            InformationField::RecordMode(_)
            | InformationField::TrackRecordReady(_)
            | InformationField::GlobalMonitor(_)
            | InformationField::RecordMonitor(_)
            | InformationField::TrackSyncMonitor(_)
            | InformationField::TrackInputMonitor(_)
            | InformationField::TrackMute(_) => self.load_tracks(field),
            InformationField::GeneratorSetUp(set_up) => {
                let chosen = CodeGenerator::chosen(set_up);
                if let (Some(generator), Some(set_up)) = (&mut self.generator, chosen) {
                    generator.set_up = set_up;
                    self.setting(InformationField::GeneratorSetUp(set_up));
                }
            }
            InformationField::GeneratorUserBits(user_bits) => {
                if let Some(generator) = &mut self.generator {
                    generator.user_bits = user_bits;
                    self.advance();
                }
            }
            InformationField::MtcSetUp(set_up) => {
                let chosen = TimeCodeOut::chosen(set_up);
                if let (Some(out), Some(set_up)) = (&mut self.time_code, chosen) {
                    out.set_up = set_up;
                    self.setting(InformationField::MtcSetUp(set_up));
                    self.advance();
                }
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
                    TimeCodeSource::Vitc | TimeCodeSource::AutoVitcLtc
                        if self.config.time_code != Some(TimeCodeReader::LtcAndVitc) =>
                    {
                        TimeCodeSource::Ltc
                    }
                    other => other,
                };
                self.setting(InformationField::SelectedTimeCodeSource(self.source));
            }
            InformationField::TimeCode(name, code) => {
                let register = Register::new(InformationFieldName::from(name));
                if let Some(register) = register {
                    // What a running generator shows is brought up first, and it counts on
                    // from what was written.
                    self.show_generator();
                    self.registers.write(register, code);
                    self.notify_setting(register);
                }
            }
            _ => {}
        }
    }

    /// WRITE of a field of the tracks. None of them starts or ends a recording (p.62).
    fn load_tracks(&mut self, field: InformationField) {
        let repro = self.config.repro_playback;
        let Some(recorder) = &mut self.recorder else {
            return;
        };
        let setting = match field {
            InformationField::RecordMode(mode) => {
                recorder.mode = match mode {
                    RecordMode::Local => RecordMode::Disabled,
                    other => other,
                };
                return;
            }
            InformationField::GlobalMonitor(monitor) => {
                recorder.global_monitor = match monitor {
                    GlobalMonitor::Local => GlobalMonitor::PlaybackSynchronous,
                    GlobalMonitor::PlaybackRepro if !repro => GlobalMonitor::PlaybackSynchronous,
                    other => other,
                };
                InformationField::GlobalMonitor(recorder.global_monitor)
            }
            InformationField::RecordMonitor(monitor) => {
                recorder.record_monitor = match monitor {
                    RecordMonitor::Local => RecordMonitor::RecordOnly,
                    other => other,
                };
                InformationField::RecordMonitor(recorder.record_monitor)
            }
            InformationField::TrackRecordReady(tracks) => {
                recorder.ready = recorder.has(tracks);
                InformationField::TrackRecordReady(recorder.ready)
            }
            InformationField::TrackSyncMonitor(tracks) => {
                recorder.sync_monitor = recorder.has(tracks);
                InformationField::TrackSyncMonitor(recorder.sync_monitor)
            }
            InformationField::TrackInputMonitor(tracks) => {
                recorder.input_monitor = recorder.has(tracks);
                InformationField::TrackInputMonitor(recorder.input_monitor)
            }
            InformationField::TrackMute(tracks) => {
                recorder.mute = recorder.has(tracks);
                InformationField::TrackMute(recorder.mute)
            }
            _ => return,
        };
        self.setting(setting);
    }

    /// MMC RESET: as at power up (RP-013 p.25).
    fn reset(&mut self) {
        self.groups = Groups::default();
        self.errors = Errors::new();
        self.error_unsent = false;
        self.answers = Answers::default();
        self.run.clear();
        self.procedures.delete(Selection::All);
        self.procedures.chosen = None;
        self.events.delete(Selection::All);
        self.events.chosen = None;
        self.updates = Updates::new();
        self.registers = Registers::new(self.config.time_standard);
        self.source = default_source(self.config);
        self.transport = Transport::new(self.transport.position, self.transport.velocity);
        self.issued = None;
        self.step_length = DEFAULT_STEP_LENGTH;
        self.fixed_speed = STANDARD_SPEED;
        self.lifter = LifterDefeat::NoDefeat;
        self.modes = Modes::AT_POWER_UP;
        self.recorder = recorder(self.config);
        self.generator = self.config.generator.then(CodeGenerator::new);
        if let Some(out) = &mut self.time_code {
            out.off();
            out.set_up = TimeCodeOut::new(Group::MIN).set_up;
        }
        self.disabled = false;
        self.controller_waiting = false;
        let pushed = self.outputs.try_push(Output::Reset);
        debug_assert!(pushed.is_ok(), "one command gives at most `OUTPUTS`");
    }
}

/// Puts `commands` to run, ahead of what runs now or after it. Returns `false`, and puts none,
/// past what one command may grow into.
fn expand(
    run: &mut VecDeque<Command>,
    expanded: &mut usize,
    commands: Sequence<Command>,
    ahead: bool,
) -> bool {
    let count = commands.iter().count();
    if *expanded + count > EXPANSION || run.len() + count > EXPANSION {
        return false;
    }
    *expanded += count;
    if ahead {
        // Each goes to the front, so the last of them first.
        for place in (0..count).rev() {
            if let Some(command) = commands.iter().nth(place) {
                run.push_front(command);
            }
        }
    } else {
        run.extend(commands.iter());
    }
    true
}

/// Whether one response message can carry `field`.
fn fits(field: &InformationField) -> bool {
    Sequence::new().push(field).is_ok()
}

fn recorder(config: Config) -> Option<Recorder> {
    match config.record {
        Record::Tracks(tracks) => Some(Recorder::new(tracks)),
        Record::None | Record::Commands => None,
    }
}

/// Whether the time code source a set up field names is one.
fn has_source(field: &InformationField) -> bool {
    match *field {
        InformationField::GeneratorSetUp(set_up) => CodeGenerator::chosen(set_up).is_some(),
        InformationField::MtcSetUp(set_up) => TimeCodeOut::chosen(set_up).is_some(),
        _ => true,
    }
}

/// The time of `position` in hundredths of a frame, to the nearest.
fn hundredths_of(position: Moment) -> i64 {
    // The cast truncates a count of 0 or more.
    (position.frames * 100.0 + 0.5) as i64
}

/// The seconds of time code that `hundredths` of a frame of `rate` are.
fn seconds_of(hundredths: i64, rate: Rate) -> f64 {
    hundredths as f64 / 100.0 / generate::frames_per_second(rate)
}

/// Whether CONTROL DISABLE turns off what has this type (p.66).
fn is_control(kind: Option<MessageType>) -> bool {
    matches!(
        kind,
        Some(MessageType::TransportControl | MessageType::Synchronization)
    )
}

/// The tape counter with no time code to read, and LTC otherwise (RP-013 p.55).
fn default_source(config: Config) -> TimeCodeSource {
    if config.time_code.is_some() {
        TimeCodeSource::Ltc
    } else {
        TimeCodeSource::TapeCounter
    }
}
