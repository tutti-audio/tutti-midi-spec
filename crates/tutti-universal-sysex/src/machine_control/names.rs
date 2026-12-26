//! The names of the commands and information fields, and the columns of the index list of
//! RP-013 pp.17 to 20: each name's message type, and whether a field can be read and written.

use tutti_midi1::U7;

use super::values::Extension;

/// The kind of job a command or information field does: the type column of the index list
/// (RP-013 pp.17 to 20).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::machine_control::{CommandName, MessageType};
///
/// assert_eq!(
///     CommandName::PLAY.message_type(),
///     Some(MessageType::TransportControl)
/// );
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MessageType {
    /// Comm: the communication itself, as WAIT and GROUP.
    Communications,
    /// Ctrl: the transport, as PLAY, STOP and the track record fields.
    TransportControl,
    /// Evnt: actions triggered at a time.
    Event,
    /// Gen: the time code generator.
    Generator,
    /// I/O: reading, writing and error handling.
    ReadWrite,
    /// Sync: following a time code, the master's fields included.
    Synchronization,
    /// Math: arithmetic on time codes, and the registers it works on.
    Mathematics,
    /// MTC: the MIDI Time Code output and input.
    MidiTimeCode,
    /// Proc: stored command sequences.
    Procedure,
    /// Time: the device's own time code.
    TimeCode,
}

/// The name of a command: its code, in one of the three sets (RP-013 pp.5, 6 and 17).
///
/// # Examples
///
/// ```
/// use tutti_universal_sysex::machine_control::{Command, CommandName};
///
/// assert_eq!(Command::Stop.name(), CommandName::STOP);
/// assert_eq!(CommandName::STOP.code().get(), 0x01);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CommandName {
    extension: Extension,
    code: U7,
}

impl CommandName {
    /// `01`: STOP.
    pub const STOP: Self = Self::in_base(0x01);
    /// `02`: PLAY.
    pub const PLAY: Self = Self::in_base(0x02);
    /// `03`: DEFERRED PLAY.
    pub const DEFERRED_PLAY: Self = Self::in_base(0x03);
    /// `04`: FAST FORWARD.
    pub const FAST_FORWARD: Self = Self::in_base(0x04);
    /// `05`: REWIND.
    pub const REWIND: Self = Self::in_base(0x05);
    /// `06`: RECORD STROBE.
    pub const RECORD_STROBE: Self = Self::in_base(0x06);
    /// `07`: RECORD EXIT.
    pub const RECORD_EXIT: Self = Self::in_base(0x07);
    /// `08`: RECORD PAUSE.
    pub const RECORD_PAUSE: Self = Self::in_base(0x08);
    /// `09`: PAUSE.
    pub const PAUSE: Self = Self::in_base(0x09);
    /// `0A`: EJECT.
    pub const EJECT: Self = Self::in_base(0x0A);
    /// `0B`: CHASE.
    pub const CHASE: Self = Self::in_base(0x0B);
    /// `0C`: COMMAND ERROR RESET.
    pub const COMMAND_ERROR_RESET: Self = Self::in_base(0x0C);
    /// `0D`: MMC RESET.
    pub const MMC_RESET: Self = Self::in_base(0x0D);
    /// `40`: WRITE.
    pub const WRITE: Self = Self::in_base(0x40);
    /// `41`: MASKED WRITE.
    pub const MASKED_WRITE: Self = Self::in_base(0x41);
    /// `42`: READ.
    pub const READ: Self = Self::in_base(0x42);
    /// `43`: UPDATE.
    pub const UPDATE: Self = Self::in_base(0x43);
    /// `44`: LOCATE.
    pub const LOCATE: Self = Self::in_base(0x44);
    /// `45`: VARIABLE PLAY.
    pub const VARIABLE_PLAY: Self = Self::in_base(0x45);
    /// `46`: SEARCH.
    pub const SEARCH: Self = Self::in_base(0x46);
    /// `47`: SHUTTLE.
    pub const SHUTTLE: Self = Self::in_base(0x47);
    /// `48`: STEP.
    pub const STEP: Self = Self::in_base(0x48);
    /// `49`: ASSIGN SYSTEM MASTER.
    pub const ASSIGN_SYSTEM_MASTER: Self = Self::in_base(0x49);
    /// `4A`: GENERATOR COMMAND.
    pub const GENERATOR_COMMAND: Self = Self::in_base(0x4A);
    /// `4B`: MIDI TIME CODE COMMAND.
    pub const MIDI_TIME_CODE_COMMAND: Self = Self::in_base(0x4B);
    /// `4C`: MOVE.
    pub const MOVE: Self = Self::in_base(0x4C);
    /// `4D`: ADD.
    pub const ADD: Self = Self::in_base(0x4D);
    /// `4E`: SUBTRACT.
    pub const SUBTRACT: Self = Self::in_base(0x4E);
    /// `4F`: DROP FRAME ADJUST.
    pub const DROP_FRAME_ADJUST: Self = Self::in_base(0x4F);
    /// `50`: PROCEDURE.
    pub const PROCEDURE: Self = Self::in_base(0x50);
    /// `51`: EVENT.
    pub const EVENT: Self = Self::in_base(0x51);
    /// `52`: GROUP.
    pub const GROUP: Self = Self::in_base(0x52);
    /// `53`: COMMAND SEGMENT.
    pub const COMMAND_SEGMENT: Self = Self::in_base(0x53);
    /// `54`: DEFERRED VARIABLE PLAY.
    pub const DEFERRED_VARIABLE_PLAY: Self = Self::in_base(0x54);
    /// `55`: RECORD STROBE VARIABLE.
    pub const RECORD_STROBE_VARIABLE: Self = Self::in_base(0x55);
    /// `7C`: WAIT.
    pub const WAIT: Self = Self::in_base(0x7C);
    /// `7F`: RESUME.
    pub const RESUME: Self = Self::in_base(0x7F);

