//! Information fields: the values a device reports in a response, and that WRITE loads (RP-013
//! pp.44 to 74).

use crate::machine_control::generator;
use crate::machine_control::mtc;
use tutti_midi_derive::WireEnum;
use tutti_midi1::U7;
use tutti_units::Unit;

use crate::bits::Bits;
use crate::inline_list::InlineList;

use super::names::{CommandName, InformationFieldName};
use super::values::{
    Fragment, Position, SegmentBytes, Slot, Speed, StandardShortTimeCode, StandardTimeCode,
    StandardTrackBitmap, UserBits,
};
use super::{BytesError, Command, Sequence};

/// The names of the five byte time code fields (`01` to `0F`, RP-013 pp.44 to 47).
///
/// The short, two byte form of each has the same name plus `20`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum TimeCodeName {
    /// `01`, read/write: the device's current time.
    #[wire(0x01)]
    SelectedTimeCode,
    /// `02`, read only: the time of the master that the device follows.
    #[wire(0x02)]
    SelectedMasterCode,
    /// `03`, read/write: the wanted time difference from the master.
    #[wire(0x03)]
    RequestedOffset,
    /// `04`, read only: the present time difference from the master.
    #[wire(0x04)]
    ActualOffset,
    /// `05`, read only: how far the device is from being in step.
    #[wire(0x05)]
    LockDeviation,
    /// `06`, read/write: the time code generator's time.
    #[wire(0x06)]
    GeneratorTimeCode,
    /// `07`, read only: the time arriving as MIDI Time Code.
    #[wire(0x07)]
    MidiTimeCodeInput,
    /// `08`: general purpose register 0, the locate point (a stored time).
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

/// How the device's transport state is going (`aaa` of the tally's status byte, RP-013 pp.56 and
/// 57).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum McsSuccess {
    /// `000`: still changing to the state.
    #[wire(0)]
    InTransition,
    /// `001`: completely stopped, motion achieved, resolved, ejected or step completed.
    #[wire(1)]
    Achieved,
    /// `010`: it failed.
    #[wire(2)]
    Failure,
    /// `011`: the motion was deduced, not commanded (STOP, FAST FORWARD, REWIND, PLAY).
    #[wire(3)]
    Deduced,
    /// `100`: a STEP is in progress.
    #[wire(4)]
    StepInProgress,
    /// `101`: playing, but not yet resolved (locked to the frame reference).
    #[wire(5)]
    NotResolved,
}

/// How the device's ongoing process is going (`bbb` of the tally's status byte, RP-013 p.57).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum McpSuccess {
    /// `000`: actively locating, or chasing in play.
    #[wire(0)]
    Active,
    /// `001`: locate complete, or synchronized.
    #[wire(1)]
    Complete,
    /// `010`: it failed.
    #[wire(2)]
    Failure,
    /// `100`: locating with DEFERRED PLAY pending, or chasing in non-play mode.
    #[wire(4)]
    DeferredPlayPending,
    /// `110`: locating with DEFERRED VARIABLE PLAY pending, or parked in a chase.
    #[wire(6)]
    DeferredVariablePlayPending,
}

/// The values of CHASE, which shares the byte with LOCATE but names two of its values otherwise
/// (RP-013 p.57). Synchronizing in play is [`Active`](McpSuccess::Active) and synchronized is
/// [`Complete`](McpSuccess::Complete).
impl McpSuccess {
    /// `4` while CHASE is active: chasing out of play.
    pub const CHASING_OUT_OF_PLAY: Self = Self::DeferredPlayPending;

    /// `6` while CHASE is active: parked, stopped and ready to synchronize.
    pub const PARKED: Self = Self::DeferredVariablePlayPending;
}

/// The transport state a MOTION CONTROL TALLY reports (RP-013 p.56).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum MotionControlState {
    /// `01`: stopped.
    #[wire(0x01)]
    Stop,
    /// `02`: playing.
    #[wire(0x02)]
    Play,
    /// `04`: winding forward.
    #[wire(0x04)]
    FastForward,
    /// `05`: winding back.
    #[wire(0x05)]
    Rewind,
    /// `09`: paused.
    #[wire(0x09)]
    Pause,
    /// `0A`: ejecting.
    #[wire(0x0A)]
    Eject,
    /// `45`: playing at a set speed.
    #[wire(0x45)]
    VariablePlay,
    /// `46`: searching.
    #[wire(0x46)]
    Search,
    /// `47`: shuttling.
    #[wire(0x47)]
    Shuttle,
    /// `48`: stepping.
    #[wire(0x48)]
    Step,
}

/// The longer running process a MOTION CONTROL TALLY reports (RP-013 p.56).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum MotionControlProcess {
    /// `0B`: following a master.
    #[wire(0x0B)]
    Chase,
    /// `44`: moving to a time.
    #[wire(0x44)]
    Locate,
    /// `7F`: no process is active.
    #[wire(0x7F)]
    None,
}

/// MOTION CONTROL TALLY (`48`, RP-013 pp.56 and 57): what the transport is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MotionControlTally {
    /// The most recently activated state.
    pub state: MotionControlState,
    /// The most recently activated process.
    pub process: MotionControlProcess,
    /// How the state is going.
    pub state_success: McsSuccess,
    /// How the process is going.
    pub process_success: McpSuccess,
}

