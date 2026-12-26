//! Commands: what a controller says to a device (RP-013 pp.20 to 43).

use crate::machine_control::generator;
use crate::machine_control::mtc;
use tutti_midi1::U7;

use super::field::{EventFlags, Register, Segment, TriggerSource};
use super::names::{CommandName, InformationFieldName};
use super::values::{Fragment, Position, Selection, Slot, Speed, Step};
use super::{InformationField, Sequence};
use crate::device_id::{DeviceId, Recipient};

/// MASKED WRITE (`41`, RP-013 p.26): changes some bits of one byte of a bitmap field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MaskedWrite {
    /// The field to change, one that allows masked writes.
    pub field: InformationFieldName,
    /// Which byte of the bitmap, 0 being the first after the count.
    pub byte: U7,
    /// The bits to change: a one marks a bit.
    pub mask: U7,
    /// The new values of those bits.
    pub data: U7,
}

/// UPDATE (`43`, RP-013 pp.27 and 28): asks to be told when fields change, or to stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Update {
    /// `00`: send these fields now, and again whenever they change.
    Begin(Sequence<InformationFieldName>),
    /// `01`: stop sending them. A `7F` anywhere in the list stops every update.
    End(Sequence<InformationFieldName>),
}

/// LOCATE (`44`, RP-013 pp.28 and 29): moves the device to a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Locate {
    /// `00`: go to the time stored in a general purpose register of the device, `08` to `0F`.
    Field(InformationFieldName),
    /// `01`: go to the time given here, which includes subframes (hundredths of a frame).
    Target(Position),
}

/// ASSIGN SYSTEM MASTER (`49`, RP-013 p.30): names the device that is the master, or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SystemMaster {
    /// `7F`: no device is the master.
    Nobody,
    /// The device that is the master.
    Device(DeviceId),
}

/// The fields of the ADD and SUBTRACT commands (RP-013 pp.32 and 33).
///
/// The device combines the two source times and stores the result in `destination`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Arithmetic {
    /// Where the result goes.
    pub destination: InformationFieldName,
    /// The first source.
    pub first: InformationFieldName,
    /// The second source.
    pub second: InformationFieldName,
}

/// MOVE (`4C`, RP-013 p.32): copies one time code field to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Move {
    /// Where the time goes.
    pub destination: InformationFieldName,
    /// Where it comes from.
    pub source: InformationFieldName,
}

/// PROCEDURE (`50`, RP-013 pp.34 and 35): a list of commands the device stores and runs by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Procedure {
    /// `00`: store these commands under the name.
    Assemble {
        /// The name.
        procedure: Slot,
        /// The commands.
        commands: Sequence<Command>,
    },
    /// `01`: delete one procedure or all of them.
    Delete(Selection),
    /// `02`: choose which procedure the PROCEDURE RESPONSE field reads back.
    Set(Selection),
    /// `03`: run the procedure now.
    Execute(Slot),
}

/// EVENT (`51`, RP-013 pp.36 to 38): a command the device runs when it reaches a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// `00`: run a command when a stream of time code reaches a time.
    Define {
        /// The event's name.
        event: Slot,
        /// When it triggers.
        flags: EventFlags,
        /// The time code to compare against: `01` selected time code, `02` selected master code,
        /// `06` generator time code, `07` MIDI time code input.
        trigger_source: TriggerSource,
        /// The register holding the trigger time, `08` to `0F`.
        time: Register,
        /// The one command to run.
        command: Sequence<Command>,
    },
    /// `01`: delete one event or all of them.
    Delete(Selection),
    /// `02`: choose which event the EVENT RESPONSE field reads back.
    Set(Selection),
    /// `03`: run the event's command now.
    Test(Slot),
}

/// GROUP (`52`, RP-013 p.39): makes devices answer to a shared group number.
///
/// A group number is a device ID that no device has as its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    /// `00`: the listed devices join the group.
    Assign {
        /// The group's number.
        group: DeviceId,
        /// The devices. A `7F` in the list is the all-call (every device).
        devices: Sequence<Recipient>,
    },
    /// `01`: the listed devices leave the group, or every group.
    Disassign {
        /// The group, or `7F` for all of them.
        group: Recipient,
        /// The devices. A `7F` in the list is every device.
        devices: Sequence<Recipient>,
    },
}