    const fn in_base(code: u8) -> Self {
        Self {
            extension: Extension::Base,
            code: U7::masked(code),
        }
    }

    /// Creates the name `code` in the set `extension`, or returns `None` for code 0.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::machine_control::{CommandName, Extension};
    ///
    /// let name = CommandName::new(Extension::Base, U7::new(0x02).unwrap());
    /// assert_eq!(name, Some(CommandName::PLAY));
    /// ```
    #[must_use]
    pub const fn new(extension: Extension, code: U7) -> Option<Self> {
        if code.get() == 0 {
            None
        } else {
            Some(Self { extension, code })
        }
    }

    /// The command code a name read from the wire stands for.
    pub(super) const fn from_name(name: InformationFieldName) -> Self {
        Self {
            extension: name.extension,
            code: name.code,
        }
    }

    /// The field name with the same set and code, which has the same place in a bitmap.
    pub(super) const fn in_field_set(self) -> InformationFieldName {
        InformationFieldName {
            extension: self.extension,
            code: self.code,
        }
    }

    /// Returns which set the name is in.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{CommandName, Extension};
    ///
    /// assert_eq!(CommandName::PLAY.extension(), Extension::Base);
    /// ```
    #[must_use]
    pub const fn extension(self) -> Extension {
        self.extension
    }

