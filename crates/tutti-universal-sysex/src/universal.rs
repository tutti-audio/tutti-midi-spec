//! Universal System Exclusive messages (M1 pp.34 to 57): the ones an instrument
//! or a device inquiry reads, as typed values.
//!
//! [`read()`](fn@read) turns a whole SysEx message ([`tutti_ump::sysex7::Message`], which
//! `tutti_ump::sysex7::Assembler` hands out) into a [`UniversalRead`]. It is a pure parse of
//! one message: no state, no allocation. [`UniversalReader`] is the instrument's
//! edge: it takes every UMP of one Group, reassembles the SysEx7 packets, reads
//! the message and answers only the ones addressed to the instrument
//! ([`SysexDeviceId`]).
//!
//! # What is read
//!
//! - Identity Request and Identity Reply (the Device Inquiry, M1 p.40; the
//!   reply is a [`DeviceIdentity`]).
//! - General MIDI System On and Off (M1 p.52, `09 01` and `09 02`) and GM2 System On
//!   (GM2 section 4.9.1, `09 03`): [`GeneralMidiMode`].
//! - MIDI Show Control (MSC 1.1.1, Real Time `02`): every command format and command of
//!   its index lists, the two-phase commit messages included, as [`ShowControl`]. A two-phase
//!   commit message whose checksum does not hold is [`UniversalRead::BadChecksum`].
//! - File Dump (M1 pp.40 to 43, Non-Real Time `07`): the header, the data packet and the
//!   request, as [`FileDump`]. Its handshake is the Sample Dump Standard's. A data packet
//!   whose checksum does not hold is [`UniversalRead::BadChecksum`].
//! - The MTC User Bits (Real Time `01 02`): [`MtcUserBits`].
//! - The Sample Dump Standard (M1 pp.35 to 39, Non-Real Time `01`, `02`, `03`, `7B` to
//!   `7F`) and the Sample Dump Extensions (`05`: the loop points of M1 p.37 and CA-019's
//!   extended header, extended loop points and sample names), as [`SampleDump`]. A data
//!   packet whose checksum does not hold is [`UniversalRead::BadChecksum`].
//! - Notation Information (M1 pp.54 to 56, Real Time `03`): the Bar Number and the
//!   Time Signature, immediate and delayed, as [`Notation`].
//! - MTC Cueing (the MIDI Time Code specification, MIDI Cueing): the Set-Up messages
//!   (Non-Real Time `04`) as [`MtcSetUp`] and the Real Time cueing messages (Real Time `05`)
//!   as [`MtcCueing`].
//! - Master Volume and Master Balance (M1 p.57, `04 01` and `04 02`).
//! - Master Fine Tuning and Master Coarse Tuning (CA-025, `04 03` and `04 04`).
//! - The MTC Full Message (Real Time `01 01`, M1 p.53 and T-9): a whole SMPTE
//!   position in one message, as [`Universal::MtcFullMessage`] of an [`MtcTimeCode`].
//! - MIDI Machine Control (RP-013): Real Time `06` commands as `MmcSequence<MmcCommand>`
//!   and `07` responses as `MmcSequence<MmcInfoField>` ([`UniversalRead::MachineControlResponse`]),
//!   with every command and information field of the specification typed
//!   ([`MmcCommand`], [`MmcInfoField`]).
//! - The MIDI Tuning Standard (`08`): [`TuningMessage`], with its
//!   [frequency data](crate::TuningFrequency). A dump whose checksum does not hold is
//!   [`UniversalRead::BadChecksum`], not `Malformed`.
//!
//! Anything else Universal is [`UniversalRead::Unrecognized`] when its sub-id is not one of
//! these (a receiver ignores an ID it does not recognise, M1), and
//! [`UniversalRead::Malformed`] when its sub-id is one of these and the body is cut short or
//! has data bytes over. A manufacturer's SysEx id is [`UniversalRead::Foreign`]. None is an
//! error: a stream is never dropped for a message nobody here reads. MIDI-CI (`7E dev 0D`)
//! is Universal too and is `tutti-midi-ci`'s codec; here it is `Unrecognized`.
//!
//! # The device id
//!
//! `7F` is the all-call: every device responds whatever id it is set to
//! (M1 p.40). Any other id is for
//! the device that has it. A device with no id of its own to say is
//! [`SysexDeviceId::DEFAULT`]; an instrument takes the messages addressed to it or to
//! all ([`Addressee`](crate::Addressee)). Master Volume and Balance keep the two apart, as M1
//! p.57 requires (a message on its own id and one on the All Call id are distinct).

