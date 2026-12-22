//! Information fields: what a MIDI Machine Control response carries and a WRITE
//! loads (RP-013 pp.44 to 74).

use crate::machine_control::generator;
use crate::machine_control::mtc;
use tutti_midi_derive::WireEnum;
use tutti_midi1::U7;
use tutti_units::Unit;

use crate::bits::Bits;

use super::values::{
    Fragment, InformationFieldName, Position, SegmentBytes, Slot, Speed, StandardShortTimeCode,
    StandardTimeCode, StandardTrackBitmap, UserBits,
};
use super::{BytesError, Command, Sequence};

/// The time code fields of five bytes (names `01` to `0F`, RP-013 pp.44 to 47);
/// the short form of each is its name plus `20`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum TimeCodeName {
    /// `01`, read/write.
    #[wire(0x01)]
    SelectedTimeCode,
    /// `02`, read only.
    #[wire(0x02)]
    SelectedMasterCode,
    /// `03`, read/write.
    #[wire(0x03)]
    RequestedOffset,
    /// `04`, read only.
    #[wire(0x04)]
    ActualOffset,
    /// `05`, read only.
    #[wire(0x05)]
    LockDeviation,
    /// `06`, read/write.
    #[wire(0x06)]
    GeneratorTimeCode,
    /// `07`, read only.
    #[wire(0x07)]
    MidiTimeCodeInput,
    /// `08`: general purpose register 0, the locate point.
    #[wire(0x08)]
    Gp0,
    /// `09`: general purpose register 1.
    #[wire(0x09)]
    Gp1,
    /// `0A`: general purpose register 2.
    #[wire(0x0A)]
    Gp2,
    /// `0B`: general purpose register 3.
    #[wire(0x0B)]
    Gp3,
    /// `0C`: general purpose register 4.
    #[wire(0x0C)]
    Gp4,
    /// `0D`: general purpose register 5.
    #[wire(0x0D)]
    Gp5,
    /// `0E`: general purpose register 6.
    #[wire(0x0E)]
    Gp6,
    /// `0F`: general purpose register 7.
    #[wire(0x0F)]
    Gp7,
}

impl From<TimeCodeName> for InformationFieldName {
    fn from(name: TimeCodeName) -> Self {
        InformationFieldName::base(U7::masked(name.get())).expect("a time code name is 01 to 7F")
    }
}

/// Success of a motion state (`aaa` of the tally's status byte, RP-013 pp.56 and 57).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum McsSuccess {
    /// `000`: transition in progress.
    #[wire(0)]
    InTransition,
    /// `001`: completely stopped, motion achieved, resolved, ejected or step completed.
    #[wire(1)]
    Achieved,
    /// `010`: failure.
    #[wire(2)]
    Failure,
    /// `011`: motion deduced, not commanded (STOP, FAST FORWARD, REWIND, PLAY).
    #[wire(3)]
    Deduced,
    /// `100`: STEP in progress.
    #[wire(4)]
    StepInProgress,
    /// `101`: playing but not resolved.
    #[wire(5)]
    NotResolved,
}

/// Success of a motion process (`bbb` of the tally's status byte, RP-013 p.57).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum McpSuccess {
    /// `000`: actively locating, or chasing in play.
    #[wire(0)]
    Active,
    /// `001`: locate complete, or synchronized.
    #[wire(1)]
    Complete,
    /// `010`: failure.
    #[wire(2)]
    Failure,
    /// `100`: locating with DEFERRED PLAY pending, or chasing in non-play mode.
    #[wire(4)]
    DeferredPlayPending,
    /// `110`: locating with DEFERRED VARIABLE PLAY pending, or parked in a chase.
    #[wire(6)]
    DeferredVariablePlayPending,
}

/// The motion control state a tally names (RP-013 p.56).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum MotionControlState {
    /// `01`.
    #[wire(0x01)]
    Stop,
    /// `02`.
    #[wire(0x02)]
    Play,
    /// `04`.
    #[wire(0x04)]
    FastForward,
    /// `05`.
    #[wire(0x05)]
    Rewind,
    /// `09`.
    #[wire(0x09)]
    Pause,
    /// `0A`.
    #[wire(0x0A)]
    Eject,
    /// `45`.
    #[wire(0x45)]
    VariablePlay,
    /// `46`.
    #[wire(0x46)]
    Search,
    /// `47`.
    #[wire(0x47)]
    Shuttle,
    /// `48`.
    #[wire(0x48)]
    Step,
}