    /// Returns the last byte.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn code(self) -> U7 {
        self.code
    }

    /// Returns the command's message type, or `None` for a name the specification leaves
    /// undefined.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{CommandName, MessageType};
    ///
    /// assert_eq!(
    ///     CommandName::CHASE.message_type(),
    ///     Some(MessageType::Synchronization)
    /// );
    /// ```
    #[must_use]
    pub const fn message_type(self) -> Option<MessageType> {
        match self {
            Self::STOP
            | Self::PLAY
            | Self::DEFERRED_PLAY
            | Self::FAST_FORWARD
            | Self::REWIND
            | Self::RECORD_STROBE
            | Self::RECORD_EXIT
            | Self::RECORD_PAUSE
            | Self::PAUSE
            | Self::EJECT
            | Self::MMC_RESET
            | Self::LOCATE
            | Self::VARIABLE_PLAY
            | Self::SEARCH
            | Self::SHUTTLE
            | Self::STEP
            | Self::DEFERRED_VARIABLE_PLAY
            | Self::RECORD_STROBE_VARIABLE => Some(MessageType::TransportControl),
            Self::CHASE | Self::ASSIGN_SYSTEM_MASTER => Some(MessageType::Synchronization),
            Self::COMMAND_ERROR_RESET
            | Self::WRITE
            | Self::MASKED_WRITE
            | Self::READ
            | Self::UPDATE => Some(MessageType::ReadWrite),
            Self::GENERATOR_COMMAND => Some(MessageType::Generator),
            Self::MIDI_TIME_CODE_COMMAND => Some(MessageType::MidiTimeCode),
            Self::MOVE | Self::ADD | Self::SUBTRACT | Self::DROP_FRAME_ADJUST => {
                Some(MessageType::Mathematics)
            }
            Self::PROCEDURE => Some(MessageType::Procedure),
            Self::EVENT => Some(MessageType::Event),
            Self::GROUP | Self::COMMAND_SEGMENT | Self::WAIT | Self::RESUME => {
                Some(MessageType::Communications)
            }
            _ => None,
        }
    }
}

/// The name of an information field: its code, in one of the three sets (RP-013 pp.5, 6 and 17
/// to 20).
///
/// On the wire it is one to three bytes: zero, one or two `00` bytes, then a byte from `01` to
/// `7F`. Three zeros are not a name.
///
/// # Examples
///
/// SELECTED TIME CODE is code `01` of the base set, and its short form is `21`:
///
/// ```
/// use tutti_universal_sysex::machine_control::InformationFieldName;
///
/// let name = InformationFieldName::SELECTED_TIME_CODE;
/// assert_eq!(name.code().get(), 0x01);
/// let short = name.short_name().unwrap();
/// assert_eq!(short.code().get(), 0x21);
/// assert_eq!(short.standard_name(), name);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InformationFieldName {
    extension: Extension,
    code: U7,
}

/// The codes of the time code fields.
const TIME_CODES: core::ops::RangeInclusive<u8> = 0x01..=0x0F;
/// What the code of a short time code adds to that of its standard one.
const SHORT: u8 = 0x20;

