//! The Universal System Exclusive messages as typed values, and how to read them.
//!
//! [`read()`](fn@read) turns one whole SysEx message ([`tutti_ump::sysex7::Message`], which
//! `tutti_ump::sysex7::Assembler` hands out) into a [`Read`]. It keeps no state and does not
//! allocate. [`Reader`] does the same for a stream of UMP packets (MIDI 2.0's packet format) of one
//! group, and returns only the messages for one device.
//!
//! A message starts `F0`, then `7E` (not tied to a moment) or `7F` (*Real Time*, act on it now),
//! then the device ID, then a number that says what kind it is (the *sub-ID*).
//!
//! # What is read
//!
//! - **Device Inquiry** (M1 p.40): "what are you?" and the answer, an
//!   [`IdentityReply`](tutti_midi1::device_inquiry::IdentityReply).
//! - **General MIDI** System On and Off (M1 p.52, `09 01` and `09 02`) and GM2 System On (GM2
//!   section 4.9.1, `09 03`): [`gm::Mode`].
//! - **Device Control**: Master Volume and Balance (M1 p.57, `04 01` and `04 02`), Master Fine and
//!   Coarse Tuning (CA-025, `04 03` and `04 04`), and Global Parameter Control (CA-024).
//! - **MIDI Time Code**: the Full Message (Real Time `01 01`, M1 p.53 and T-9), a whole position in
//!   one message, as [`mtc::Message::FullMessage`], and the User Bits (`01 02`) as
//!   [`mtc::user_bits::UserBits`].
//! - **MTC Cueing** (the MIDI Time Code specification, MIDI Cueing): Set-Up messages (Non-Real Time
//!   `04`) as [`mtc::cueing::SetUp`], and Real Time cues (`05`) as [`mtc::cueing::Message`].
//! - **MIDI Machine Control** (RP-013): commands (Real Time `06`) and responses (`07`), with every
//!   command and information field of the specification typed
//!   ([`machine_control::Command`], [`machine_control::InformationField`]).
//! - **MIDI Show Control** (MSC 1.1.1, Real Time `02`): every command format and command of its
//!   index lists, the two-phase commit messages included, as [`show_control::Message`].
//! - **MIDI Tuning Standard** (`08`): [`tuning::NonRealTime`] and [`tuning::RealTime`], with its
//!   [frequency data](crate::tuning::FrequencyData).
//! - **Sample Dump** (M1 pp.35 to 39, `01`, `02`, `03`, `7B` to `7F`) and its extensions (`05`:
//!   M1 p.37 loop points and CA-019), as [`sample_dump::Message`].
//! - **File Dump** (M1 pp.40 to 43, `07`), as [`file_dump::Message`]. It uses the Sample Dump's
//!   handshake.
//! - **Notation Information** (M1 pp.54 to 56, Real Time `03`): bar numbers and time signatures, as
//!   [`notation_information::Message`].
//!
//! # Messages that do not come through
//!
//! A *checksum* is a byte computed from the others, to catch damage. A tuning dump, a Sample or
//! File Dump data packet, or a two-phase commit message whose checksum is wrong is
//! [`Read::BadChecksum`].
//!
//! A Universal message with a sub-ID not listed in [`Universal`] is [`Read::Unrecognized`]. A
//! receiver ignores an ID it does not know (M1). MIDI-CI (`7E dev 0D`) is one of these: the
//! `tutti-midi-ci` crate reads it.
//!
//! A known sub-ID whose body is cut short, or has bytes left over, is [`Read::Malformed`]. A
//! manufacturer's SysEx is [`Read::Manufacturer`]. None of these is an error: a stream is never
//! dropped for a message nobody here reads.
//!
//! # The device ID
//!
//! Every message names who it is for. `7F` is the *all-call*: every device responds, whatever its
//! own ID (M1 p.40). Any other ID is for the device that has it.
//!
//! A device with no ID set uses [`DeviceId::DEFAULT`]. An instrument takes the messages addressed
//! to it or to all ([`Recipient`]). Master Volume and Balance keep the two apart, as M1 p.57
//! requires.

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

pub use reader::{Packet, Reader, Received};
pub use write::{MAX_PAYLOAD, Payload};

use tutti_midi1::U7;
use tutti_midi1::sysex::ManufacturerId;