/// The motion control process a tally names (RP-013 p.56).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum MotionControlProcess {
    /// `0B`.
    #[wire(0x0B)]
    Chase,
    /// `44`.
    #[wire(0x44)]
    Locate,
    /// `7F`: no process is active.
    #[wire(0x7F)]
    None,
}

/// MOTION CONTROL TALLY (`48`, RP-013 pp.56 and 57).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MotionControlTally {
    /// The most recently activated state.
    pub state: MotionControlState,
    /// The most recently activated process.
    pub process: MotionControlProcess,
    /// How the state fared.
    pub state_success: McsSuccess,
    /// How the process fared.
    pub process_success: McpSuccess,
}

/// SELECTED TIME CODE SOURCE (`46`, RP-013 p.55).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum TimeCodeSource {
    /// `00`: longitudinal time code.
    #[wire(0x00)]
    Ltc,
    /// `01`: vertical interval time code.
    #[wire(0x01)]
    Vitc,
    /// `02`: the tape counter.
    #[wire(0x02)]
    TapeCounter,
    /// `04`: VITC or LTC, whichever is there.
    #[wire(0x04)]
    AutoVitcLtc,
    /// `7F`: as defined locally (write only).
    #[wire(0x7F)]
    Local,
}

/// STOP MODE (`4A`, RP-013 p.58).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum StopMode {
    /// `00`: no monitoring.
    #[wire(0x00)]
    Disabled,
    /// `01`: monitoring.
    #[wire(0x01)]
    Enabled,
    /// `7F`: as defined locally (write only).
    #[wire(0x7F)]
    Local,
}

/// FAST MODE (`4B`, RP-013 p.59).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum FastMode {
    /// `00`: maximum velocity, no monitoring.
    #[wire(0x00)]
    Unmonitored,
    /// `01`: the highest velocity that still monitors.
    #[wire(0x01)]
    Monitored,
    /// `7F`: as defined locally (write only).
    #[wire(0x7F)]
    Local,
}

/// RECORD MODE (`4C`, RP-013 p.60).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum RecordMode {
    /// `00`.
    #[wire(0x00)]
    Disabled,
    /// `01`: ATR record, VTR insert.
    #[wire(0x01)]
    Insert,
    /// `02`: ATR record, VTR assemble.
    #[wire(0x02)]
    Assemble,
    /// `04`.
    #[wire(0x04)]
    Rehearse,
    /// `05`: ATR record, VTR crash or full record.
    #[wire(0x05)]
    CrashRecord,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// The activity of RECORD STATUS (`aaaa`, RP-013 p.61).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum RecordActivity {
    /// `0`.
    #[wire(0)]
    None,
    /// `1`: ATR recording, VTR insert recording.
    #[wire(1)]
    Recording,
    /// `2`: VTR assemble recording.
    #[wire(2)]
    Assembling,
    /// `4`.
    #[wire(4)]
    Rehearsing,
    /// `5`: VTR crash or full record.
    #[wire(5)]
    CrashRecording,
    /// `6`.
    #[wire(6)]
    RecordPause,
}

/// RECORD STATUS (`4D`, RP-013 p.61).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RecordStatus {
    /// What is recording or rehearsing.
    pub activity: RecordActivity,
    /// `b`: local record inhibit.
    pub record_inhibited: bool,
    /// `c`: local rehearse inhibit.
    pub rehearse_inhibited: bool,
    /// `d`: no track is active (valid when the activity is not `None`).
    pub no_tracks_active: bool,
}

