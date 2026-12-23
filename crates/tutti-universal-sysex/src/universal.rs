//! Universal System Exclusive messages (M1 pp.34 to 57): the ones an instrument
//! or a device inquiry reads, as typed values.
//!
//! [`read()`](fn@read) turns a whole SysEx message ([`tutti_ump::sysex7::Message`], which
//! `tutti_ump::sysex7::Assembler` hands out) into a [`Read`]. It keeps no state and does not
//! allocate. [`Reader`] reads these messages from a stream of UMP packets of one group and returns
//! the ones addressed to one device ID ([`DeviceId`]) or to all devices.
//!
//! # What is read
//!
//! - Identity Request and Identity Reply (the Device Inquiry, M1 p.40; the
//!   reply is a [`IdentityReply`](tutti_midi1::device_inquiry::IdentityReply)).
//! - General MIDI System On and Off (M1 p.52, `09 01` and `09 02`) and GM2 System On
//!   (GM2 section 4.9.1, `09 03`): [`gm::Mode`].
//! - MIDI Show Control (MSC 1.1.1, Real Time `02`): every command format and command of
//!   its index lists, the two-phase commit messages included, as [`show_control::Message`]. A two-phase
//!   commit message whose checksum does not hold is [`Read::BadChecksum`].
//! - File Dump (M1 pp.40 to 43, Non-Real Time `07`): the header, the data packet and the
//!   request, as [`file_dump::Message`]. Its handshake is the Sample Dump Standard's. A data packet
//!   whose checksum does not hold is [`Read::BadChecksum`].
//! - The MTC User Bits (Real Time `01 02`): [`mtc::user_bits::UserBits`].
//! - The Sample Dump Standard (M1 pp.35 to 39, Non-Real Time `01`, `02`, `03`, `7B` to
//!   `7F`) and the Sample Dump Extensions (`05`: the loop points of M1 p.37 and CA-019's
//!   extended header, extended loop points and sample names), as [`sample_dump::Message`]. A data
//!   packet whose checksum does not hold is [`Read::BadChecksum`].
//! - Notation Information (M1 pp.54 to 56, Real Time `03`): the Bar Number and the
//!   Time Signature, immediate and delayed, as [`notation_information::Message`].
//! - MTC Cueing (the MIDI Time Code specification, MIDI Cueing): the Set-Up messages
//!   (Non-Real Time `04`) as [`mtc::cueing::SetUp`] and the Real Time cueing messages (Real Time `05`)
//!   as [`mtc::cueing::Message`].
//! - Master Volume and Master Balance (M1 p.57, `04 01` and `04 02`).
//! - Master Fine Tuning and Master Coarse Tuning (CA-025, `04 03` and `04 04`).
//! - The MTC Full Message (Real Time `01 01`, M1 p.53 and T-9): a whole SMPTE
//!   position in one message, as [`mtc::Message::FullMessage`] of an [`mtc::TimeCode`].
//! - MIDI Machine Control (RP-013): Real Time `06` commands as `machine_control::Sequence<machine_control::Command>`
//!   and `07` responses as `machine_control::Sequence<machine_control::InformationField>` ([`Read::MachineControlResponse`]),
//!   with every command and information field of the specification typed
//!   ([`machine_control::Command`], [`machine_control::InformationField`]).
//! - The MIDI Tuning Standard (`08`): [`tuning::NonRealTime`] and [`tuning::RealTime`], with its
//!   [frequency data](crate::tuning::FrequencyData). A dump whose checksum does not hold is
//!   [`Read::BadChecksum`], not `Malformed`.
//!
//! Anything else Universal is [`Read::Unrecognized`] when its sub-id is not one of
//! these (a receiver ignores an ID it does not recognise, M1), and
//! [`Read::Malformed`] when its sub-id is one of these and the body is cut short or
//! has data bytes over. A manufacturer's SysEx id is [`Read::Manufacturer`]. None is an
//! error: a stream is never dropped for a message nobody here reads. MIDI-CI (`7E dev 0D`)
//! is Universal too and is `tutti-midi-ci`'s codec; here it is `Unrecognized`.
//!
//! # The device id
//!
//! `7F` is the all-call: every device responds whatever id it is set to
//! (M1 p.40). Any other id is for
//! the device that has it. A device with no id of its own to say is
//! [`DeviceId::DEFAULT`]; an instrument takes the messages addressed to it or to
//! all ([`Recipient`]). Master Volume and Balance keep the two apart, as M1
//! p.57 requires (a message on its own id and one on the All Call id are distinct).

/// Which Universal id a message opens with: `7E` Non-Real Time or `7F` Real Time (M1 p.34).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    /// Universal Real Time (`7F`).
    RealTime,
    /// Universal Non-Real Time (`7E`).
    NonRealTime,
}