/// A command whose code the specification leaves undefined.
///
/// Reading skips it by the length its code gives (RP-013 p.6) and keeps it here.
///
/// Writing puts out the name and data as they are, with a count only for codes `40` to `77`. A name
/// that the specification does define, or data under a code that takes none, reads back as other
/// commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReservedCommand {
    /// Its code.
    pub name: CommandName,
    /// Its data, without the count byte.
    pub data: Fragment,
}

/// One Machine Control command (RP-013 pp.15 and 20 to 43).
///
/// Put commands in a [`Sequence`] to send them.
///
/// # Examples
///
/// Fast forward at twice play speed to every device:
///
/// ```
/// use tutti_universal_sysex::Recipient;
/// use tutti_universal_sysex::machine_control::{
///     Command, Direction, Mantissa, Sequence, Shift, Speed,
/// };
///
/// // 0x4000 is play speed at shift 0. Each step of shift doubles it.
/// let double = Speed::new(Direction::Forward, Shift::new(1).unwrap(), Mantissa::new(0x4000).unwrap());
/// let mut list = Sequence::new();
/// list.push(&Command::Shuttle(double)).unwrap();
/// assert_eq!(list.iter().next(), Some(Command::Shuttle(double)));
/// assert_eq!(list.payload(Recipient::AllCall).as_bytes()[3..], [0x47, 0x03, 0x09, 0x00, 0x00]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    /// `01`: stop as soon as possible.
    Stop,
    /// `02`: play.
    Play,
    /// `03`: play once a locate (a move to a time) in progress has finished.
    DeferredPlay,
    /// `04`: wind forward fast.
    FastForward,
    /// `05`: wind back fast.
    Rewind,
    /// `06`: enter or leave record.
    RecordStrobe,
    /// `07`: leave record.
    RecordExit,
    /// `08`: pause while ready to record.
    RecordPause,
    /// `09`: stop, ready to start quickly.
    Pause,
    /// `0A`: eject the tape or disk.
    Eject,
    /// `0B`: follow the position of the selected master time code.
    Chase,
    /// `0C`: clear the error halt that a command in error caused.
    CommandErrorReset,
    /// `0D`: reset the device's Machine Control state.
    MmcReset,
    /// `40`: load values into the device's fields.
    ///
    /// # Time code rates
    ///
    /// A device ignores the frame rate bits written to SELECTED TIME CODE (once time code has been
    /// read) and to REQUESTED OFFSET (RP-013 Appendix B). Where such a field's frame number does
    /// not exist at the rate its bits name, it is read at 30 frames non-drop, number unchanged. The
    /// other time code fields are written with their rate.
    Write(Sequence<InformationField>),
    /// `41`: change some bits of a field.
    MaskedWrite(MaskedWrite),
    /// `42`: send back these fields.
    Read(Sequence<InformationFieldName>),
    /// `43`: send back fields whenever they change.
    Update(Update),
    /// `44`: move to a time.
    Locate(Locate),
    /// `45`: play at a speed.
    VariablePlay(Speed),
    /// `46`: move at a speed while the audio or picture can still be heard or seen.
    Search(Speed),
    /// `47`: move at a speed.
    Shuttle(Speed),
    /// `48`: move by a number of step lengths.
    Step(Step),
    /// `49`: name the system master.
    AssignSystemMaster(SystemMaster),
    /// `4A`: control the device's time code generator.
    GeneratorCommand(generator::Action),
    /// `4B`: MIDI TIME CODE COMMAND, control the device's MIDI Time Code output.
    MidiTimeCodeCommand(mtc::Action),
    /// `4C`: copy one time code field to another.
    Move(Move),
    /// `4D`: add two time code fields.
    Add(Arithmetic),
    /// `4E`: subtract one time code field from another.
    Subtract(Arithmetic),
    /// `4F`: convert the field to drop frame (the 29.97 fps way of counting frames).
    DropFrameAdjust(InformationFieldName),
    /// `50`: store or run a list of commands.
    Procedure(Procedure),
    /// `51`: run a command when a time is reached.
    Event(Event),
    /// `52`: add devices to a group or remove them.
    Group(Group),
    /// `53`: one piece of a command list too long for one message.
    CommandSegment(Segment),
    /// `54`: variable play once a locate in progress has finished.
    DeferredVariablePlay(Speed),
    /// `55`: enter or leave record while playing at a speed.
    RecordStrobeVariable(Speed),
    /// `7C`: the controller asks the device to stop sending responses for now.
    Wait,
    /// `7F`: the controller is ready for responses again.
    Resume,
    /// A command the specification leaves undefined.
    Reserved(ReservedCommand),
}