/// GLOBAL MONITOR (`50`, RP-013 p.62).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum GlobalMonitor {
    /// `00`: synchronous playback.
    #[wire(0x00)]
    PlaybackSynchronous,
    /// `01`: input, full.
    #[wire(0x01)]
    Input,
    /// `02`: repro playback.
    #[wire(0x02)]
    PlaybackRepro,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// RECORD MONITOR (`51`, RP-013 p.63).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum RecordMonitor {
    /// `00`.
    #[wire(0x00)]
    RecordOnly,
    /// `01`.
    #[wire(0x01)]
    RecordOrNonPlay,
    /// `02`.
    #[wire(0x02)]
    RecordOrRecordReady,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// PLAY SPEED REFERENCE (`55`, RP-013 p.65).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum PlaySpeedReference {
    /// `00`.
    #[wire(0x00)]
    Internal,
    /// `01`.
    #[wire(0x01)]
    External,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// LIFTER DEFEAT (`57`, RP-013 p.66).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum LifterDefeat {
    /// `00`: lifters work.
    #[wire(0x00)]
    NoDefeat,
    /// `01`: lifters defeated.
    #[wire(0x01)]
    Defeat,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// CONTROL DISABLE (`58`, RP-013 p.66).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ControlDisable {
    /// `00`: control enabled.
    #[wire(0x00)]
    Enable,
    /// `01`: transport control and synchronization commands ignored.
    #[wire(0x01)]
    Disable,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// RESOLVED PLAY MODE (`59`, RP-013 p.67).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ResolvedPlayMode {
    /// `00`.
    #[wire(0x00)]
    Normal,
    /// `01`.
    #[wire(0x01)]
    FreeResolve,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// CHASE MODE (`5A`, RP-013 p.67).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ChaseMode {
    /// `00`.
    #[wire(0x00)]
    AbsoluteStandard,
    /// `01`.
    #[wire(0x01)]
    AbsoluteResolve,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// The success level of a generator or MIDI time code command
/// (RP-013 pp.68 and 69).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum CommandSuccess {
    /// `000`.
    #[wire(0)]
    InTransition,
    /// `001`.
    #[wire(1)]
    Successful,
    /// `010`.
    #[wire(2)]
    Failure,
}

/// VITC INSERT ENABLE (`63`, RP-013 p.72).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VitcInsertEnable {
    /// `00` disable, `01` enable, `7F` as selected locally.
    pub control: U7,
    /// The first horizontal line, `7F` as selected locally.
    pub first_line: U7,
    /// The second, non-adjacent line, `7F` as selected locally.
    pub second_line: U7,
}

/// The flags of an event (RP-013 p.36): when it triggers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EventFlags {
    /// Which direction of motion triggers it.
    pub direction: EventDirection,
    /// `a`: trigger at any speed, as soon as the time is reached or passed.
    pub all_speeds: bool,
    /// `k`: keep the event after it triggers.
    pub keep: bool,
}

/// The direction modes of an event (`dd`, RP-013 p.36).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum EventDirection {
    /// `00`: forward only.
    #[wire(0)]
    Forward,
    /// `01`: reverse only.
    #[wire(1)]
    Reverse,
    /// `10`: either.
    #[wire(2)]
    Either,
}

/// EVENT RESPONSE (`61`, RP-013 p.71).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventResponse {
    /// `7F`: no event is set.
    Invalid,
    /// An event as defined.
    Event {
        /// Its name.
        event: Slot,
        /// When it triggers.
        flags: EventFlags,
        /// The time code stream it triggers against: `01`, `02`, `06` or `07`.
        trigger_source: InformationFieldName,
        /// The trigger time.
        time: Position,
        /// The command it runs.
        command: Sequence<Command>,
    },
}

/// PROCEDURE RESPONSE (`60`, RP-013 p.71).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProcedureResponse {
    /// `7F`: no procedure is set.
    Invalid,
    /// A procedure as assembled.
    Procedure {
        /// Its name.
        procedure: Slot,
        /// Its commands.
        commands: Sequence<Command>,
    },
}

/// Where a segment sits in its string (RP-013 p.5): the `f` bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum SegmentPlace {
    /// `0`: a later segment.
    #[wire(0)]
    Later,
    /// `1`: the first segment.
    #[wire(1)]
    First,
}

/// The count of segments still to come in a string, `0` to `63`: six bits;
/// the last segment carries `0` (RP-013 pp.5, 40 and 73).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 6))]
pub struct SegmentCount(u8);

/// One segment of a longer command or response string (RP-013 pp.5, 40 and 73).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Segment {
    place: SegmentPlace,
    remaining: SegmentCount,
    bytes: SegmentBytes,
}

impl Segment {
    /// The segment `bytes` at `place` in its string, with `remaining`
    /// segments still to come (the last is `0`).
    #[must_use]
    pub const fn new(place: SegmentPlace, remaining: SegmentCount, bytes: SegmentBytes) -> Self {
        Self {
            place,
            remaining,
            bytes,
        }
    }

