//! The settings for a device's MIDI Time Code (MTC) output: command, set up and tally.
//!
//! A *tally* is the device's report of the last command and how it went. See RP-013, Commands and
//! Information Fields according to Type: MIDI Time Code.

use tutti_midi_derive::WireEnum;
use tutti_midi1::U7;

use super::CommandSuccess;
use super::values::InformationFieldName;
use crate::bits::Bits;

/// What MIDI TIME CODE COMMAND (`4B`, RP-013 p.31) asks for.
///
/// The MIDI TIME CODE COMMAND TALLY field reports it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Action {
    /// `00`: stop sending MIDI Time Code.
    #[wire(0x00)]
    Off,
    /// `02`: send it, following the time code that the set up names.
    #[wire(0x02)]
    Follow,
}

/// MIDI TIME CODE COMMAND TALLY (`5E`, RP-013 p.69).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tally {
    /// The most recent command.
    pub command: Action,
    /// How it went.
    pub success: CommandSuccess,
}

/// The on/off settings of MIDI TIME CODE SET UP (`5F`, RP-013 p.70).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Flags {
    /// `a`: keep sending while the source is stopped.
    pub send_while_stopped: bool,
    /// `b`: send full messages, not quarter frames, while stopped.
    pub full_messages_stopped: bool,
    /// `c`: keep sending while the source is winding fast.
    pub send_while_fast: bool,
    /// `d`: send full messages, not quarter frames, while winding fast.
    pub full_messages_fast: bool,
    /// `e`: send the user bits (the spare data carried in time code).
    pub send_user_bits: bool,
    /// `f`: do not send on the MMC response cable.
    pub mute_response_cable: bool,
}

/// MIDI TIME CODE SET UP (`5F`, RP-013 p.70).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SetUp {
    /// The on/off settings.
    pub flags: Flags,
    /// The time code to follow: `01`, `02`, `06`, `07`, or `7F` as defined locally.
    pub source: InformationFieldName,
}

impl Flags {
    /// `00fedcba`.
    pub(super) fn wire(self) -> U7 {
        Bits::zero()
            .with_flag(5, self.mute_response_cable)
            .with_flag(4, self.send_user_bits)
            .with_flag(3, self.full_messages_fast)
            .with_flag(2, self.send_while_fast)
            .with_flag(1, self.full_messages_stopped)
            .with_flag(0, self.send_while_stopped)
            .byte()
    }

    pub(super) fn from_wire(byte: U7) -> Option<Self> {
        let bits = Bits::new(byte);
        if bits.is_set(6) {
            return None;
        }
        Some(Self {
            send_while_stopped: bits.is_set(0),
            full_messages_stopped: bits.is_set(1),
            send_while_fast: bits.is_set(2),
            full_messages_fast: bits.is_set(3),
            send_user_bits: bits.is_set(4),
            mute_response_cable: bits.is_set(5),
        })
    }
}