/// The payload of an Identity Request to every device, between `F0` and `F7`
/// (M1 p.40): Universal Non-Real Time, device id `7F` (every device should
/// answer, whatever its own device id), General Information `06`, Identity
/// Request `01`.
pub const IDENTITY_REQUEST: [u8; 4] = [
    ManufacturerId::UNIVERSAL_NON_REAL_TIME.sysex_bytes()[0].get(),
    0x7F,
    0x06,
    0x01,
];

/// Which Universal id a message opens with: `7E` Non-Real Time or `7F` Real Time (M1 p.34).
///
/// The specification has no noun for this pair, only the two names "Universal Non-Real Time" and
/// "Universal Real Time" of the ids; this is the name of what they differ in. For a tuning
/// message it is also the property CA-020 names: whether sounding notes follow the change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Timing {
    /// Universal Real Time (`7F`): sounding notes follow at once.
    RealTime,
    /// Universal Non-Real Time (`7E`): a setup message; sounding notes are
    /// left, the next Note On has it.
    NonRealTime,
}

/// The timing of the Universal id `byte` (M1 p.34): `7E` is Non-Real Time and `7F` Real Time;
/// any other first byte is no Universal message.
fn timing_of(byte: u8) -> Option<Timing> {
    match U7::new(byte).and_then(ManufacturerId::one_byte) {
        Some(ManufacturerId::UNIVERSAL_NON_REAL_TIME) => Some(Timing::NonRealTime),
        Some(ManufacturerId::UNIVERSAL_REAL_TIME) => Some(Timing::RealTime),
        _ => None,
    }
}

/// The Universal id that opens a message of `timing`: the inverse of [`timing_of`].
const fn class_of(timing: Timing) -> ManufacturerId {
    match timing {
        Timing::RealTime => ManufacturerId::UNIVERSAL_REAL_TIME,
        Timing::NonRealTime => ManufacturerId::UNIVERSAL_NON_REAL_TIME,
    }
}

mod read;
mod reader;
pub(crate) mod write;

use crate::controller_destination::ControllerDestination;
use crate::device_id::{Recipient, SysexDeviceId};
use crate::dls::DlsControl;
use crate::file_dump::FileDump;
use crate::file_reference::FileReference;
use crate::global_parameter::GlobalParameterControl;
use crate::key_based::KeyBasedControl;
use crate::machine_control::{MmcCommand, MmcInfoField, MmcSequence};
use crate::mobile_phone::MobilePhoneControl;
use crate::mtc::MtcTimeCode;
use crate::mtc::cueing::{MtcCueing, MtcSetUp};
use crate::mtc::user_bits::MtcUserBits;
use crate::notation::Notation;
use crate::sample_dump::SampleDump;
use crate::scalable_polyphony::MipTable;
use crate::show_control::{ShowChecksum, ShowControl};
use crate::tuning::TuningMessage;
use crate::visual_control::VisualControl;
use tutti_ump::sysex7;

pub use reader::{Heard, UniversalReader};
pub use write::{UNIVERSAL_MAX_PAYLOAD, UniversalPayload};

use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{U7, U14};

use tutti_midi1::identity::DeviceIdentity;

/// General MIDI System On or Off: the Universal Non-Real Time General MIDI messages
/// (sub-ID#1 `09`; M1 p.52 for Level 1, GM2 section 4.9 for Level 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GeneralMidiMode {
    /// `09 01`, GM1 System On (M1 p.52; GM2 section 4.9.2): the device goes to General
    /// MIDI System Level 1's initial status.
    On,
    /// `09 02`, GM System Off (M1 p.52; GM2 section 4.9.3): a device with another
    /// initialized mode returns to it; a device that is exclusively GM ignores it.
    Off,
    /// `09 03`, GM2 System On (GM2 section 4.9.1): the device goes to General MIDI System
    /// Level 2's initial status.
    Level2On,
}