    /// Whether this is the first segment of its string.
    #[must_use]
    pub const fn place(&self) -> SegmentPlace {
        self.place
    }

    /// The segments still to come; the last is `0`.
    #[must_use]
    pub const fn remaining(&self) -> SegmentCount {
        self.remaining
    }

    /// This segment's bytes, which need not end on a message boundary.
    #[must_use]
    pub const fn bytes(&self) -> &SegmentBytes {
        &self.bytes
    }
}

/// The error codes of COMMAND ERROR (RP-013 pp.52 and 53). `01` to `09` are
/// major errors, `20` to `26` immediate operational ones, `40` to `63` implementation
/// ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ErrorKind {
    /// `01`: receive buffer overflow.
    #[wire(0x01)]
    ReceiveBufferOverflow,
    /// `02`: the Sysex ends or a status byte comes off a message boundary.
    #[wire(0x02)]
    CommandSysexLength,
    /// `03`: a command's count disagrees with the Sysex length.
    #[wire(0x03)]
    CommandCount,
    /// `04`: a field's count disagrees with the Sysex length during WRITE.
    #[wire(0x04)]
    FieldCountDuringWrite,
    /// `05`: a group named `7F`.
    #[wire(0x05)]
    IllegalGroupName,
    /// `06`: a procedure named `7F`.
    #[wire(0x06)]
    IllegalProcedureName,
    /// `07`: an event named `7F`.
    #[wire(0x07)]
    IllegalEventName,
    /// `08`: a name extended past the second level.
    #[wire(0x08)]
    IllegalNameExtension,
    /// `09`: segmentation error.
    #[wire(0x09)]
    Segmentation,
    /// `20`: UPDATE list overflow.
    #[wire(0x20)]
    UpdateListOverflow,
    /// `21`: GROUP buffer overflow.
    #[wire(0x21)]
    GroupBufferOverflow,
    /// `22`: undefined procedure.
    #[wire(0x22)]
    UndefinedProcedure,
    /// `23`: PROCEDURE buffer overflow.
    #[wire(0x23)]
    ProcedureBufferOverflow,
    /// `24`: undefined event.
    #[wire(0x24)]
    UndefinedEvent,
    /// `25`: EVENT buffer overflow.
    #[wire(0x25)]
    EventBufferOverflow,
    /// `26`: blank time code.
    #[wire(0x26)]
    BlankTimeCode,
    /// `40`: unsupported command.
    #[wire(0x40)]
    UnsupportedCommand,
    /// `41`: unrecognized sub-command.
    #[wire(0x41)]
    UnrecognizedSubCommand,
    /// `42`: unrecognized command data.
    #[wire(0x42)]
    UnrecognizedCommandData,
    /// `43`: unsupported information field name in command data.
    #[wire(0x43)]
    UnsupportedFieldInCommandData,
    /// `44`: unsupported information field name in a READ or UPDATE within a procedure.
    #[wire(0x44)]
    UnsupportedFieldInProcedure,
    /// `45`: event trigger source unavailable or unsupported.
    #[wire(0x45)]
    EventTriggerUnavailable,
    /// `46`: nested PROCEDURE assemble.
    #[wire(0x46)]
    NestedProcedureAssemble,
    /// `47`: recursive PROCEDURE execute.
    #[wire(0x47)]
    RecursiveProcedureExecute,
    /// `48`: nested EVENT define.
    #[wire(0x48)]
    NestedEventDefine,
    /// `49`: PROCEDURE assemble within EVENT define.
    #[wire(0x49)]
    ProcedureAssembleInEventDefine,
    /// `60`: a WRITE to an unsupported field.
    #[wire(0x60)]
    WriteToUnsupportedField,
    /// `61`: a WRITE to a read-only field.
    #[wire(0x61)]
    WriteToReadOnlyField,
    /// `62`: unrecognized field data during WRITE.
    #[wire(0x62)]
    UnrecognizedFieldData,
    /// `63`: unsupported field name in field data during WRITE.
    #[wire(0x63)]
    UnsupportedFieldInFieldData,
    /// `7F`: no errors since power up or MMC RESET.
    #[wire(0x7F)]
    NoErrors,
}

