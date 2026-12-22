//! MIDI TIME CODE COMMAND, MIDI TIME CODE SET UP and their tally (RP-013, Commands and Information
//! Fields according to Type: MIDI Time Code).

use tutti_midi_derive::WireEnum;
use tutti_midi1::U7;

use super::CommandSuccess;
use super::values::InformationFieldName;
use crate::bits::Bits;

/// The action of MIDI TIME CODE COMMAND (`4B`, RP-013 p.31) and the command
/// MIDI TIME CODE COMMAND TALLY reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum Action {
    /// `00`.
    #[wire(0x00)]
    Off,
    /// `02`: follow the time code the set up defines.
    #[wire(0x02)]
    Follow,
}

/// MIDI TIME CODE COMMAND TALLY (`5E`, RP-013 p.69).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tally {
    /// The most recent command.
    pub command: Action,
    /// How it fared.
    pub success: CommandSuccess,
}

/// The flags of MIDI TIME CODE SET UP (`5F`, RP-013 p.70).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Flags {
    /// `a`: keep transmitting while the source is stopped.
    pub send_while_stopped: bool,
    /// `b`: send full messages, not quarter frames, while stopped.
    pub full_messages_stopped: bool,
    /// `c`: keep transmitting while the source is fast.
    pub send_while_fast: bool,
    /// `d`: send full messages, not quarter frames, while fast.
    pub full_messages_fast: bool,
    /// `e`: transmit the user bits.
    pub send_user_bits: bool,
    /// `f`: do not transmit on the MMC response cable.
    pub mute_response_cable: bool,
}

/// MIDI TIME CODE SET UP (`5F`, RP-013 p.70).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SetUp {
    /// The flags.
    pub flags: Flags,
    /// The time code source: `01`, `02`, `06`, `07`, or `7F` as defined locally.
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