/// A Universal message an app sends and a receiver reads: every variant has a
/// payload ([`Addressed::payload`]). Fields are the wire's values, in the type
/// that holds them; what a value means (a curve, a displacement) is the
/// consumer's.
///
/// What a receiver hears and no sender names is a [`UniversalRead`] of its own:
/// a Machine Control Response and a truncated Machine Control command.
// Copy, and read on the audio thread: boxing the table or the changes would allocate there.
#[allow(clippy::large_enum_variant)]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Universal {
    /// Identity Request (`06 01`, M1 p.40).
    IdentityRequest,
    /// Identity Reply (`06 02`, M1 p.40).
    IdentityReply(DeviceIdentity),
    /// General MIDI System On or Off (`09`, M1 p.52).
    GeneralMidi(GeneralMidiMode),
    /// Master Volume (`04 01`, M1 p.57): 14 bits, `0` is off.
    MasterVolume(U14),
    /// Master Balance (`04 02`, M1 p.57): 14 bits, `0` is hard left and
    /// `0x3FFF` hard right.
    MasterBalance(U14),
    /// Master Fine Tuning (`04 03`, CA-025): 14 bits, `0x2000` is A440 and a
    /// step is 100/8192 cents.
    MasterFineTuning(U14),
    /// Master Coarse Tuning (`04 04`, CA-025): the MSB, `0x40` is A440 and a
    /// step is a semitone.
    MasterCoarseTuning(U7),
    /// A MIDI Tuning Standard message (`08`, CA-020 and CA-021).
    Tuning(TuningMessage),
    /// An MTC Full Message (Real Time `01 01`, M1 p.53 and T-9).
    MtcFullMessage(MtcTimeCode),
    /// MIDI Machine Control commands (Real Time `06`, RP-013 p.2). The
    /// header's recipient is the destination: a device, a group or all.
    MachineControl(crate::machine_control::MmcSequence<MmcCommand>),
    /// A MIDI Show Control command (Real Time `02`, MSC 1.1.1 section 2.1).
    ShowControl(ShowControl),
    /// A Sample Dump Standard message, a handshake or a Sample Dump Extension (Non-Real
    /// Time `01`, `02`, `03`, `05` and `7B` to `7F`, M1 pp.35 to 39; CA-019).
    SampleDump(SampleDump),
    /// A Notation Information message (Real Time `03`, M1 pp.54 to 56).
    Notation(Notation),
    /// An MTC Cueing Set-Up message (Non-Real Time `04`, MTC section MIDI Cueing).
    MtcSetUp(MtcSetUp),
    /// A Real Time MTC Cueing message (Real Time `05`, MTC section MIDI Cueing).
    MtcCueing(MtcCueing),
    /// A File Dump message: header, data packet or request (Non-Real Time `07`, M1 pp.40 to 43).
    FileDump(FileDump),
    /// The MTC User Bits message (Real Time `01 02`, MTC section User Bits).
    MtcUserBits(MtcUserBits),
    /// A Downloadable Sounds control message (Non-Real Time `0A`).
    Dls(DlsControl),
    /// A File Reference message (Non-Real Time `0B`, CA-018 and CA-028).
    FileReference(FileReference),
    /// A MIDI Visual Control data set (Non-Real Time `0C 01`, RP-050).
    VisualControl(VisualControl),
    /// Global Parameter Control (Real Time `04 05`, CA-024).
    GlobalParameter(GlobalParameterControl),
    /// Controller Destination Setting (Real Time `09`, CA-022).
    ControllerDestination(ControllerDestination),
    /// Key-Based Instrument Control (Real Time `0A 01`, CA-023).
    KeyBasedControl(KeyBasedControl),
    /// The Scalable Polyphony MIDI MIP message (Real Time `0B 01`, SP-MIDI 1.0b section 2).
    ScalablePolyphony(MipTable),
    /// A Mobile Phone Control message (Real Time `0C 00`, RP-046).
    MobilePhone(MobilePhoneControl),
}