/// The class of the Universal id `byte` (M1 p.34): `7E` is Non-Real Time and `7F` Real Time; any
/// other first byte is no Universal message.
fn timing_of(byte: u8) -> Option<Class> {
    match U7::new(byte).and_then(ManufacturerId::one_byte) {
        Some(ManufacturerId::UNIVERSAL_NON_REAL_TIME) => Some(Class::NonRealTime),
        Some(ManufacturerId::UNIVERSAL_REAL_TIME) => Some(Class::RealTime),
        _ => None,
    }
}

/// The Universal id that opens a message of `class`: the inverse of [`timing_of`].
const fn class_of(class: Class) -> ManufacturerId {
    match class {
        Class::RealTime => ManufacturerId::UNIVERSAL_REAL_TIME,
        Class::NonRealTime => ManufacturerId::UNIVERSAL_NON_REAL_TIME,
    }
}

mod read;
mod reader;
pub(crate) mod write;

use crate::controller_destination_setting;
use crate::device_control;
use crate::device_id::{DeviceId, Recipient};
use crate::dls;
use crate::file_dump;
use crate::file_reference;
use crate::general_information;
use crate::gm;
use crate::key_based_instrument_control;
use crate::machine_control::{self, Command, Sequence};
use crate::mobile_phone_control;
use crate::mtc;
use crate::notation_information;
use crate::sample_dump;
use crate::scalable_polyphony::MipTable;
use crate::show_control;
use crate::tuning;
use crate::visual_control;
use tutti_ump::sysex7;

pub use reader::Reader;
pub use write::{MAX_PAYLOAD, Payload};

use tutti_midi1::U7;
use tutti_midi1::sysex::ManufacturerId;

/// A Universal message that does not need to be handled at a particular time (first byte `0x7E`):
/// one variant for each kind of message, such as sample dumps, tuning or the Identity Request.
///
/// Specification: M1 p.34 and Table VIIa (T-8).
// Copy, and read on the audio thread: boxing the table or the changes would allocate there.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NonRealTime {
    /// A Sample Dump Standard message, a handshake or a Sample Dump Extension (`01`, `02`, `03`,
    /// `05` and `7B` to `7F`, M1 pp.35 to 39; CA-019).
    SampleDump(sample_dump::Message),
    /// An MTC Cueing Set-Up message (`04`, MTC section MIDI Cueing).
    MidiTimeCode(mtc::cueing::SetUp),
    /// Identity Request or Identity Reply (`06`, M1 p.40).
    GeneralInformation(general_information::Message),
    /// A File Dump message: header, data packet or request (`07`, M1 pp.40 to 43).
    FileDump(file_dump::Message),
    /// A MIDI Tuning Standard message (`08`, CA-020 and CA-021).
    MidiTuningStandard(tuning::NonRealTime),
    /// General MIDI System On or Off (`09`, M1 p.52).
    GeneralMidi(gm::Mode),
    /// A Downloadable Sounds control message (`0A`).
    Dls(dls::Message),
    /// A File Reference message (`0B`, CA-018 and CA-028).
    FileReference(file_reference::Message),
    /// A MIDI Visual Control data set (`0C 01`, RP-050).
    VisualControl(visual_control::Message),
}

/// A Universal message that should be handled as soon as it arrives (first byte `0x7F`): one
/// variant for each kind of message.
///
/// Specification: M1 p.34 and Table VIIa (T-9).
// Copy, and read on the audio thread: boxing the table or the changes would allocate there.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RealTime {
    /// An MTC Full Message or User Bits message (`01`, M1 p.53 and T-9).
    MidiTimeCode(mtc::Message),
    /// A MIDI Show Control command (`02`, MSC 1.1.1 section 2.1).
    ShowControl(show_control::Message),
    /// A Notation Information message (`03`, M1 pp.54 to 56).
    NotationInformation(notation_information::Message),
    /// A Device Control message (`04`).
    DeviceControl(device_control::Message),
    /// A Real Time MTC Cueing message (`05`, MTC section MIDI Cueing).
    MidiCueing(mtc::cueing::Message),
    /// MIDI Machine Control commands (`06`, RP-013 p.2). The header's recipient is the
    /// device_id: a device, a group or all.
    MachineControl(Sequence<Command>),
    /// A MIDI Tuning Standard message (`08`, CA-020 and CA-021).
    MidiTuningStandard(tuning::RealTime),
    /// Controller Destination Setting (`09`, CA-022).
    ControllerDestinationSetting(controller_destination_setting::Message),
    /// Key-Based Instrument Control (`0A 01`, CA-023).
    KeyBasedInstrumentControl(key_based_instrument_control::Message),
    /// The Scalable Polyphony MIDI MIP message (`0B 01`, SP-MIDI 1.0b section 2).
    ScalablePolyphony(MipTable),
    /// A Mobile Phone Control message (`0C 00`, RP-046).
    MobilePhoneControl(mobile_phone_control::Message),
}