/// SELECTED TIME CODE SOURCE (`46`, RP-013 p.55): where the device reads its time from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum TimeCodeSource {
    /// `00`: longitudinal time code, on an audio-style track.
    #[wire(0x00)]
    Ltc,
    /// `01`: vertical interval time code, inside the video picture.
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

/// STOP MODE (`4A`, RP-013 p.58): whether audio or picture is monitored when stopped.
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

/// FAST MODE (`4B`, RP-013 p.59): how fast forward and rewind run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum FastMode {
    /// `00`: maximum speed, no monitoring.
    #[wire(0x00)]
    Unmonitored,
    /// `01`: the highest speed that still allows monitoring.
    #[wire(0x01)]
    Monitored,
    /// `7F`: as defined locally (write only).
    #[wire(0x7F)]
    Local,
}

/// RECORD MODE (`4C`, RP-013 p.60): what recording does. ATR is an audio tape recorder, VTR a video
/// one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum RecordMode {
    /// `00`: recording is off.
    #[wire(0x00)]
    Disabled,
    /// `01`: ATR record, VTR insert.
    #[wire(0x01)]
    Insert,
    /// `02`: ATR record, VTR assemble.
    #[wire(0x02)]
    Assemble,
    /// `04`: rehearse, going through the motions without recording.
    #[wire(0x04)]
    Rehearse,
    /// `05`: ATR record, VTR crash or full record.
    #[wire(0x05)]
    CrashRecord,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// What is recording right now, the `aaaa` bits of RECORD STATUS (RP-013 p.61).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum RecordActivity {
    /// `0`: nothing.
    #[wire(0)]
    None,
    /// `1`: ATR recording, VTR insert recording.
    #[wire(1)]
    Recording,
    /// `2`: VTR assemble recording.
    #[wire(2)]
    Assembling,
    /// `4`: rehearsing.
    #[wire(4)]
    Rehearsing,
    /// `5`: VTR crash or full record.
    #[wire(5)]
    CrashRecording,
    /// `6`: paused, ready to record.
    #[wire(6)]
    RecordPause,
}

/// RECORD STATUS (`4D`, RP-013 p.61): whether the device is recording, and what is blocked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RecordStatus {
    /// What is recording or rehearsing.
    pub activity: RecordActivity,
    /// `b`: recording is blocked at the device.
    pub record_inhibited: bool,
    /// `c`: rehearsing is blocked at the device.
    pub rehearse_inhibited: bool,
    /// `d`: no track is active (valid when the activity is not `None`).
    pub no_tracks_active: bool,
}

/// GLOBAL MONITOR (`50`, RP-013 p.62): what all tracks play back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum GlobalMonitor {
    /// `00`: playback in sync with the record position.
    #[wire(0x00)]
    PlaybackSynchronous,
    /// `01`: the input signal.
    #[wire(0x01)]
    Input,
    /// `02`: playback from the reproduce head.
    #[wire(0x02)]
    PlaybackRepro,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// RECORD MONITOR (`51`, RP-013 p.63): when a track lets you hear its input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum RecordMonitor {
    /// `00`: only while recording.
    #[wire(0x00)]
    RecordOnly,
    /// `01`: while recording or not playing.
    #[wire(0x01)]
    RecordOrNonPlay,
    /// `02`: while recording or armed for recording.
    #[wire(0x02)]
    RecordOrRecordReady,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// PLAY SPEED REFERENCE (`55`, RP-013 p.65): what sets the play speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum PlaySpeedReference {
    /// `00`: the device's own reference.
    #[wire(0x00)]
    Internal,
    /// `01`: an external reference.
    #[wire(0x01)]
    External,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// LIFTER DEFEAT (`57`, RP-013 p.66): whether the tape lifters, which hold tape off the heads while
/// winding, are disabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum LifterDefeat {
    /// `00`: the lifters work.
    #[wire(0x00)]
    NoDefeat,
    /// `01`: the lifters are disabled.
    #[wire(0x01)]
    Defeat,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// CONTROL DISABLE (`58`, RP-013 p.66): whether the device ignores transport control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ControlDisable {
    /// `00`: control is on.
    #[wire(0x00)]
    Enable,
    /// `01`: transport control and synchronization commands are ignored.
    #[wire(0x01)]
    Disable,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// RESOLVED PLAY MODE (`59`, RP-013 p.67): how play locks its speed to the frame reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ResolvedPlayMode {
    /// `00`: normal.
    #[wire(0x00)]
    Normal,
    /// `01`: free resolve.
    #[wire(0x01)]
    FreeResolve,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// CHASE MODE (`5A`, RP-013 p.67): how the device follows a master.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ChaseMode {
    /// `00`: absolute standard.
    #[wire(0x00)]
    AbsoluteStandard,
    /// `01`: absolute resolve.
    #[wire(0x01)]
    AbsoluteResolve,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// How a generator or MIDI time code command is going (RP-013 pp.68 and 69).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum CommandSuccess {
    /// `000`: in progress.
    #[wire(0)]
    InTransition,
    /// `001`: it worked.
    #[wire(1)]
    Successful,
    /// `010`: it failed.
    #[wire(2)]
    Failure,
}