impl InformationFieldName {
    /// `01`: SELECTED TIME CODE.
    pub const SELECTED_TIME_CODE: Self = Self::in_base(0x01);
    /// `02`: SELECTED MASTER CODE.
    pub const SELECTED_MASTER_CODE: Self = Self::in_base(0x02);
    /// `03`: REQUESTED OFFSET.
    pub const REQUESTED_OFFSET: Self = Self::in_base(0x03);
    /// `04`: ACTUAL OFFSET.
    pub const ACTUAL_OFFSET: Self = Self::in_base(0x04);
    /// `05`: LOCK DEVIATION.
    pub const LOCK_DEVIATION: Self = Self::in_base(0x05);
    /// `06`: GENERATOR TIME CODE.
    pub const GENERATOR_TIME_CODE: Self = Self::in_base(0x06);
    /// `07`: MIDI TIME CODE INPUT.
    pub const MIDI_TIME_CODE_INPUT: Self = Self::in_base(0x07);
    /// `08`: GP0.
    pub const GP0: Self = Self::in_base(0x08);
    /// `09`: GP1.
    pub const GP1: Self = Self::in_base(0x09);
    /// `0A`: GP2.
    pub const GP2: Self = Self::in_base(0x0A);
    /// `0B`: GP3.
    pub const GP3: Self = Self::in_base(0x0B);
    /// `0C`: GP4.
    pub const GP4: Self = Self::in_base(0x0C);
    /// `0D`: GP5.
    pub const GP5: Self = Self::in_base(0x0D);
    /// `0E`: GP6.
    pub const GP6: Self = Self::in_base(0x0E);
    /// `0F`: GP7.
    pub const GP7: Self = Self::in_base(0x0F);
    /// `40`: SIGNATURE.
    pub const SIGNATURE: Self = Self::in_base(0x40);
    /// `41`: UPDATE RATE.
    pub const UPDATE_RATE: Self = Self::in_base(0x41);
    /// `42`: RESPONSE ERROR.
    pub const RESPONSE_ERROR: Self = Self::in_base(0x42);
    /// `43`: COMMAND ERROR.
    pub const COMMAND_ERROR: Self = Self::in_base(0x43);
    /// `44`: COMMAND ERROR LEVEL.
    pub const COMMAND_ERROR_LEVEL: Self = Self::in_base(0x44);
    /// `45`: TIME STANDARD.
    pub const TIME_STANDARD: Self = Self::in_base(0x45);
    /// `46`: SELECTED TIME CODE SOURCE.
    pub const SELECTED_TIME_CODE_SOURCE: Self = Self::in_base(0x46);
    /// `47`: SELECTED TIME CODE USERBITS.
    pub const SELECTED_TIME_CODE_USERBITS: Self = Self::in_base(0x47);
    /// `48`: MOTION CONTROL TALLY.
    pub const MOTION_CONTROL_TALLY: Self = Self::in_base(0x48);
    /// `49`: VELOCITY TALLY.
    pub const VELOCITY_TALLY: Self = Self::in_base(0x49);
    /// `4A`: STOP MODE.
    pub const STOP_MODE: Self = Self::in_base(0x4A);
    /// `4B`: FAST MODE.
    pub const FAST_MODE: Self = Self::in_base(0x4B);
    /// `4C`: RECORD MODE.
    pub const RECORD_MODE: Self = Self::in_base(0x4C);
    /// `4D`: RECORD STATUS.
    pub const RECORD_STATUS: Self = Self::in_base(0x4D);
    /// `4E`: TRACK RECORD STATUS.
    pub const TRACK_RECORD_STATUS: Self = Self::in_base(0x4E);
    /// `4F`: TRACK RECORD READY.
    pub const TRACK_RECORD_READY: Self = Self::in_base(0x4F);
    /// `50`: GLOBAL MONITOR.
    pub const GLOBAL_MONITOR: Self = Self::in_base(0x50);
    /// `51`: RECORD MONITOR.
    pub const RECORD_MONITOR: Self = Self::in_base(0x51);
    /// `52`: TRACK SYNC MONITOR.
    pub const TRACK_SYNC_MONITOR: Self = Self::in_base(0x52);
    /// `53`: TRACK INPUT MONITOR.
    pub const TRACK_INPUT_MONITOR: Self = Self::in_base(0x53);
    /// `54`: STEP LENGTH.
    pub const STEP_LENGTH: Self = Self::in_base(0x54);
    /// `55`: PLAY SPEED REFERENCE.
    pub const PLAY_SPEED_REFERENCE: Self = Self::in_base(0x55);
    /// `56`: FIXED SPEED.
    pub const FIXED_SPEED: Self = Self::in_base(0x56);
    /// `57`: LIFTER DEFEAT.
    pub const LIFTER_DEFEAT: Self = Self::in_base(0x57);
    /// `58`: CONTROL DISABLE.
    pub const CONTROL_DISABLE: Self = Self::in_base(0x58);
    /// `59`: RESOLVED PLAY MODE.
    pub const RESOLVED_PLAY_MODE: Self = Self::in_base(0x59);
    /// `5A`: CHASE MODE.
    pub const CHASE_MODE: Self = Self::in_base(0x5A);
    /// `5B`: GENERATOR COMMAND TALLY.
    pub const GENERATOR_COMMAND_TALLY: Self = Self::in_base(0x5B);
    /// `5C`: GENERATOR SET UP.
    pub const GENERATOR_SET_UP: Self = Self::in_base(0x5C);
    /// `5D`: GENERATOR USERBITS.
    pub const GENERATOR_USERBITS: Self = Self::in_base(0x5D);
    /// `5E`: MIDI TIME CODE COMMAND TALLY.
    pub const MIDI_TIME_CODE_COMMAND_TALLY: Self = Self::in_base(0x5E);
    /// `5F`: MIDI TIME CODE SET UP.
    pub const MIDI_TIME_CODE_SET_UP: Self = Self::in_base(0x5F);
    /// `60`: PROCEDURE RESPONSE.
    pub const PROCEDURE_RESPONSE: Self = Self::in_base(0x60);
    /// `61`: EVENT RESPONSE.
    pub const EVENT_RESPONSE: Self = Self::in_base(0x61);
    /// `62`: TRACK MUTE.
    pub const TRACK_MUTE: Self = Self::in_base(0x62);
    /// `63`: VITC INSERT ENABLE.
    pub const VITC_INSERT_ENABLE: Self = Self::in_base(0x63);
    /// `64`: RESPONSE SEGMENT.
    pub const RESPONSE_SEGMENT: Self = Self::in_base(0x64);
    /// `65`: FAILURE.
    pub const FAILURE: Self = Self::in_base(0x65);
    /// `7C`: WAIT.
    pub const WAIT: Self = Self::in_base(0x7C);
    /// `7F`: RESUME.
    pub const RESUME: Self = Self::in_base(0x7F);