/// A Universal System Exclusive message that an application can send: either Non-Real Time (first
/// byte `0x7E`) or Real Time (`0x7F`), then one variant for each group of sub-IDs (M1 p.34,
/// Table VIIa). Values are stored as they appear in the message; what they mean for sound or
/// timing is up to your application.
///
/// Messages that a device only receives, such as a Machine Control Response, and a truncated
/// Machine Control command, are not variants of this enum: see [`Read`].
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Universal {
    /// Universal Non-Real Time (`7E`).
    NonRealTime(NonRealTime),
    /// Universal Real Time (`7F`).
    RealTime(RealTime),
}

/// A Universal message and who its header names.
///
/// A Machine Control Response comes from a device, so it is no `Universal` and
/// has no recipient ([`Read::MachineControlResponse`]):
///
/// ```compile_fail,E0599
/// use tutti_universal_sysex::machine_control::{InformationField, Sequence};
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let _ = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::MachineControlResponse(Sequence::<InformationField>::new()),
/// };
/// ```
///
/// Specification: M1 p.34 and Table VIIa, the header `F0 <ID number> <device ID>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Addressed {
    /// The recipient in the header.
    pub device_id: Recipient,
    /// The message.
    pub message: Universal,
}

/// A checksum a message carries, by the rule its kind has.
///
/// Specification: M1 p.37, "Checksum"; MSC 1.1.1 section 6.5; RP-050 section 2.3.2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Checksum {
    /// The XOR of the bytes after `F0` up to the checksum, masked to seven bits: a tuning
    /// dump's (MTS), a Sample Dump or File Dump data packet's (M1 pp.37 and 42).
    Xor(U7),
    /// A Show Control two-phase commit message's: a sum of two-byte values ANDed with `7F7F`
    /// (MSC section 6.5).
    TwoPhase(show_control::Checksum),
    /// A MIDI Visual Control data set's: the byte that makes the address, the data and itself
    /// sum to zero in their low seven bits (RP-050 section 2.3.2).
    AddressSum(U7),
}

/// A message that failed its checksum.
///
/// Specification: M1 p.37, "Checksum"; MSC 1.1.1 section 6.5; RP-050 section 2.3.2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BadChecksum {
    /// The recipient in the header.
    pub device_id: Recipient,
    /// The checksum the bytes make.
    pub expected: Checksum,
    /// The checksum the message said, of the same kind.
    pub found: Checksum,
}

/// Why the body of a recognised Universal message does not parse
/// ([`Read::Malformed`]).
///
/// A field value the grammar's table does not define, or a byte count that disagrees with the
/// bytes, is a cause here, and the message is not delivered: its SysEx bytes are still the
/// `tutti_ump::sysex7::Message` the caller read it from, so a forwarder passes them on unchanged. Where a
/// specification reserves a value of a field in a message a receiver is to keep, the field is a
/// [`MaybeReserved`](tutti_ump::reserved::MaybeReserved) that holds it as [`Reserved`](tutti_ump::reserved::Reserved) instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum MalformedError {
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

/// The reasons a [`Read`] can fail to be an [`Addressed`] message, when converted with `TryFrom`.
///
/// [`TryFrom<Read>`](Addressed) gives it for every read that is not
/// [`Read::Universal`].
///
/// Specification: M1 p.34: a receiver ignores an ID it does not recognise.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A manufacturer's System Exclusive, not Universal.
    #[error("not a Universal System Exclusive message")]
    Manufacturer,
    /// Universal, with a sub-ID this crate does not read.
    #[error("a Universal message of a sub-ID this crate does not read")]
    Unrecognized,
    /// Universal, ending before its Device ID.
    #[error("a Universal message that ends before its device id")]
    HeaderTruncated,
    /// A recognised message whose body does not parse.
    #[error("a malformed message for {device_id:?}: {error}")]
    Malformed {
        /// Whose message it was.
        device_id: Recipient,
        /// What is wrong with the body.
        #[source]
        error: MalformedError,
    },
    /// A message whose checksum does not hold.
    #[error("a message whose checksum does not hold")]
    BadChecksum(BadChecksum),
    /// A Machine Control COMMAND SEGMENT that is a Segmentation Error.
    #[error("a Machine Control command segment that is not the whole of its message")]
    MachineControlSegmentation {
        /// Where the message was going.
        device_id: Recipient,
        /// The commands before the segment.
        before: machine_control::Sequence<machine_control::Command>,
    },
    /// A Machine Control Response, which a device sends and no [`Universal`] holds.
    #[error("a Machine Control response from {from:?}, which is no sendable message")]
    MachineControlResponse {
        /// The device that sent it.
        from: DeviceId,
        /// The information fields.
        fields: machine_control::Sequence<machine_control::InformationField>,
    },
}