/// Whether time code is written into the video picture (the control byte of VITC INSERT
/// ENABLE, RP-013 p.72).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum VitcControl {
    /// `00`: it is not written.
    #[wire(0x00)]
    Disable,
    /// `01`: it is written.
    #[wire(0x01)]
    Enable,
    /// `7F`: as selected locally (write only).
    #[wire(0x7F)]
    Local,
}

/// The first video line that carries the time code: `06` to `14` hex.
///
/// `0A` to `12` hex are the lines of NTSC video and `06` to `14` those of PAL (RP-013 p.72).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::machine_control::VitcFirstLine;
///
/// assert_eq!(VitcFirstLine::new(0x0A).map(VitcFirstLine::get), Some(0x0A));
/// assert_eq!(VitcFirstLine::new(0x15), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 0x06, max = 0x14))]
pub struct VitcFirstLine(u8);

/// The second video line that carries the time code: `08` to `16` hex.
///
/// `0C` to `14` hex are the lines of NTSC video and `08` to `16` those of PAL (RP-013 p.72).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::machine_control::VitcSecondLine;
///
/// assert_eq!(VitcSecondLine::new(0x16).map(VitcSecondLine::get), Some(0x16));
/// assert_eq!(VitcSecondLine::new(0x07), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 0x08, max = 0x16))]
pub struct VitcSecondLine(u8);

/// VITC INSERT ENABLE (`63`, RP-013 p.72): whether time code is written into the video picture,
/// and on which lines.
///
/// A line that is `None` is selected locally. That and [`VitcControl::Local`] are write only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VitcInsertEnable {
    control: VitcControl,
    first: Option<VitcFirstLine>,
    second: Option<VitcSecondLine>,
}

impl VitcInsertEnable {
    /// Creates the field, or returns `None` if the second line is not more than one past the
    /// first: the two lines are not adjacent.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{
    ///     VitcControl, VitcFirstLine, VitcInsertEnable, VitcSecondLine,
    /// };
    ///
    /// let first = VitcFirstLine::new(0x0E);
    /// let line = |n| VitcInsertEnable::new(VitcControl::Enable, first, VitcSecondLine::new(n));
    /// assert!(line(0x10).is_some());
    /// assert!(line(0x0F).is_none()); // the line after the first
    /// ```
    #[must_use]
    pub const fn new(
        control: VitcControl,
        first: Option<VitcFirstLine>,
        second: Option<VitcSecondLine>,
    ) -> Option<Self> {
        if let (Some(first), Some(second)) = (first, second)
            && second.get() <= first.get() + 1
        {
            return None;
        }
        Some(Self {
            control,
            first,
            second,
        })
    }

    /// Returns whether the time code is written.
    ///
    /// See the example of [`new`](Self::new).
    #[must_use]
    pub const fn control(self) -> VitcControl {
        self.control
    }

    /// Returns the first line, `None` for the one selected locally.
    ///
    /// See the example of [`new`](Self::new).
    #[must_use]
    pub const fn first_line(self) -> Option<VitcFirstLine> {
        self.first
    }

    /// Returns the second line, `None` for the one selected locally.
    ///
    /// See the example of [`new`](Self::new).
    #[must_use]
    pub const fn second_line(self) -> Option<VitcSecondLine> {
        self.second
    }
}

/// The time code an EVENT is triggered against (RP-013 p.36).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum TriggerSource {
    /// `01`: SELECTED TIME CODE.
    #[wire(0x01)]
    SelectedTimeCode,
    /// `02`: SELECTED MASTER CODE.
    #[wire(0x02)]
    SelectedMasterCode,
    /// `06`: GENERATOR TIME CODE.
    #[wire(0x06)]
    GeneratorTimeCode,
    /// `07`: MIDI TIME CODE INPUT.
    #[wire(0x07)]
    MidiTimeCodeInput,
}

/// One of the eight general purpose registers that holds a time (RP-013 pp.36 and 47).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Register {
    /// `08`: GP0, the locate point.
    #[wire(0x08)]
    Gp0,
    /// `09`: GP1.
    #[wire(0x09)]
    Gp1,
    /// `0A`: GP2.
    #[wire(0x0A)]
    Gp2,
    /// `0B`: GP3.
    #[wire(0x0B)]
    Gp3,
    /// `0C`: GP4.
    #[wire(0x0C)]
    Gp4,
    /// `0D`: GP5.
    #[wire(0x0D)]
    Gp5,
    /// `0E`: GP6.
    #[wire(0x0E)]
    Gp6,
    /// `0F`: GP7.
    #[wire(0x0F)]
    Gp7,
}

macro_rules! named {
    ($kind:ident) => {
        impl $kind {
            /// The value that `name` stands for.
            pub(super) fn of(name: InformationFieldName) -> Option<Self> {
                (InformationFieldName::base(name.code()) == Some(name))
                    .then(|| Self::new(name.code().get()))
                    .flatten()
            }
        }

        impl From<$kind> for InformationFieldName {
            fn from(value: $kind) -> Self {
                Self::base(U7::masked(value.get())).expect("a register or time code is 01 to 0F")
            }
        }
    };
}
named!(TriggerSource);
named!(Register);

/// When an event triggers (RP-013 p.36).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EventFlags {
    /// Which direction of motion triggers it.
    pub direction: EventDirection,
    /// `a`: trigger at any speed, as soon as the time is reached or passed.
    pub all_speeds: bool,
    /// `k`: keep the event after it triggers.
    pub keep: bool,
}