/// A Universal message that is not tied to a moment (first byte `7E`), such as a sample dump or an
/// Identity Request.
///
/// Specification: M1 p.34 and Table VIIa (T-8).
// Copy, and read on the audio thread: boxing the table or the changes would allocate there.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NonRealTime {
    /// Part of a sample transfer: the Sample Dump Standard and its extensions (`01`, `02`, `03`,
    /// `05` and `7B` to `7F`, M1 pp.35 to 39; CA-019).
    SampleDump(sample_dump::Message),
    /// A cue set up ahead of time (MTC Cueing, `04`, MTC section MIDI Cueing).
    MidiTimeCode(mtc::cueing::SetUp),
    /// Asking a device what it is, or its answer (`06`, M1 p.40).
    GeneralInformation(general_information::Message),
    /// Part of a file transfer (`07`, M1 pp.40 to 43).
    FileDump(file_dump::Message),
    /// Tuning data, set up ahead of the notes (`08`, CA-020 and CA-021).
    MidiTuningStandard(tuning::NonRealTime),
    /// General MIDI System On or Off (`09`, M1 p.52).
    GeneralMidi(gm::Mode),
    /// Downloadable Sounds, loadable instrument sounds, turned on or off (`0A`).
    Dls(dls::Message),
    /// Pointing a device at a file to open (`0B`, CA-018 and CA-028).
    FileReference(file_reference::Message),
    /// Settings for video effects (MIDI Visual Control, `0C 01`, RP-050).
    VisualControl(visual_control::Message),
}

/// A Universal message to act on as soon as it arrives (first byte `7F`).
///
/// Specification: M1 p.34 and Table VIIa (T-9).
// Copy, and read on the audio thread: boxing the table or the changes would allocate there.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RealTime {
    /// The position of a tape or film (MTC, `01`, M1 p.53 and T-9).
    MidiTimeCode(mtc::Message),
    /// A cue for lights, sound or stage machinery (MIDI Show Control, `02`, MSC 1.1.1 section 2.1).
    ShowControl(show_control::Message),
    /// A bar number or time signature (Notation Information, `03`, M1 pp.54 to 56).
    NotationInformation(notation_information::Message),
    /// Master volume, balance, tuning and the like (Device Control, `04`).
    DeviceControl(device_control::Message),
    /// A cue to act on now (MTC Cueing, `05`, MTC section MIDI Cueing).
    MidiCueing(mtc::cueing::Message),
    /// Commands to a tape machine or recorder (MIDI Machine Control, `06`, RP-013 p.2). The
    /// header's recipient is the device_id: a device, a group or all.
    MachineControl(Sequence<Command>),
    /// A retuning that sounding notes follow (MIDI Tuning, `08`, CA-020 and CA-021).
    MidiTuningStandard(tuning::RealTime),
    /// What a controller or pressure changes in the sound (Controller Destination Setting, `09`,
    /// CA-022).
    ControllerDestinationSetting(controller_destination_setting::Message),
    /// Controls for one drum or key (Key-Based Instrument Control, `0A 01`, CA-023).
    KeyBasedInstrumentControl(key_based_instrument_control::Message),
    /// Which channels to keep when a device runs out of voices (Scalable Polyphony MIP, `0B 01`,
    /// SP-MIDI 1.0b section 2).
    ScalablePolyphony(MipTable),
    /// Control of a phone's lights and vibration (Mobile Phone Control, `0C 00`, RP-046).
    MobilePhoneControl(mobile_phone_control::Message),
}

/// Any Universal message that an application can send.
///
/// The first level is Non-Real Time (`7E`) or Real Time (`7F`), then there is one variant for each
/// kind of message (M1 p.34, Table VIIa). Values are stored as they appear in the message; what
/// they do to sound or timing is up to your application.
///
/// Messages that only a device sends, such as a Machine Control Response, are not here, and nor is
/// a command message with an error in it: see [`Read`].
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Universal {
    /// Universal Non-Real Time (`7E`).
    NonRealTime(NonRealTime),
    /// Universal Real Time (`7F`).
    RealTime(RealTime),
}