/// The error code of a COMMAND ERROR: one of the table, or a code of an
/// extension set, which the specification reserves and classes as the code's
/// final byte is (RP-013 p.52).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// A code of the table.
    Kind(ErrorKind),
    /// `00 nn` or `00 00 nn`.
    Extended(InformationFieldName),
}

/// A COMMAND ERROR's flags (RP-013 p.51).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ErrorFlags {
    /// `a`: error halt in effect.
    pub halted: bool,
    /// `b`: an error was found pre-checking a procedure assembly.
    pub procedure_error: bool,
    /// `c`: an error was found pre-checking an event definition.
    pub event_error: bool,
    /// `e`: sent unsolicited, not in answer to a READ.
    pub unsolicited: bool,
    /// `f`: sent before since the most recent error was recorded.
    pub sent_before: bool,
}

/// The command a COMMAND ERROR names: where in it the error lay, and as much of
/// it as fits.
///
/// Specification: RP-013 section "Responses and Information Fields", information field `43` COMMAND ERROR.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ErrorCommand {
    /// The offset of the offending byte in the command string, `7F` if unknown.
    pub offset: U7,
    /// The command, possibly truncated.
    pub command: Fragment,
}

/// COMMAND ERROR (`43`, RP-013 pp.51 to 53).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ErrorReport {
    /// The flags.
    pub flags: ErrorFlags,
    /// The COMMAND ERROR LEVEL in force.
    pub level: U7,
    /// The error code.
    pub error: ErrorCode,
    /// The command at fault, `None` for the errors that name none.
    pub command: Option<ErrorCommand>,
}

/// A bitmap of the commands or fields a device supports (RP-013 p.48): a bit
/// a name, seven to a byte (the last byte of each sequence of 32 holds four), with
/// the extension sets after the base set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SupportBitmap(Fragment);

impl SupportBitmap {
    /// The bitmap of `bits`, or `None` for more than [`Fragment::MAX`] bytes.
    #[must_use]
    pub fn new(bits: &[U7]) -> Option<Self> {
        Fragment::new(bits).map(Self)
    }

    /// The bitmap's data bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        self.0.as_slice()
    }

    /// The number of data bytes.
    pub(super) const fn len(&self) -> u8 {
        self.0.len()
    }

    /// Whether `name` is supported: its bit is set. Names past the bytes sent
    /// are unsupported.
    #[must_use]
    pub fn supports(&self, name: InformationFieldName) -> bool {
        let set = match name.extension() {
            super::values::Extension::Base => 0,
            super::values::Extension::First => 20,
            super::values::Extension::Second => 40,
        };
        // Each sequence of 32 codes is five bytes: four of seven bits and one of four.
        let code = usize::from(name.code().get());
        let (run, within) = (code / 32, code % 32);
        self.as_slice()
            .get(set + run * 5 + within / 7)
            .is_some_and(|&b| u8::try_from(within % 7).is_ok_and(|bit| Bits::new(b).is_set(bit)))
    }
}

impl TryFrom<&[u8]> for SupportBitmap {
    type Error = BytesError;

    /// The bitmap of the wire bytes.
    ///
    /// # Errors
    ///
    /// [`BytesError::NotSevenBit`] for a byte over 127 and
    /// [`BytesError::TooLong`] for more than [`Fragment::MAX`] bytes.
    fn try_from(wire: &[u8]) -> Result<Self, BytesError> {
        Fragment::try_from(wire).map(Self)
    }
}

/// SIGNATURE (`40`, RP-013 pp.48 and 49).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Signature {
    /// The MMC version, integer part.
    pub major: U7,
    /// The MMC version, fractional part in hundredths.
    pub minor: U7,
    /// The commands supported.
    pub commands: SupportBitmap,
    /// The responses and information fields supported.
    pub fields: SupportBitmap,
}

/// A field the specification leaves undefined, whose length its name gives
/// (RP-013 p.6): a response is skipped without knowing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OtherField {
    /// Its name.
    pub name: InformationFieldName,
    /// Its data, without the count byte.
    pub data: Fragment,
}