/// The direction of motion that triggers an event (`dd`, RP-013 p.36).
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

/// EVENT RESPONSE (`61`, RP-013 p.71): one stored event, as the device reports it.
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
        /// The time code it compares against.
        trigger_source: TriggerSource,
        /// The trigger time.
        time: Position,
        /// The command it runs.
        command: Sequence<Command>,
    },
}

/// PROCEDURE RESPONSE (`60`, RP-013 p.71): one stored procedure, as the device reports it.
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

/// Whether a segment is the first of its string or a later one (the `f` bit, RP-013 p.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum SegmentPlace {
    /// `0`: a later segment.
    #[wire(0)]
    Later,
    /// `1`: the first segment.
    #[wire(1)]
    First,
}

/// The number of segments still to come in a string, `0` to `63`.
///
/// The last segment carries `0` (RP-013 pp.5, 40 and 73).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 6))]
pub struct SegmentCount(u8);

/// One piece of a command or response string too long for one message (RP-013 pp.5, 40 and 73).
///
/// [`Segments`](super::Segments) cuts a string into these, and a
/// [`Reassembler`](super::Reassembler) joins them again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Segment {
    place: SegmentPlace,
    remaining: SegmentCount,
    bytes: SegmentBytes,
}

impl Segment {
    /// Creates the segment holding `bytes`, at `place`, with `remaining` segments after it (the
    /// last has `0`).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::machine_control::{
    ///     Segment, SegmentBytes, SegmentCount, SegmentPlace,
    /// };
    ///
    /// // The only segment of its string: the first, with none after it.
    /// let bytes = SegmentBytes::new(&[U7::MIN; 3]).unwrap();
    /// let segment = Segment::new(SegmentPlace::First, SegmentCount::new(0).unwrap(), bytes);
    /// assert_eq!(segment.remaining().get(), 0);
    /// ```
    #[must_use]
    pub const fn new(place: SegmentPlace, remaining: SegmentCount, bytes: SegmentBytes) -> Self {
        Self {
            place,
            remaining,
            bytes,
        }
    }

    /// Returns whether this is the first segment of its string.
    #[must_use]
    pub const fn place(&self) -> SegmentPlace {
        self.place
    }

    /// Returns how many segments come after this one.
    #[must_use]
    pub const fn remaining(&self) -> SegmentCount {
        self.remaining
    }

    /// Returns the bytes of this segment. They need not end where a command or field ends.
    #[must_use]
    pub const fn bytes(&self) -> &SegmentBytes {
        &self.bytes
    }
}

/// The error codes of COMMAND ERROR (RP-013 pp.52 and 53).
///
/// `01` to `09` are major errors, `20` to `26` are errors met while carrying out a command, and
/// `40` to `63` depend on what the device implements.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum ErrorKind {
    /// `01`: a message is too long to receive.
    #[wire(0x01)]
    ReceiveBufferOverflow,
    /// `02`: the SysEx message ends, or a status byte arrives, in the middle of a command.
    #[wire(0x02)]
    CommandSysexLength,
    /// `03`: a command's byte count does not fit the message length.
    #[wire(0x03)]
    CommandCount,
    /// `04`: in a WRITE, a field's byte count does not fit the message length.
    #[wire(0x04)]
    FieldCountDuringWrite,
    /// `05`: a group is named `7F`.
    #[wire(0x05)]
    IllegalGroupName,
    /// `06`: a procedure is named `7F`.
    #[wire(0x06)]
    IllegalProcedureName,
    /// `07`: an event is named `7F`.
    #[wire(0x07)]
    IllegalEventName,
    /// `08`: a name is extended past the second level.
    #[wire(0x08)]
    IllegalNameExtension,
    /// `09`: segments arrived wrongly.
    #[wire(0x09)]
    Segmentation,
    /// `20`: the UPDATE list is full.
    #[wire(0x20)]
    UpdateListOverflow,
    /// `21`: no room for another group.
    #[wire(0x21)]
    GroupBufferOverflow,
    /// `22`: no such procedure.
    #[wire(0x22)]
    UndefinedProcedure,
    /// `23`: no room for the procedure.
    #[wire(0x23)]
    ProcedureBufferOverflow,
    /// `24`: no such event.
    #[wire(0x24)]
    UndefinedEvent,
    /// `25`: no room for the event.
    #[wire(0x25)]
    EventBufferOverflow,
    /// `26`: a time code field holds no time.
    #[wire(0x26)]
    BlankTimeCode,
    /// `40`: the command is not supported.
    #[wire(0x40)]
    UnsupportedCommand,
    /// `41`: the sub-command is unknown.
    #[wire(0x41)]
    UnrecognizedSubCommand,
    /// `42`: the command's data makes no sense.
    #[wire(0x42)]
    UnrecognizedCommandData,
    /// `43`: the command names a field that is not supported.
    #[wire(0x43)]
    UnsupportedFieldInCommandData,
    /// `44`: a READ or UPDATE in a procedure names a field that is not supported.
    #[wire(0x44)]
    UnsupportedFieldInProcedure,
    /// `45`: the event's time code source is missing or not supported.
    #[wire(0x45)]
    EventTriggerUnavailable,
    /// `46`: a procedure definition contains another.
    #[wire(0x46)]
    NestedProcedureAssemble,
    /// `47`: a procedure runs itself.
    #[wire(0x47)]
    RecursiveProcedureExecute,
    /// `48`: an event definition contains another.
    #[wire(0x48)]
    NestedEventDefine,
    /// `49`: an event definition contains a procedure definition.
    #[wire(0x49)]
    ProcedureAssembleInEventDefine,
    /// `60`: a WRITE to a field that is not supported.
    #[wire(0x60)]
    WriteToUnsupportedField,
    /// `61`: a WRITE to a read-only field.
    #[wire(0x61)]
    WriteToReadOnlyField,
    /// `62`: a WRITE holds data that makes no sense for its field.
    #[wire(0x62)]
    UnrecognizedFieldData,
    /// `63`: data in a WRITE names a field that is not supported.
    #[wire(0x63)]
    UnsupportedFieldInFieldData,
    /// `7F`: nothing has gone wrong since the device was switched on or reset by MMC RESET.
    #[wire(0x7F)]
    NoErrors,
}

