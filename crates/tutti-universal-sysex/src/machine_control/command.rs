//! Commands: what a controller says to a controlled device (RP-013 pp.20 to 43).

use crate::machine_control::generator;
use crate::machine_control::mtc;
use tutti_midi1::U7;

use super::field::{EventFlags, Segment};
use super::values::{Fragment, InformationFieldName, Position, Selection, Slot, Speed, Step};
use super::{InformationField, Sequence};
use crate::device_id::{DeviceId, Recipient};

/// MASKED WRITE (`41`, RP-013 p.26): changes some bits of one byte of a bitmap
/// field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MaskedWrite {
    /// The mask-writeable field.
    pub field: InformationFieldName,
    /// The byte of the bitmap, 0 being the first after the count.
    pub byte: U7,
    /// A one marks a bit to change.
    pub mask: U7,
    /// The new bits.
    pub data: U7,
}

/// UPDATE (`43`, RP-013 pp.27 and 28).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Update {
    /// `00`: send the fields now, and again whenever they change.
    Begin(Sequence<InformationFieldName>),
    /// `01`: stop sending them; a `7F` anywhere in the list stops every update.
    End(Sequence<InformationFieldName>),
}

/// LOCATE (`44`, RP-013 pp.28 and 29).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Locate {
    /// `00`: to the time in a general purpose register, `08` to `0F`.
    Field(InformationFieldName),
    /// `01`: to the time given, which carries subframes.
    Target(Position),
}

/// ASSIGN SYSTEM MASTER (`49`, RP-013 p.30).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SystemMaster {
    /// `7F`: no device is the master.
    Nobody,
    /// The device that is.
    Device(DeviceId),
}

/// An arithmetic command's fields: `destination` takes the result of the
/// sources (RP-013 pp.32 and 33).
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
    /// Where it goes.
    pub destination: InformationFieldName,
    /// Where it comes from.
    pub source: InformationFieldName,
}

/// PROCEDURE (`50`, RP-013 pp.34 and 35).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Procedure {
    /// `00`: store these commands under the name.
    Assemble {
        /// The name.
        procedure: Slot,
        /// The commands.
        commands: Sequence<Command>,
    },
    /// `01`: delete one or all.
    Delete(Selection),
    /// `02`: choose which PROCEDURE RESPONSE reads back.
    Set(Selection),
    /// `03`: run it now.
    Execute(Slot),
}

/// EVENT (`51`, RP-013 pp.36 to 38).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// `00`: run a command when a time code stream reaches a time.
    Define {
        /// The event's name.
        event: Slot,
        /// When it triggers.
        flags: EventFlags,
        /// The stream: `01` selected time code, `02` selected master code, `06`
        /// generator time code, `07` MIDI time code input.
        trigger_source: InformationFieldName,
        /// The register holding the trigger time, `08` to `0F`.
        time: InformationFieldName,
        /// The one command it runs.
        command: Sequence<Command>,
    },
    /// `01`: delete one or all.
    Delete(Selection),
    /// `02`: choose which EVENT RESPONSE reads back.
    Set(Selection),
    /// `03`: run the event's command now.
    Test(Slot),
}

/// GROUP (`52`, RP-013 p.39). A group number is a device ID that no device has
/// as its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    /// `00`: the listed devices join the group.
    Assign {
        /// The group's number.
        group: DeviceId,
        /// The devices; `7F` in the list is the all-call.
        devices: Sequence<Recipient>,
    },
    /// `01`: the listed devices leave the group, or every group.
    DisAssign {
        /// The group, `7F` for all of them.
        group: Recipient,
        /// The devices; a `7F` in the list is every device.
        devices: Sequence<Recipient>,
    },
}

/// A command whose code the specification leaves undefined, skipped by the
/// length its code gives (RP-013 p.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReservedCommand {
    /// Its code.
    pub name: InformationFieldName,
    /// Its data, without the count byte.
    pub data: Fragment,
}

/// One Machine Control command (RP-013 pp.15 and 20 to 43).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    /// `01`: stop as soon as possible.
    Stop,
    /// `02`: play.
    Play,
    /// `03`: play, after a locate in progress completes.
    DeferredPlay,
    /// `04`.
    FastForward,
    /// `05`.
    Rewind,
    /// `06`: enter or leave record.
    RecordStrobe,
    /// `07`.
    RecordExit,
    /// `08`.
    RecordPause,
    /// `09`: stop, ready to start quickly.
    Pause,
    /// `0A`: eject the media.
    Eject,
    /// `0B`: follow the selected master code.
    Chase,
    /// `0C`.
    CommandErrorReset,
    /// `0D`.
    MmcReset,
    /// `40`: load the fields.
    ///
    /// A device ignores the rate bits written to SELECTED TIME CODE (once time code has been
    /// read) and to REQUESTED OFFSET (RP-013 Appendix B). Where such a field's number does not
    /// exist at the rate its bits name, it is read, number unchanged, at 30 frames non-drop.
    /// The other time code fields are written with their rate.
    Write(Sequence<InformationField>),
    /// `41`.
    MaskedWrite(MaskedWrite),
    /// `42`: send these fields.
    Read(Sequence<InformationFieldName>),
    /// `43`.
    Update(Update),
    /// `44`.
    Locate(Locate),
    /// `45`: play at a speed.
    VariablePlay(Speed),
    /// `46`: move at a speed with monitoring.
    Search(Speed),
    /// `47`: move at a speed.
    Shuttle(Speed),
    /// `48`: move by step lengths.
    Step(Step),
    /// `49`.
    AssignSystemMaster(SystemMaster),
    /// `4A`.
    GeneratorCommand(generator::Action),
    /// `4B`: MIDI TIME CODE COMMAND.
    MidiTimeCodeCommand(mtc::Action),
    /// `4C`.
    Move(Move),
    /// `4D`.
    Add(Arithmetic),
    /// `4E`.
    Subtract(Arithmetic),
    /// `4F`: convert the field to drop frame.
    DropFrameAdjust(InformationFieldName),
    /// `50`.
    Procedure(Procedure),
    /// `51`.
    Event(Event),
    /// `52`.
    Group(Group),
    /// `53`: a piece of a command string too long for one message.
    CommandSegment(Segment),
    /// `54`: variable play, after a locate in progress completes.
    DeferredVariablePlay(Speed),
    /// `55`.
    RecordStrobeVariable(Speed),
    /// `7C`: the controller asks for responses to be kept.
    Wait,
    /// `7F`: the controller is ready for responses again.
    Resume,
    /// A command the specification leaves undefined.
    Reserved(ReservedCommand),
}