    /// `7F` as a name in UPDATE's END: every field.
    pub const ALL: Self = Self::in_base(0x7F);

    const fn in_base(code: u8) -> Self {
        Self {
            extension: Extension::Base,
            code: U7::masked(code),
        }
    }

    /// Creates the name `code` in the set `extension`, or returns `None` for code 0.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::machine_control::{Extension, InformationFieldName};
    ///
    /// let name = InformationFieldName::new(Extension::Base, U7::new(0x01).unwrap());
    /// assert_eq!(name, Some(InformationFieldName::SELECTED_TIME_CODE));
    /// assert_eq!(InformationFieldName::new(Extension::Base, U7::MIN), None);
    /// ```
    #[must_use]
    pub const fn new(extension: Extension, code: U7) -> Option<Self> {
        if code.get() == 0 {
            None
        } else {
            Some(Self { extension, code })
        }
    }

    /// Creates the name `code` in the base set, or returns `None` for 0.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::machine_control::InformationFieldName;
    ///
    /// let name = InformationFieldName::base(U7::new(0x08).unwrap());
    /// assert_eq!(name, Some(InformationFieldName::GP0));
    /// ```
    #[must_use]
    pub const fn base(code: U7) -> Option<Self> {
        Self::new(Extension::Base, code)
    }

    /// Returns which set the name is in.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{Extension, InformationFieldName};
    ///
    /// assert_eq!(InformationFieldName::GP0.extension(), Extension::Base);
    /// ```
    #[must_use]
    pub const fn extension(self) -> Extension {
        self.extension
    }