/// The error code of a COMMAND ERROR field.
///
/// It is either a code from the table or one from an extension set. The specification reserves
/// those and classes each by its final byte (RP-013 p.52).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// A code from the table.
    Kind(ErrorKind),
    /// An extension code, `00 nn` or `00 00 nn`.
    Extended(InformationFieldName),
}

/// The flags of a COMMAND ERROR field (RP-013 p.51).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ErrorFlags {
    /// `a`: the device has halted on an error.
    pub halted: bool,
    /// `b`: the error was found while checking a procedure definition.
    pub procedure_error: bool,
    /// `c`: the error was found while checking an event definition.
    pub event_error: bool,
    /// `e`: sent on its own, not in answer to a READ.
    pub unsolicited: bool,
    /// `f`: already sent since the latest error was recorded.
    pub sent_before: bool,
}

/// The command that a COMMAND ERROR field names, and where in it the error is.
///
/// Specification: RP-013 section "Responses and Information Fields", information field `43` COMMAND
/// ERROR.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ErrorCommand {
    /// The position of the offending byte in the command, `7F` if unknown.
    pub offset: U7,
    /// The command's bytes, possibly cut short.
    pub command: Fragment,
}

/// COMMAND ERROR (`43`, RP-013 pp.51 to 53): a device's report of a command it could not take.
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

/// Which commands or fields a device supports, one bit per code (RP-013 p.48).
///
/// Each byte holds seven bits (the last byte of each group of 32 codes holds four). The extension
/// sets follow the base set.
///
/// # Examples
///
/// Bit 1 of the first byte stands for code 1:
///
/// ```
/// use tutti_universal_sysex::machine_control::{InformationFieldName, SupportBitmap};
/// use tutti_midi1::U7;
///
/// let bitmap = SupportBitmap::try_from(&[0b0000010][..]).unwrap();
/// let name = |code| InformationFieldName::base(U7::new(code).unwrap()).unwrap();
/// assert!(bitmap.supports(name(1)));
/// assert!(!bitmap.supports(name(2)));
/// // A code past the bytes sent is not supported.
/// assert!(!bitmap.supports(name(0x40)));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SupportBitmap(InlineList<U7, { SupportBitmap::MAX }>);

impl SupportBitmap {
    /// The bitmap that supports nothing: no bytes.
    pub const NONE: Self = Self(InlineList::with_filler(U7::MIN));

    /// The most bytes a bitmap holds: 20 for the base set and 20 for each extension set
    /// (RP-013 p.49).
    pub const MAX: usize = 60;

    /// Creates the bitmap from its bytes, or returns `None` for more than [`MAX`](Self::MAX) of
    /// them.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::machine_control::SupportBitmap;
    ///
    /// assert!(SupportBitmap::new(&[U7::MIN; 2]).is_some());
    /// ```
    #[must_use]
    pub fn new(bits: &[U7]) -> Option<Self> {
        InlineList::from_slice_with(U7::MIN, bits).map(Self)
    }