/// A Universal message and who its header names.
///
/// A Machine Control Response comes from a device, so it is no `Universal` and
/// has no recipient ([`UniversalRead::MachineControlResponse`]):
///
/// ```compile_fail,E0599
/// use tutti_universal_sysex::machine_control::{MmcInfoField, MmcSequence};
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let _ = Addressed {
///     destination: Recipient::AllCall,
///     message: Universal::MachineControlResponse(MmcSequence::<MmcInfoField>::new()),
/// };
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Addressed {
    /// The recipient in the header.
    pub destination: Recipient,
    /// The message.
    pub message: Universal,
}

/// A checksum a message carries, by the rule its kind has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Checksum {
    /// The XOR of the bytes after `F0` up to the checksum, masked to seven bits: a tuning
    /// dump's (MTS), a Sample Dump or File Dump data packet's (M1 pp.37 and 42).
    Xor(U7),
    /// A Show Control two-phase commit message's: a sum of two-byte values ANDed with `7F7F`
    /// (MSC section 6.5).
    TwoPhase(ShowChecksum),
    /// A MIDI Visual Control data set's: the byte that makes the address, the data and itself
    /// sum to zero in their low seven bits (RP-050 section 2.3.2).
    AddressSum(U7),
}

/// A message that failed its checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BadChecksum {
    /// The recipient in the header.
    pub destination: Recipient,
    /// The checksum the bytes make.
    pub expected: Checksum,
    /// The checksum the message said, of the same kind.
    pub found: Checksum,
}

/// Why the body of a recognised Universal message does not parse
/// ([`UniversalRead::Malformed`]).
///
/// A field value the grammar's table does not define, or a byte count that disagrees with the
/// bytes, is a cause here, and the message is not delivered: its SysEx bytes are still the
/// `tutti_ump::sysex7::Message` the caller read it from, so a forwarder passes them on unchanged. Where a
/// specification reserves a value of a field in a message a receiver is to keep, the field is a
/// [`Field`](tutti_ump::reserved::Field) that holds it as [`Reserved`](tutti_ump::reserved::Reserved) instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Malformation {
    /// The message ends inside its body.
    #[error("the message ends inside its body")]
    Truncated,
    /// Bytes remain after the body's last field.
    #[error("bytes remain after the end of the message")]
    TrailingBytes,
    /// A field holds a value its table does not define, or a count that disagrees with the
    /// bytes that follow it.
    #[error("a field holds a value the specification does not define")]
    Field,
}

/// Why a [`UniversalRead`] is no [`Addressed`] message: the outcomes that carry none.
///
/// [`TryFrom<UniversalRead>`](Addressed) gives it for every read that is not
/// [`UniversalRead::Universal`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum UniversalError {
    /// A manufacturer's System Exclusive, not Universal.
    #[error("not a Universal System Exclusive message")]
    Foreign,
    /// Universal, with a sub-ID this crate does not read.
    #[error("a Universal message of a sub-ID this crate does not read")]
    Unrecognized,
    /// Universal, ending before its Device ID.
    #[error("a Universal message that ends before its device id")]
    HeaderTruncated,
    /// A recognised message whose body does not parse.
    #[error("a malformed message for {destination:?}: {cause}")]
    Malformed {
        /// Whose message it was.
        destination: Recipient,
        /// What is wrong with the body.
        cause: Malformation,
    },
    /// A message whose checksum does not hold.
    #[error("a message whose checksum does not hold")]
    BadChecksum(BadChecksum),
    /// A Machine Control Command cut short in a COMMAND SEGMENT.
    #[error("a Machine Control command cut short in a command segment")]
    MachineControlTruncated {
        /// Where the message was going.
        destination: Recipient,
        /// The commands before the segment.
        before: MmcSequence<MmcCommand>,
    },
    /// A Machine Control Response, which a device sends and no [`Universal`] holds.
    #[error("a Machine Control response from {from:?}, which is no sendable message")]
    MachineControlResponse {
        /// The device that sent it.
        from: SysexDeviceId,
        /// The information fields.
        fields: MmcSequence<MmcInfoField>,
    },
}

impl TryFrom<UniversalRead> for Addressed {
    type Error = UniversalError;