    /// Returns the last byte.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn code(self) -> U7 {
        self.code
    }

    /// Returns the five byte form of a short time code's name (`21` to `2F`), and any other name
    /// as it is.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub const fn standard_name(self) -> Self {
        let code = self.code.get();
        if matches!(self.extension, Extension::Base) && code > SHORT && code <= SHORT + 0x0F {
            Self::in_base(code - SHORT)
        } else {
            self
        }
    }

    /// Returns the name of a time code field's two byte form, or `None` for a name that is not
    /// one of `01` to `0F`.
    ///
    /// See [the type's example](Self#examples).
    #[must_use]
    pub fn short_name(self) -> Option<Self> {
        let code = self.code.get();
        (self.extension == Extension::Base && TIME_CODES.contains(&code))
            .then(|| Self::in_base(code + SHORT))
    }

    /// Returns the field's message type, or `None` for a name the specification leaves
    /// undefined. A short time code has the type of its standard one.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::{InformationFieldName, MessageType};
    ///
    /// assert_eq!(
    ///     InformationFieldName::GP0.message_type(),
    ///     Some(MessageType::Mathematics)
    /// );
    /// ```
    #[must_use]
    pub const fn message_type(self) -> Option<MessageType> {
        match self.standard_name() {
            Self::SELECTED_TIME_CODE
            | Self::TIME_STANDARD
            | Self::SELECTED_TIME_CODE_SOURCE
            | Self::SELECTED_TIME_CODE_USERBITS => Some(MessageType::TimeCode),
            Self::SELECTED_MASTER_CODE
            | Self::REQUESTED_OFFSET
            | Self::ACTUAL_OFFSET
            | Self::LOCK_DEVIATION
            | Self::RESOLVED_PLAY_MODE
            | Self::CHASE_MODE => Some(MessageType::Synchronization),
            Self::GENERATOR_TIME_CODE
            | Self::GENERATOR_COMMAND_TALLY
            | Self::GENERATOR_SET_UP
            | Self::GENERATOR_USERBITS
            | Self::VITC_INSERT_ENABLE => Some(MessageType::Generator),
            Self::MIDI_TIME_CODE_INPUT
            | Self::MIDI_TIME_CODE_COMMAND_TALLY
            | Self::MIDI_TIME_CODE_SET_UP => Some(MessageType::MidiTimeCode),
            Self::GP0
            | Self::GP1
            | Self::GP2
            | Self::GP3
            | Self::GP4
            | Self::GP5
            | Self::GP6
            | Self::GP7 => Some(MessageType::Mathematics),
            Self::SIGNATURE
            | Self::UPDATE_RATE
            | Self::RESPONSE_ERROR
            | Self::COMMAND_ERROR
            | Self::COMMAND_ERROR_LEVEL => Some(MessageType::ReadWrite),
            Self::MOTION_CONTROL_TALLY
            | Self::VELOCITY_TALLY
            | Self::STOP_MODE
            | Self::FAST_MODE
            | Self::RECORD_MODE
            | Self::RECORD_STATUS
            | Self::TRACK_RECORD_STATUS
            | Self::TRACK_RECORD_READY
            | Self::GLOBAL_MONITOR
            | Self::RECORD_MONITOR
            | Self::TRACK_SYNC_MONITOR
            | Self::TRACK_INPUT_MONITOR
            | Self::STEP_LENGTH
            | Self::PLAY_SPEED_REFERENCE
            | Self::FIXED_SPEED
            | Self::LIFTER_DEFEAT
            | Self::CONTROL_DISABLE
            | Self::TRACK_MUTE
            | Self::FAILURE => Some(MessageType::TransportControl),
            Self::PROCEDURE_RESPONSE => Some(MessageType::Procedure),
            Self::EVENT_RESPONSE => Some(MessageType::Event),
            Self::RESPONSE_SEGMENT | Self::WAIT | Self::RESUME => Some(MessageType::Communications),
            _ => None,
        }
    }

    /// Returns `true` if READ and UPDATE can ask for the field.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::InformationFieldName;
    ///
    /// assert!(InformationFieldName::SIGNATURE.is_readable());
    /// assert!(!InformationFieldName::FAILURE.is_readable());
    /// ```
    #[must_use]
    pub const fn is_readable(self) -> bool {
        matches!(
            self.standard_name(),
            Self::SELECTED_TIME_CODE
                | Self::SELECTED_MASTER_CODE
                | Self::REQUESTED_OFFSET
                | Self::ACTUAL_OFFSET
                | Self::LOCK_DEVIATION
                | Self::GENERATOR_TIME_CODE
                | Self::MIDI_TIME_CODE_INPUT
                | Self::GP0
                | Self::GP1
                | Self::GP2
                | Self::GP3
                | Self::GP4
                | Self::GP5
                | Self::GP6
                | Self::GP7
                | Self::SIGNATURE
                | Self::UPDATE_RATE
                | Self::COMMAND_ERROR
                | Self::COMMAND_ERROR_LEVEL
                | Self::TIME_STANDARD
                | Self::SELECTED_TIME_CODE_SOURCE
                | Self::SELECTED_TIME_CODE_USERBITS
                | Self::MOTION_CONTROL_TALLY
                | Self::VELOCITY_TALLY
                | Self::STOP_MODE
                | Self::FAST_MODE
                | Self::RECORD_MODE
                | Self::RECORD_STATUS
                | Self::TRACK_RECORD_STATUS
                | Self::TRACK_RECORD_READY
                | Self::GLOBAL_MONITOR
                | Self::RECORD_MONITOR
                | Self::TRACK_SYNC_MONITOR
                | Self::TRACK_INPUT_MONITOR
                | Self::STEP_LENGTH
                | Self::PLAY_SPEED_REFERENCE
                | Self::FIXED_SPEED
                | Self::LIFTER_DEFEAT
                | Self::CONTROL_DISABLE
                | Self::RESOLVED_PLAY_MODE
                | Self::CHASE_MODE
                | Self::GENERATOR_COMMAND_TALLY
                | Self::GENERATOR_SET_UP
                | Self::GENERATOR_USERBITS
                | Self::MIDI_TIME_CODE_COMMAND_TALLY
                | Self::MIDI_TIME_CODE_SET_UP
                | Self::PROCEDURE_RESPONSE
                | Self::EVENT_RESPONSE
                | Self::TRACK_MUTE
                | Self::VITC_INSERT_ENABLE
        )
    }

    /// Returns `true` if WRITE can load the field.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::machine_control::InformationFieldName;
    ///
    /// assert!(InformationFieldName::UPDATE_RATE.is_writable());
    /// assert!(!InformationFieldName::SIGNATURE.is_writable());
    /// ```
    #[must_use]
    pub const fn is_writable(self) -> bool {
        matches!(
            self,
            Self::SELECTED_TIME_CODE
                | Self::REQUESTED_OFFSET
                | Self::GENERATOR_TIME_CODE
                | Self::GP0
                | Self::GP1
                | Self::GP2
                | Self::GP3
                | Self::GP4
                | Self::GP5
                | Self::GP6
                | Self::GP7
                | Self::UPDATE_RATE
                | Self::COMMAND_ERROR_LEVEL
                | Self::TIME_STANDARD
                | Self::SELECTED_TIME_CODE_SOURCE
                | Self::STOP_MODE
                | Self::FAST_MODE
                | Self::RECORD_MODE
                | Self::TRACK_RECORD_READY
                | Self::GLOBAL_MONITOR
                | Self::RECORD_MONITOR
                | Self::TRACK_SYNC_MONITOR
                | Self::TRACK_INPUT_MONITOR
                | Self::STEP_LENGTH
                | Self::PLAY_SPEED_REFERENCE
                | Self::FIXED_SPEED
                | Self::LIFTER_DEFEAT
                | Self::CONTROL_DISABLE
                | Self::RESOLVED_PLAY_MODE
                | Self::CHASE_MODE
                | Self::GENERATOR_SET_UP
                | Self::GENERATOR_USERBITS
                | Self::MIDI_TIME_CODE_SET_UP
                | Self::TRACK_MUTE
                | Self::VITC_INSERT_ENABLE
        )
    }
}