    /// Returns the bitmap's bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        self.0.as_slice()
    }

    /// The number of data bytes.
    pub(super) fn len(&self) -> u8 {
        // At most `MAX` bytes.
        u8::try_from(self.0.as_slice().len()).unwrap_or(u8::MAX)
    }

    /// Returns `true` if the bit for `name` is set.
    ///
    /// A name past the bytes sent is not supported. The [type's example](Self#examples) shows this.
    #[must_use]
    pub fn supports(&self, name: InformationFieldName) -> bool {
        let (byte, bit) = Self::place(name);
        self.as_slice()
            .get(byte)
            .is_some_and(|&b| Bits::new(b).is_set(bit))
    }

    /// Returns this bitmap with the bit for `name` set, and as long as that takes.
    ///
    /// # Examples
    ///
    /// Name 32 is the first bit of the sixth byte, since 32 names take five:
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::machine_control::{InformationFieldName, SupportBitmap};
    ///
    /// let name = InformationFieldName::base(U7::new(32).unwrap()).unwrap();
    /// let bitmap = SupportBitmap::NONE.with(name);
    /// assert!(bitmap.supports(name));
    /// assert_eq!(bitmap.as_slice().len(), 6);
    /// ```
    #[must_use]
    pub fn with(mut self, name: InformationFieldName) -> Self {
        let (byte, bit) = Self::place(name);
        // A byte index is below `MAX`, so no push is refused.
        while self.0.as_slice().len() <= byte && self.0.push_within_capacity(U7::MIN).is_ok() {}
        if let Some(slot) = self.0.as_mut_slice().get_mut(byte) {
            *slot = Bits::new(*slot).with_flag(bit, true).byte();
        }
        self
    }

    /// Returns this bitmap with the bit for the command `name` set.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{CommandName, SupportBitmap};
    ///
    /// let bitmap = SupportBitmap::NONE.with_command(CommandName::PLAY);
    /// assert!(bitmap.supports_command(CommandName::PLAY));
    /// assert!(!bitmap.supports_command(CommandName::STOP));
    /// ```
    #[must_use]
    pub fn with_command(self, name: CommandName) -> Self {
        self.with(name.in_field_set())
    }

    /// Returns `true` if the bit for the command `name` is set.
    ///
    /// See [`with_command`](Self::with_command) for an example.
    #[must_use]
    pub fn supports_command(&self, name: CommandName) -> bool {
        self.supports(name.in_field_set())
    }

    /// The byte and the bit of `name`.
    fn place(name: InformationFieldName) -> (usize, u8) {
        let set = match name.extension() {
            super::values::Extension::Base => 0,
            super::values::Extension::First => 20,
            super::values::Extension::Second => 40,
        };
        // Each sequence of 32 codes is five bytes: four of seven bits and one of four.
        let code = usize::from(name.code().get());
        let (run, within) = (code / 32, code % 32);
        // Below 7, so it fits.
        let bit = u8::try_from(within % 7).unwrap_or(0);
        (set + run * 5 + within / 7, bit)
    }
}

impl TryFrom<&[u8]> for SupportBitmap {
    type Error = BytesError;

    /// Creates the bitmap from message bytes.
    ///
    /// # Errors
    ///
    /// - [`BytesError::NotSevenBit`] if a byte is over 127.
    /// - [`BytesError::TooLong`] if there are more than [`SupportBitmap::MAX`] bytes.
    fn try_from(wire: &[u8]) -> Result<Self, BytesError> {
        if wire.len() > Self::MAX {
            return Err(BytesError::TooLong { max: Self::MAX });
        }
        let mut list = InlineList::with_filler(U7::MIN);
        for &byte in wire {
            let byte = U7::new(byte).ok_or(BytesError::NotSevenBit)?;
            list.push_within_capacity(byte)
                .map_err(|_| BytesError::TooLong { max: Self::MAX })?;
        }
        Ok(Self(list))
    }
}

/// SIGNATURE (`40`, RP-013 pp.48 and 49): the MMC version of a device and what it supports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Signature {
    /// The MMC version, whole part.
    pub major: U7,
    /// The MMC version, fraction in hundredths.
    pub minor: U7,
    /// The commands supported.
    pub commands: SupportBitmap,
    /// The responses and information fields supported.
    pub fields: SupportBitmap,
}

impl Signature {
    /// Returns the whole field as bytes: its name, count and data.
    ///
    /// Bitmaps that reach the extension sets make a field longer than one message, which no
    /// [`Sequence`] holds. Cut these bytes into [`Segments`](super::Segments) to send it.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::machine_control::{Segments, Signature, SupportBitmap};
    ///
    /// let all = SupportBitmap::new(&[U7::MAX; 60]).unwrap();
    /// let signature = Signature {
    ///     major: U7::new(1).unwrap(),
    ///     minor: U7::MIN,
    ///     commands: all,
    ///     fields: all,
    /// };
    /// let bytes = signature.field_bytes();
    /// assert_eq!(bytes.as_slice().len(), 128);
    /// assert_eq!(Segments::new(bytes.as_slice()).unwrap().len(), 3);
    /// ```
    #[must_use]
    pub fn field_bytes(&self) -> SignatureBytes {
        let mut out = InlineList::with_filler(U7::MIN);
        let head = [self.major, self.minor, U7::MIN, U7::MIN];
        let data = head
            .into_iter()
            .chain([U7::masked(self.commands.len())])
            .chain(self.commands.as_slice().iter().copied())
            .chain([U7::masked(self.fields.len())])
            .chain(self.fields.as_slice().iter().copied());
        // Four bytes, two counts and two bitmaps of at most 60 bytes are at most 126.
        let count = 6 + self.commands.len() + self.fields.len();
        for byte in [U7::masked(0x40), U7::masked(count)]
            .into_iter()
            .chain(data)
        {
            let pushed = out.push_within_capacity(byte);
            debug_assert!(pushed.is_ok(), "a SIGNATURE is at most 128 bytes");
        }
        SignatureBytes(out)
    }
}

/// A SIGNATURE field as bytes, from [`Signature::field_bytes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SignatureBytes(InlineList<U7, 128>);

impl SignatureBytes {
    /// Returns the bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[U7] {
        self.0.as_slice()
    }
}

/// A field whose code the specification leaves undefined.
///
/// Its code gives its length (RP-013 p.6), so a response holding it can be read past without
/// knowing what it means.
///
/// Writing puts out the name and data as they are, with a count only for codes `40` to `77`. Codes
/// `01` to `1F` must hold 5 bytes and `20` to `3F` 2 bytes. Other lengths are not refused, and the
/// list then iterates wrongly or stops early.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OtherField {
    /// Its name.
    pub name: InformationFieldName,
    /// Its data, without the count byte.
    pub data: Fragment,
}