    /// The message of a [`UniversalRead::Universal`]; the [`UniversalError`] of every other
    /// outcome.
    fn try_from(read: UniversalRead) -> Result<Self, UniversalError> {
        match read {
            UniversalRead::Universal(addressed) => Ok(addressed),
            UniversalRead::MachineControlResponse { from, fields } => {
                Err(UniversalError::MachineControlResponse { from, fields })
            }
            UniversalRead::MachineControlTruncated {
                destination,
                before,
            } => Err(UniversalError::MachineControlTruncated {
                destination,
                before,
            }),
            UniversalRead::BadChecksum(bad) => Err(UniversalError::BadChecksum(bad)),
            UniversalRead::Unrecognized => Err(UniversalError::Unrecognized),
            UniversalRead::Malformed { destination, cause } => {
                Err(UniversalError::Malformed { destination, cause })
            }
            UniversalRead::HeaderTruncated => Err(UniversalError::HeaderTruncated),
            UniversalRead::Foreign => Err(UniversalError::Foreign),
        }
    }
}

/// What [`read()`](fn@read) made of one SysEx message.
// Copy, and read on the audio thread: boxing the table or the changes would allocate there.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UniversalRead {
    /// A Universal message an app can send.
    Universal(Addressed),
    /// A Machine Control Response (Real Time `07`, RP-013 p.2): the header's
    /// device ID is the source, and always a device's own. Written with
    /// [`MmcSequence::<MmcInfoField>::payload`].
    MachineControlResponse {
        /// The device that sent it.
        from: SysexDeviceId,
        /// The information fields.
        fields: MmcSequence<MmcInfoField>,
    },
    /// A Machine Control Command message that ends in a COMMAND SEGMENT whose
    /// count is more than the bytes left in the message (RP-013 p.40 b): the
    /// segment was cut short. No sender names it.
    MachineControlTruncated {
        /// Where the message was going.
        destination: Recipient,
        /// The commands before the segment, whole and not yet acted on, and
        /// none when the segment is first.
        before: MmcSequence<MmcCommand>,
    },
    /// A message whose checksum field does not hold: a tuning dump (MTS, Checksum
    /// Calculation), a Sample Dump or File Dump data packet (M1 pp.37 and 42), or a Show
    /// Control two-phase commit message (MSC section 6.5). A tuning dump's spec says nothing of
    /// what a receiver does with one; a Sample Dump or File Dump receiver sends a NAK (M1 p.39),
    /// and a Show Control device an ABORT with [`ShowStatus::CHECKSUM_ERROR`](crate::show_control::ShowStatus::CHECKSUM_ERROR). An instrument does
    /// not apply it ([`UniversalReader`] counts it, [`dropped`](UniversalReader::dropped)).
    BadChecksum(BadChecksum),
    /// Universal (`7E` or `7F`) with a sub-ID this crate does not read: MIDI-CI (`0D`), an MSC
    /// command format or command the specification leaves undefined and the rest. A receiver that does not recognise the
    /// ID ignores the message (M1, Universal System Exclusive), so it is no loss.
    Unrecognized,
    /// Universal (`7E` or `7F`) with a sub-ID this crate reads, whose body does not parse:
    /// cut short, with bytes after its end, or a field out of range. A message that ends
    /// before its sub-ID is malformed too.
    Malformed {
        /// The recipient in the header: whose message it was.
        destination: Recipient,
        /// What is wrong with the body.
        cause: Malformation,
    },
    /// Universal (`7E` or `7F`) that ends before its Device ID, so no one is named.
    HeaderTruncated,
    /// Not Universal: a manufacturer's System Exclusive.
    Foreign,
}

/// Reads one whole System Exclusive message.
///
/// ```
/// use tutti_universal_sysex::{UniversalRead, Universal, read};
///
/// // Master Volume, all-call, 0x3FFF (lsb first).
/// let bytes = [0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F, 0xF7];
/// let UniversalRead::Universal(heard) = read(tutti_ump::sysex7::Message::try_from(&bytes[..]).unwrap()) else { panic!() };
/// assert_eq!(heard.destination, tutti_universal_sysex::Recipient::AllCall);
/// assert!(matches!(heard.message, Universal::MasterVolume(v) if v.get() == 0x3FFF));
/// ```
#[must_use]
pub fn read<'a>(message: impl Into<sysex7::Payload<'a>>) -> UniversalRead {
    let payload = message.into().bytes();
    match payload.first().copied().and_then(timing_of) {
        Some(_) => read::parse(payload),
        None => UniversalRead::Foreign,
    }
}