impl Universal {
    /// The tuning bank and program a MIDI Tuning Standard message stores into, or `None` for
    /// a message that stores into no tuning program: a request, a Scale/Octave Tuning of
    /// channels, or anything else. A message without a bank is for bank 0.
    ///
    /// It says where the message is for. A receiver with no room there stores nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_universal_sysex::tuning::{KeyChanges, RealTime};
    /// use tutti_universal_sysex::{Universal, universal};
    ///
    /// let change = RealTime::NoteChange {
    ///     program: U7::MAX,
    ///     changes: KeyChanges::new(),
    /// };
    /// let message = Universal::RealTime(universal::RealTime::MidiTuningStandard(change));
    /// assert_eq!(message.stored_tuning(), Some((U7::MIN, U7::MAX)));
    /// ```
    #[must_use]
    pub fn stored_tuning(&self) -> Option<(U7, U7)> {
        match self {
            Self::NonRealTime(NonRealTime::MidiTuningStandard(message)) => match message {
                tuning::NonRealTime::BulkDumpReply { program, .. } => Some((U7::MIN, *program)),
                tuning::NonRealTime::KeyBasedTuningDump { bank, program, .. }
                | tuning::NonRealTime::ScaleOctaveTuningDump1Byte { bank, program, .. }
                | tuning::NonRealTime::ScaleOctaveTuningDump2Byte { bank, program, .. } => {
                    Some((*bank, *program))
                }
                tuning::NonRealTime::SingleNoteTuningChangeWithBank(change) => {
                    Some((change.bank, change.program))
                }
                tuning::NonRealTime::BulkTuningDumpRequest { .. }
                | tuning::NonRealTime::BulkTuningDumpRequestBank { .. }
                | tuning::NonRealTime::ScaleOctaveTuning1Byte(_)
                | tuning::NonRealTime::ScaleOctaveTuning2Byte(_) => None,
            },
            Self::RealTime(RealTime::MidiTuningStandard(message)) => match message {
                tuning::RealTime::NoteChange { program, .. } => Some((U7::MIN, *program)),
                tuning::RealTime::SingleNoteTuningChangeWithBank(change) => {
                    Some((change.bank, change.program))
                }
                tuning::RealTime::ScaleOctaveTuning1Byte(_)
                | tuning::RealTime::ScaleOctaveTuning2Byte(_) => None,
            },
            _ => None,
        }
    }
}

/// A Universal message together with who it is for.
///
/// This is what you write with [`payload`](Self::payload) and what [`read()`](fn@read) returns in
/// [`Read::Universal`].
///
/// # Examples
///
/// Switching the device with ID 5 to General MIDI:
///
/// ```
/// use tutti_universal_sysex::universal::NonRealTime;
/// use tutti_universal_sysex::{Addressed, DeviceId, Recipient, Universal, gm};
///
/// let message = Addressed {
///     device_id: Recipient::Device(DeviceId::new(5).unwrap()),
///     message: Universal::NonRealTime(NonRealTime::GeneralMidi(gm::Mode::SystemOn)),
/// };
/// let bytes: Vec<u8> = message.payload().as_slice().iter().map(|byte| byte.get()).collect();
/// assert_eq!(bytes, [0x7E, 0x05, 0x09, 0x01]);
/// ```
///
/// A Machine Control Response comes from a device, so it is no `Universal` and has no recipient
/// ([`Read::MachineControlResponse`]):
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

/// A message's checksum, in the form its kind uses.
///
/// A checksum is computed from the other bytes, so that a receiver can catch damage.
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

/// Which checksum was expected and which arrived, for a message that failed it.
///
/// Specification: M1 p.37, "Checksum"; MSC 1.1.1 section 6.5; RP-050 section 2.3.2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BadChecksum {
    /// The recipient in the header.
    pub device_id: Recipient,
    /// The checksum computed from the bytes.
    pub expected: Checksum,
    /// The checksum the message carried, of the same kind.
    pub found: Checksum,
}

/// Why the body of a known Universal message does not parse ([`Read::Malformed`]).
///
/// A field value the specification does not define, or a count that disagrees with the bytes, ends
/// here, and the message is not returned. You still have the `tutti_ump::sysex7::Message` you read
/// it from, so a forwarder can pass it on unchanged.
///
/// Where a specification reserves a value that a receiver should keep, the field is a
/// [`MaybeReserved`](tutti_ump::reserved::MaybeReserved) that holds it as
/// [`Reserved`](tutti_ump::reserved::Reserved) instead.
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

