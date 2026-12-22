//! Device Control (Universal Real Time System Exclusive sub-ID#1 `04`): Master Volume and Master
//! Balance (M1 p.57), Master Fine Tuning and Master Coarse Tuning (CA-025) and Global Parameter
//! Control (CA-024, [`global_parameter_control`]). What a receiver keeps of the first four is
//! [`master::Master`].

pub mod global_parameter_control;
pub mod master;

use tutti_midi1::{U7, U14};

/// A Device Control message: one variant per row of the sub-ID#2 table.
// Copy, and read on the audio thread: boxing the parameter control would allocate there.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// Master Volume (`04 01`, M1 p.57): 14 bits, `0` is off.
    MasterVolume(U14),
    /// Master Balance (`04 02`, M1 p.57): 14 bits, `0` is hard left and `0x3FFF` hard right.
    MasterBalance(U14),
    /// Master Fine Tuning (`04 03`, CA-025): 14 bits, `0x2000` is A440 and a step is 100/8192
    /// cents.
    MasterFineTuning(U14),
    /// Master Coarse Tuning (`04 04`, CA-025): the MSB, `0x40` is A440 and a step is a semitone.
    MasterCoarseTuning(U7),
    /// Global Parameter Control (`04 05`, CA-024).
    GlobalParameterControl(global_parameter_control::Message),
}
