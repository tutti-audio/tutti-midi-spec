use tutti_midi_derive::TextEnum;
use tutti_midi1::U7;
use tutti_midi1::channel_mode;
use tutti_midi1::control_change::ControllerNumber;
use tutti_ump::midi2::Bank;
use tutti_ump::{Address, Group};
use tutti_units::Unit;

use crate::header;
use crate::property::ints;
use crate::property::u7_array;

/// A MIDI Channel of a Function Block: 1 to 256, counted from the first
/// Channel of the first Group of the block and on across its Groups
/// (M2-105 Table 10, M2-117 Table 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a channel of a function block (1 to 256)",
    valid = |raw| raw >= 1 && raw <= 256
))]
pub struct Channel(u16);

impl Channel {
    /// Returns the channel number (1 to 256) that `address` has within a Function Block whose
    /// first Group is `first_group`, counted across its Groups (M2-105 Table 10), or `None` if
    /// `address` is in an earlier Group.
    #[must_use]
    pub fn from_address(first_group: Group, address: Address) -> Option<Self> {
        let groups = address.group.get().checked_sub(first_group.get())?;
        Self::new(u16::from(groups) * 16 + u16::from(address.channel.get()) + 1)
    }
}

/// A Bank Select and Program Change, as the `bankPC` property carries them: the
/// three 7-bit values, 0-based (M2-105 Table 10, M2-107 §2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BankPc {
    /// The Bank MSB and LSB.
    pub bank: Bank,
    /// The Program Change number.
    pub program: U7,
}

impl BankPc {
    /// The messages that recall the Program on a Channel, in the order to send them:
    /// Bank Select MSB (Control Change 0), Bank Select LSB (Control Change 32), then
    /// Program Change (M2-107 §2.3). The Channel is the one of the ChannelList entry
    /// whose `links` declared the Program Collection.
    #[must_use]
    pub const fn recall(self) -> [tutti_midi1::channel_voice::Message; 3] {
        [
            tutti_midi1::channel_voice::Message::ControlChange {
                controller: ControllerNumber::BANK_SELECT,
                value: self.bank.msb,
            },
            tutti_midi1::channel_voice::Message::ControlChange {
                controller: ControllerNumber::BANK_SELECT_LSB,
                value: self.bank.lsb,
            },
            tutti_midi1::channel_voice::Message::ProgramChange(self.program),
        ]
    }

    pub(crate) fn to_json(self) -> header::Json {
        ints(&[self.bank.msb.get(), self.bank.lsb.get(), self.program.get()])
    }

    pub(crate) fn from_json(json: &header::Json) -> Option<Self> {
        let [msb, lsb, program] = u7_array::<3>(json)?;
        Some(Self {
            bank: Bank { msb, lsb },
            program,
        })
    }
}

/// The kind of a Cluster of Channels (M2-105 Table 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, TextEnum)]
pub enum ClusterType {
    /// `other`: any Cluster.
    #[text("other")]
    Other,
    /// `profile`: a Cluster of a MIDI-CI Profile, MPE's included.
    #[text("profile")]
    Profile,
    /// `mpe1`: an MPE zone of MPE 1.x, not the Profile.
    #[text("mpe1")]
    Mpe1,
}

/// A raw number that is not a MIDI mode: outside 1 to 4.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error("{0} is not a MIDI mode (1 to 4)")]
#[non_exhaustive]
pub struct ModeError(i64);

impl ModeError {
    /// The number that is no MIDI mode.
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }
}

/// The MIDI mode a property's number names (M2-108 §2.2): the numbers are those of the Complete
/// MIDI 1.0 Detailed Specification's modes, 1 to 4.
///
/// # Errors
///
/// [`ModeError`] for a number outside 1 to 4.
pub fn midi_mode(number: i64) -> Result<channel_mode::Mode, ModeError> {
    u8::try_from(number)
        .ok()
        .and_then(channel_mode::Mode::new)
        .ok_or(ModeError(number))
}