impl Command {
    /// Returns the command's name.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{Command, CommandName, MessageType};
    ///
    /// let name = Command::Stop.name();
    /// assert_eq!(name, CommandName::STOP);
    /// assert_eq!(name.message_type(), Some(MessageType::TransportControl));
    /// ```
    #[must_use]
    pub const fn name(&self) -> CommandName {
        match *self {
            Self::Stop => CommandName::STOP,
            Self::Play => CommandName::PLAY,
            Self::DeferredPlay => CommandName::DEFERRED_PLAY,
            Self::FastForward => CommandName::FAST_FORWARD,
            Self::Rewind => CommandName::REWIND,
            Self::RecordStrobe => CommandName::RECORD_STROBE,
            Self::RecordExit => CommandName::RECORD_EXIT,
            Self::RecordPause => CommandName::RECORD_PAUSE,
            Self::Pause => CommandName::PAUSE,
            Self::Eject => CommandName::EJECT,
            Self::Chase => CommandName::CHASE,
            Self::CommandErrorReset => CommandName::COMMAND_ERROR_RESET,
            Self::MmcReset => CommandName::MMC_RESET,
            Self::Write(_) => CommandName::WRITE,
            Self::MaskedWrite(_) => CommandName::MASKED_WRITE,
            Self::Read(_) => CommandName::READ,
            Self::Update(_) => CommandName::UPDATE,
            Self::Locate(_) => CommandName::LOCATE,
            Self::VariablePlay(_) => CommandName::VARIABLE_PLAY,
            Self::Search(_) => CommandName::SEARCH,
            Self::Shuttle(_) => CommandName::SHUTTLE,
            Self::Step(_) => CommandName::STEP,
            Self::AssignSystemMaster(_) => CommandName::ASSIGN_SYSTEM_MASTER,
            Self::GeneratorCommand(_) => CommandName::GENERATOR_COMMAND,
            Self::MidiTimeCodeCommand(_) => CommandName::MIDI_TIME_CODE_COMMAND,
            Self::Move(_) => CommandName::MOVE,
            Self::Add(_) => CommandName::ADD,
            Self::Subtract(_) => CommandName::SUBTRACT,
            Self::DropFrameAdjust(_) => CommandName::DROP_FRAME_ADJUST,
            Self::Procedure(_) => CommandName::PROCEDURE,
            Self::Event(_) => CommandName::EVENT,
            Self::Group(_) => CommandName::GROUP,
            Self::CommandSegment(_) => CommandName::COMMAND_SEGMENT,
            Self::DeferredVariablePlay(_) => CommandName::DEFERRED_VARIABLE_PLAY,
            Self::RecordStrobeVariable(_) => CommandName::RECORD_STROBE_VARIABLE,
            Self::Wait => CommandName::WAIT,
            Self::Resume => CommandName::RESUME,
            Self::Reserved(command) => command.name,
        }
    }

    /// Whether this goes in a message of its own: COMMAND SEGMENT, WAIT, RESUME and, by this
    /// crate's choice, ASSIGN SYSTEM MASTER.
    pub(super) const fn goes_alone(&self) -> bool {
        matches!(
            self,
            Self::CommandSegment(_) | Self::Wait | Self::Resume | Self::AssignSystemMaster(_)
        )
    }
}