/// Why a [`Read`] is not an [`Addressed`] message.
///
/// `Addressed::try_from(read)` returns it for every read that is not [`Read::Universal`].
///
/// # Examples
///
/// A manufacturer's message is not Universal:
///
/// ```
/// use tutti_universal_sysex::universal::Error;
/// use tutti_universal_sysex::{Addressed, read};
///
/// let bytes = [0xF0, 0x43, 0x10, 0xF7]; // a Yamaha message
/// let message = tutti_ump::sysex7::Message::try_from(&bytes[..]).unwrap();
/// assert_eq!(Addressed::try_from(read(message)), Err(Error::Manufacturer));
/// ```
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
    /// A Machine Control Command message with a command in error.
    #[error("a Machine Control command message with a command in error for {device_id:?}")]
    MachineControlErrors {
        /// Where the message was going.
        device_id: Recipient,
        /// The commands and errors.
        commands: machine_control::CommandString,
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

    /// Returns the message of a [`Read::Universal`], or the [`Error`] for any other result.
    fn try_from(read: Read) -> Result<Self, Error> {
        match read {
            Read::Universal(addressed) => Ok(addressed),
            Read::MachineControlResponse { from, fields } => {
                Err(Error::MachineControlResponse { from, fields })
            }
            Read::MachineControlErrors {
                device_id,
                commands,
            } => Err(Error::MachineControlErrors {
                device_id,
                commands,
            }),
            Read::BadChecksum(bad) | Read::BadShowControlChecksum { bad, .. } => {
                Err(Error::BadChecksum(bad))
            }
            Read::Unrecognized => Err(Error::Unrecognized),
            Read::Malformed { device_id, error } => Err(Error::Malformed { device_id, error }),
            Read::HeaderTruncated => Err(Error::HeaderTruncated),
            Read::Manufacturer => Err(Error::Manufacturer),
        }
    }
}

/// The result of reading one SysEx message: a Universal message, or why there is none.
///
/// # Examples
///
/// A message cut short is reported, and so is who it was for:
///
/// ```
/// use tutti_universal_sysex::universal::MalformedError;
/// use tutti_universal_sysex::{Read, Recipient, read};
///
/// // Master Volume with its second value byte missing.
/// let bytes = [0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x7F, 0xF7];
/// let message = tutti_ump::sysex7::Message::try_from(&bytes[..]).unwrap();
/// let expected = Read::Malformed {
///     device_id: Recipient::AllCall,
///     error: MalformedError::Truncated,
/// };
/// assert_eq!(read(message), expected);
/// ```
///
/// Specification: M1 p.34 and Table VIIa (T-8, T-9).
// Copy, and read on the audio thread: boxing the table or the changes would allocate there.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Read {
    /// A Universal message, of a kind an application can also send.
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
    /// A Machine Control Command message with a command in error (RP-013 pp.52
    /// and 53). You get its commands and errors in order. A Segmentation Error
    /// ([`ErrorKind::Segmentation`](machine_control::ErrorKind::Segmentation),
    /// p.40) cancels de-segmentation. No sender names it.
    MachineControlErrors {
        /// Where the message was going.
        device_id: Recipient,
        /// The commands and errors.
        commands: machine_control::CommandString,
    },
    /// A message whose checksum is wrong: a tuning dump (MTS, Checksum Calculation), a Sample or
    /// File Dump data packet (M1 pp.37 and 42), or a Show Control two-phase commit message (MSC
    /// section 6.5).
    ///
    /// What a receiver should do differs. The tuning specification says nothing; a Sample or File
    /// Dump receiver sends a NAK ("not received", M1 p.39). An
    /// instrument does not apply the message ([`Reader`] counts it, see
    /// [`losses`](Reader::losses)).
    BadChecksum(BadChecksum),
    /// A Show Control two-phase commit message (MSC section 6) whose checksum does not hold.
    ///
    /// The message is kept as it arrived, since the ABORT that answers it names its sequence
    /// number (section 6.5). Nothing else of it is to be acted on.
    BadShowControlChecksum {
        /// The recipient, and the two checksums.
        bad: BadChecksum,
        /// The message as it arrived.
        message: show_control::Message,
    },
    /// Universal (`7E` or `7F`) with a sub-ID this crate does not read: MIDI-CI (`0D`), an MSC
    /// command format or command the specification leaves undefined and the rest. A receiver that
    /// does not recognise the ID ignores the message (M1, Universal System Exclusive), so it is no
    /// loss.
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
/// It takes a `tutti_ump::sysex7::Message` (or its payload), keeps no state and does not allocate.
/// It does not look at the device ID: that is yours to check, or use [`Reader`].
///
/// # Examples
///
/// Reading a Master Volume message sent to all devices:
///
/// ```
/// use tutti_universal_sysex::device_control;
/// use tutti_universal_sysex::universal::RealTime;
/// use tutti_universal_sysex::{Read, Recipient, Universal, read};
///
/// // Master Volume, all-call, 0x3FFF (least significant byte first).
/// let bytes = [0xF0, 0x7F, 0x7F, 0x04, 0x01, 0x7F, 0x7F, 0xF7];
/// let message = tutti_ump::sysex7::Message::try_from(&bytes[..]).unwrap();
/// let Read::Universal(addressed) = read(message) else { panic!() };
/// assert_eq!(addressed.device_id, Recipient::AllCall);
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