/// An information field: one response of a Machine Control Response message,
/// or one field a WRITE loads (RP-013 pp.44 to 74).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InformationField {
    /// A time code field (`01` to `0F`).
    TimeCode(TimeCodeName, StandardTimeCode),
    /// The short form of a time code field (`21` to `2F`).
    ShortTimeCode(TimeCodeName, StandardShortTimeCode),
    /// SIGNATURE (`40`).
    Signature(Signature),
    /// UPDATE RATE (`41`): the minimum interval between updates in frames.
    UpdateRate(U7),
    /// RESPONSE ERROR (`42`): the fields that were asked for and are not there.
    ResponseError(Sequence<InformationFieldName>),
    /// COMMAND ERROR (`43`).
    CommandError(ErrorReport),
    /// COMMAND ERROR LEVEL (`44`): `00` all disabled, `7F` all enabled.
    CommandErrorLevel(U7),
    /// TIME STANDARD (`45`).
    TimeStandard(crate::mtc::Rate),
    /// SELECTED TIME CODE SOURCE (`46`).
    SelectedTimeCodeSource(TimeCodeSource),
    /// SELECTED TIME CODE USERBITS (`47`).
    SelectedTimeCodeUserbits(UserBits),
    /// MOTION CONTROL TALLY (`48`).
    MotionControlTally(MotionControlTally),
    /// VELOCITY TALLY (`49`).
    VelocityTally(Speed),
    /// STOP MODE (`4A`).
    StopMode(StopMode),
    /// FAST MODE (`4B`).
    FastMode(FastMode),
    /// RECORD MODE (`4C`).
    RecordMode(RecordMode),
    /// RECORD STATUS (`4D`).
    RecordStatus(RecordStatus),
    /// TRACK RECORD STATUS (`4E`).
    TrackRecordStatus(StandardTrackBitmap),
    /// TRACK RECORD READY (`4F`).
    TrackRecordReady(StandardTrackBitmap),
    /// GLOBAL MONITOR (`50`).
    GlobalMonitor(GlobalMonitor),
    /// RECORD MONITOR (`51`).
    RecordMonitor(RecordMonitor),
    /// TRACK SYNC MONITOR (`52`).
    TrackSyncMonitor(StandardTrackBitmap),
    /// TRACK INPUT MONITOR (`53`).
    TrackInputMonitor(StandardTrackBitmap),
    /// STEP LENGTH (`54`): hundredths of a frame.
    StepLength(U7),
    /// PLAY SPEED REFERENCE (`55`).
    PlaySpeedReference(PlaySpeedReference),
    /// FIXED SPEED (`56`): `3F` next lower, `40` medium, `41` next higher,
    /// `7F` as selected locally.
    FixedSpeed(U7),
    /// LIFTER DEFEAT (`57`).
    LifterDefeat(LifterDefeat),
    /// CONTROL DISABLE (`58`).
    ControlDisable(ControlDisable),
    /// RESOLVED PLAY MODE (`59`).
    ResolvedPlayMode(ResolvedPlayMode),
    /// CHASE MODE (`5A`).
    ChaseMode(ChaseMode),
    /// GENERATOR COMMAND TALLY (`5B`).
    GeneratorCommandTally(generator::Tally),
    /// GENERATOR SET UP (`5C`).
    GeneratorSetUp(generator::SetUp),
    /// GENERATOR USERBITS (`5D`).
    GeneratorUserBits(UserBits),
    /// MIDI TIME CODE COMMAND TALLY (`5E`).
    MtcCommandTally(mtc::Tally),
    /// MIDI TIME CODE SET UP (`5F`).
    MtcSetUp(mtc::SetUp),
    /// PROCEDURE RESPONSE (`60`).
    ProcedureResponse(ProcedureResponse),
    /// EVENT RESPONSE (`61`).
    EventResponse(EventResponse),
    /// TRACK MUTE (`62`).
    TrackMute(StandardTrackBitmap),
    /// VITC INSERT ENABLE (`63`).
    VitcInsertEnable(VitcInsertEnable),
    /// RESPONSE SEGMENT (`64`).
    ResponseSegment(Segment),
    /// FAILURE (`65`): ASCII text for the controller's display.
    Failure(Fragment),
    /// WAIT (`7C`): hold transmissions.
    Wait,
    /// RESUME (`7F`): transmit again.
    Resume,
    /// A field the specification leaves undefined, skipped by its length.
    Other(OtherField),
}
