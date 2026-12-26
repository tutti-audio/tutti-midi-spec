//! Settings of a whole device: master volume, balance and tuning (Universal Real Time `04`).
//!
//! "Master" means that it covers everything the device plays, not one channel. Master Volume and
//! Balance are from M1 p.57, the two Master Tunings from CA-025, and Global Parameter Control,
//! which edits settings such as a reverb's, from CA-024 ([`global_parameter_control`]). A receiver
//! keeps the first four with [`master::Master`].

pub mod global_parameter_control;
pub mod master;

use tutti_midi1::{U7, U14};

/// A Device Control message: change one setting of a whole device.
///
/// # Examples
///
/// Turning a device down to silence:
///
/// ```
/// use tutti_midi1::U14;
/// use tutti_universal_sysex::device_control::Message;
/// use tutti_universal_sysex::universal::RealTime;
/// use tutti_universal_sysex::{Addressed, Recipient, Universal};
///
/// let silence = Addressed {
///     device_id: Recipient::AllCall,
///     message: Universal::RealTime(RealTime::DeviceControl(Message::MasterVolume(U14::MIN))),
/// };
/// let bytes: Vec<u8> = silence.payload().as_slice().iter().map(|byte| byte.get()).collect();
/// assert_eq!(bytes, [0x7F, 0x7F, 0x04, 0x01, 0x00, 0x00]);
/// ```
// Copy, and read on the audio thread: boxing the parameter control would allocate there.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// Master Volume (`04 01`, M1 p.57): 14 bits, `0` is off.
    MasterVolume(U14),
    /// Balance between left and right (`04 02`, M1 p.57): 14 bits, `0` is fully left and `0x3FFF`
    /// fully right.
    MasterBalance(U14),
    /// Small tuning change (Master Fine Tuning, `04 03`, CA-025): 14 bits, `0x2000` is standard
    /// pitch (A at 440 Hz) and a step is 100/8192 of a cent. A cent is a hundredth of a semitone.
    MasterFineTuning(U14),
    /// Tuning in semitones (Master Coarse Tuning, `04 04`, CA-025): the upper byte, where `0x40` is
    /// standard pitch (A at 440 Hz).
    MasterCoarseTuning(U7),
    /// Editing a setting of an effect or other part of the device (Global Parameter Control,
    /// `04 05`, CA-024).
    GlobalParameterControl(global_parameter_control::Message),
}