impl TryFrom<Read> for Addressed {
    type Error = Error;

    /// The message of a [`Read::Universal`]; the [`Error`] of every other
    /// result.
    fn try_from(read: Read) -> Result<Self, Error> {
        match read {
            Read::Universal(addressed) => Ok(addressed),
            Read::MachineControlResponse { from, fields } => {
                Err(Error::MachineControlResponse { from, fields })
            }
            Read::MachineControlSegmentation { device_id, before } => {
                Err(Error::MachineControlSegmentation { device_id, before })
            }
            Read::BadChecksum(bad) => Err(Error::BadChecksum(bad)),
            Read::Unrecognized => Err(Error::Unrecognized),
            Read::Malformed { device_id, error } => Err(Error::Malformed { device_id, error }),
            Read::HeaderTruncated => Err(Error::HeaderTruncated),
            Read::Manufacturer => Err(Error::Manufacturer),
        }
    }
}

/// The result of [`read()`](fn@read) for one System Exclusive message: a Universal message, or a
/// reason it could not be returned as one.
///
/// Specification: M1 p.34 and Table VIIa (T-8, T-9).
// Copy, and read on the audio thread: boxing the table or the changes would allocate there.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Read {
    /// A Universal message an app can send.
    Universal(Addressed),
    /// A Machine Control Response (Real Time `07`, RP-013 p.2): the header's
    /// device ID is the source, and always a device's own. Written with
    /// [`machine_control::Sequence::<machine_control::InformationField>::payload`].
    MachineControlResponse {
        /// The device that sent it.
        from: DeviceId,
        /// The information fields.
        fields: machine_control::Sequence<machine_control::InformationField>,
    },
    /// A Machine Control Command message with a COMMAND SEGMENT that is not its
    /// first command (RP-013 p.40 a), or whose count is not exactly the bytes
    /// left in the message (b): the Segmentation Error of COMMAND ERROR
    /// ([`ErrorKind::Segmentation`](machine_control::ErrorKind::Segmentation)).
    /// It cancels de-segmentation. No sender names it.
    MachineControlSegmentation {
        /// Where the message was going.
        device_id: Recipient,
        /// The commands before the segment, whole and not yet acted on, and
        /// none when the segment is first.
        before: machine_control::Sequence<machine_control::Command>,
    },
    /// A message whose checksum field does not hold: a tuning dump (MTS, Checksum
    /// Calculation), a Sample Dump or File Dump data packet (M1 pp.37 and 42), or a Show
    /// Control two-phase commit message (MSC section 6.5). A tuning dump's spec says nothing of
    /// what a receiver does with one; a Sample Dump or File Dump receiver sends a NAK (M1 p.39),
    /// and a Show Control device an ABORT with [`StatusCode::CHECKSUM_ERROR`](crate::show_control::StatusCode::CHECKSUM_ERROR). An instrument does
    /// not apply it ([`Reader`] counts it, [`dropped`](Reader::dropped)).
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
        device_id: Recipient,
        /// What is wrong with the body.
        error: MalformedError,
    },
    /// Universal (`7E` or `7F`) that ends before its Device ID, so no one is named.
    HeaderTruncated,
    /// Not Universal: a manufacturer's System Exclusive.
    Manufacturer,
}

/// Reads one whole System Exclusive message.
///
/// # Examples
///
/// Reading a Master Volume message sent to all devices:
///
/// ```
/// use tutti_universal_sysex::Read;
/// use tutti_universal_sysex::device_control;
/// use tutti_universal_sysex::universal::RealTime;
/// use tutti_universal_sysex::{Universal, read};
///
/// // Master Volume, all-call, 0x3FFF (lsb first).
/// let bytes = [0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F, 0xF7];
/// let Read::Universal(addressed) = read(tutti_ump::sysex7::Message::try_from(&bytes[..]).unwrap()) else { panic!() };
/// assert_eq!(addressed.device_id, tutti_universal_sysex::Recipient::AllCall);
/// assert!(matches!(
///     addressed.message,
///     Universal::RealTime(RealTime::DeviceControl(device_control::Message::MasterVolume(v)))
///         if v.get() == 0x3FFF
/// ));
/// ```
#[must_use]
pub fn read<'a>(message: impl Into<sysex7::Payload<'a>>) -> Read {
    let payload = message.into().bytes();
    match payload.first().copied().and_then(timing_of) {
        Some(_) => read::parse(payload),
        None => Read::Manufacturer,
    }
}