impl InformationField {
    /// Returns the field's name: that of the short form for a short time code.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{InformationField, InformationFieldName};
    ///
    /// let field = InformationField::Wait;
    /// assert_eq!(field.name(), InformationFieldName::WAIT);
    /// ```
    #[must_use]
    pub fn name(&self) -> InformationFieldName {
        match *self {
            Self::TimeCode(which, _) => InformationFieldName::from(which),
            Self::ShortTimeCode(which, _) => {
                let name = InformationFieldName::from(which);
                name.short_name().unwrap_or(name)
            }
            Self::Signature(_) => InformationFieldName::SIGNATURE,
            Self::UpdateRate(_) => InformationFieldName::UPDATE_RATE,
            Self::ResponseError(_) => InformationFieldName::RESPONSE_ERROR,
            Self::CommandError(_) => InformationFieldName::COMMAND_ERROR,
            Self::CommandErrorLevel(_) => InformationFieldName::COMMAND_ERROR_LEVEL,
            Self::TimeStandard(_) => InformationFieldName::TIME_STANDARD,
            Self::SelectedTimeCodeSource(_) => InformationFieldName::SELECTED_TIME_CODE_SOURCE,
            Self::SelectedTimeCodeUserbits(_) => InformationFieldName::SELECTED_TIME_CODE_USERBITS,
            Self::MotionControlTally(_) => InformationFieldName::MOTION_CONTROL_TALLY,
            Self::VelocityTally(_) => InformationFieldName::VELOCITY_TALLY,
            Self::StopMode(_) => InformationFieldName::STOP_MODE,
            Self::FastMode(_) => InformationFieldName::FAST_MODE,
            Self::RecordMode(_) => InformationFieldName::RECORD_MODE,
            Self::RecordStatus(_) => InformationFieldName::RECORD_STATUS,
            Self::TrackRecordStatus(_) => InformationFieldName::TRACK_RECORD_STATUS,
            Self::TrackRecordReady(_) => InformationFieldName::TRACK_RECORD_READY,
            Self::GlobalMonitor(_) => InformationFieldName::GLOBAL_MONITOR,
            Self::RecordMonitor(_) => InformationFieldName::RECORD_MONITOR,
            Self::TrackSyncMonitor(_) => InformationFieldName::TRACK_SYNC_MONITOR,
            Self::TrackInputMonitor(_) => InformationFieldName::TRACK_INPUT_MONITOR,
            Self::StepLength(_) => InformationFieldName::STEP_LENGTH,
            Self::PlaySpeedReference(_) => InformationFieldName::PLAY_SPEED_REFERENCE,
            Self::FixedSpeed(_) => InformationFieldName::FIXED_SPEED,
            Self::LifterDefeat(_) => InformationFieldName::LIFTER_DEFEAT,
            Self::ControlDisable(_) => InformationFieldName::CONTROL_DISABLE,
            Self::ResolvedPlayMode(_) => InformationFieldName::RESOLVED_PLAY_MODE,
            Self::ChaseMode(_) => InformationFieldName::CHASE_MODE,
            Self::GeneratorCommandTally(_) => InformationFieldName::GENERATOR_COMMAND_TALLY,
            Self::GeneratorSetUp(_) => InformationFieldName::GENERATOR_SET_UP,
            Self::GeneratorUserBits(_) => InformationFieldName::GENERATOR_USERBITS,
            Self::MtcCommandTally(_) => InformationFieldName::MIDI_TIME_CODE_COMMAND_TALLY,
            Self::MtcSetUp(_) => InformationFieldName::MIDI_TIME_CODE_SET_UP,
            Self::ProcedureResponse(_) => InformationFieldName::PROCEDURE_RESPONSE,
            Self::EventResponse(_) => InformationFieldName::EVENT_RESPONSE,
            Self::TrackMute(_) => InformationFieldName::TRACK_MUTE,
            Self::VitcInsertEnable(_) => InformationFieldName::VITC_INSERT_ENABLE,
            Self::ResponseSegment(_) => InformationFieldName::RESPONSE_SEGMENT,
            Self::Failure(_) => InformationFieldName::FAILURE,
            Self::Wait => InformationFieldName::WAIT,
            Self::Resume => InformationFieldName::RESUME,
            Self::Other(other) => other.name,
        }
    }

    /// Whether this holds the "local" value, which a WRITE may set and no response reports
    /// (RP-013 pp.55 and 58 to 72).
    pub(super) fn is_write_only(&self) -> bool {
        match *self {
            Self::SelectedTimeCodeSource(value) => value == TimeCodeSource::Local,
            Self::StopMode(value) => value == StopMode::Local,
            Self::FastMode(value) => value == FastMode::Local,
            Self::RecordMode(value) => value == RecordMode::Local,
            Self::GlobalMonitor(value) => value == GlobalMonitor::Local,
            Self::RecordMonitor(value) => value == RecordMonitor::Local,
            Self::PlaySpeedReference(value) => value == PlaySpeedReference::Local,
            Self::FixedSpeed(value) => value.get() == 0x7F,
            Self::LifterDefeat(value) => value == LifterDefeat::Local,
            Self::ControlDisable(value) => value == ControlDisable::Local,
            Self::ResolvedPlayMode(value) => value == ResolvedPlayMode::Local,
            Self::ChaseMode(value) => value == ChaseMode::Local,
            Self::GeneratorSetUp(set_up) => {
                set_up.run == generator::RunReference::Local
                    || set_up.jam == generator::JamReference::Local
            }
            Self::VitcInsertEnable(vitc) => {
                vitc.control == VitcControl::Local || vitc.first.is_none() || vitc.second.is_none()
            }
            _ => false,
        }
    }

    /// Whether this goes in a message of its own: WAIT, RESUME and RESPONSE SEGMENT.
    pub(super) const fn goes_alone(&self) -> bool {
        matches!(self, Self::Wait | Self::Resume | Self::ResponseSegment(_))
    }
}

/// One value of a device, carried in a response or loaded by WRITE (RP-013 pp.44 to 74).
///
/// # Examples
///
/// Reading a response in which device 1 says it is recording:
///
/// ```
/// use tutti_universal_sysex::{Read, read};
/// use tutti_universal_sysex::machine_control::{InformationField, RecordActivity};
///
/// // RECORD STATUS (4D), 1 byte, activity 1.
/// let bytes = [0xF0, 0x7F, 0x01, 0x07, 0x4D, 0x01, 0x01, 0xF7];
/// let message = tutti_ump::sysex7::Message::try_from(&bytes[..]).unwrap();
/// let Read::MachineControlResponse { from, fields } = read(message) else { panic!() };
///
/// assert_eq!(from.get(), 1);
/// let Some(InformationField::RecordStatus(status)) = fields.iter().next() else { panic!() };
/// assert_eq!(status.activity, RecordActivity::Recording);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InformationField {
    /// A time, in one of the time code fields (`01` to `0F`).
    TimeCode(TimeCodeName, StandardTimeCode),
    /// The short form of a time code field (`21` to `2F`): frames only.
    ShortTimeCode(TimeCodeName, StandardShortTimeCode),
    /// SIGNATURE (`40`): the version and what is supported.
    Signature(Signature),
    /// UPDATE RATE (`41`): the shortest time between updates, in frames.
    UpdateRate(U7),
    /// RESPONSE ERROR (`42`): fields that were asked for and that the device does not have.
    ResponseError(Sequence<InformationFieldName>),
    /// COMMAND ERROR (`43`): a command the device could not take.
    CommandError(ErrorReport),
    /// COMMAND ERROR LEVEL (`44`): `00` all errors disabled, `7F` all enabled.
    CommandErrorLevel(U7),
    /// TIME STANDARD (`45`): the frame rate.
    TimeStandard(crate::mtc::Rate),
    /// SELECTED TIME CODE SOURCE (`46`).
    SelectedTimeCodeSource(TimeCodeSource),
    /// SELECTED TIME CODE USERBITS (`47`): the spare data carried in time code.
    SelectedTimeCodeUserbits(UserBits),
    /// MOTION CONTROL TALLY (`48`): what the transport is doing.
    MotionControlTally(MotionControlTally),
    /// VELOCITY TALLY (`49`): the present speed.
    VelocityTally(Speed),
    /// STOP MODE (`4A`).
    StopMode(StopMode),
    /// FAST MODE (`4B`).
    FastMode(FastMode),
    /// RECORD MODE (`4C`).
    RecordMode(RecordMode),
    /// RECORD STATUS (`4D`).
    RecordStatus(RecordStatus),
    /// TRACK RECORD STATUS (`4E`): a bitmap of the tracks now in record.
    TrackRecordStatus(StandardTrackBitmap),
    /// TRACK RECORD READY (`4F`): the tracks armed for recording.
    TrackRecordReady(StandardTrackBitmap),
    /// GLOBAL MONITOR (`50`).
    GlobalMonitor(GlobalMonitor),
    /// RECORD MONITOR (`51`).
    RecordMonitor(RecordMonitor),
    /// TRACK SYNC MONITOR (`52`): the tracks monitoring in sync playback.
    TrackSyncMonitor(StandardTrackBitmap),
    /// TRACK INPUT MONITOR (`53`): the tracks monitoring their input.
    TrackInputMonitor(StandardTrackBitmap),
    /// STEP LENGTH (`54`): the length of one STEP, in hundredths of a frame.
    StepLength(U7),
    /// PLAY SPEED REFERENCE (`55`).
    PlaySpeedReference(PlaySpeedReference),
    /// FIXED SPEED (`56`): `3F` next lower, `40` medium, `41` next higher, `7F` as selected
    /// locally.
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
    /// TRACK MUTE (`62`): the muted tracks.
    TrackMute(StandardTrackBitmap),
    /// VITC INSERT ENABLE (`63`).
    VitcInsertEnable(VitcInsertEnable),
    /// RESPONSE SEGMENT (`64`): one piece of a response too long for one message.
    ResponseSegment(Segment),
    /// FAILURE (`65`): ASCII text for the controller to display.
    Failure(Fragment),
    /// WAIT (`7C`): the device asks the controller to stop sending for now.
    Wait,
    /// RESUME (`7F`): the controller may send again.
    Resume,
    /// A field the specification leaves undefined.
    Other(OtherField),
}
