use tutti_midi_derive::TextEnum;
use tutti_midi1::U7;
use tutti_midi1::channel_mode;
use tutti_ump::midi2::Bank;
use tutti_ump::{Address, Group};
use tutti_units::Unit;

use crate::header;
use crate::property::ints;
use crate::property::u7_array;

/// A MIDI Channel of a Function Block, numbered 1 to 256.
///
/// A *Function Block* is a part of a device with its own Channels. They are counted from the first
/// Channel of its first Group and on across its Groups (M2-105 Table 10, M2-117 Table 5).
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::resource::channels::Channel;
///
/// assert_eq!(Channel::new(17).unwrap().get(), 17);
/// assert_eq!(Channel::new(0), None);
/// assert_eq!(Channel::new(257), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a channel of a function block (1 to 256)",
    valid = |raw| raw >= 1 && raw <= 256
))]
pub struct Channel(u16);

impl Channel {
    /// Returns the Channel number of a MIDI message's `address` within a Function Block.
    ///
    /// `first_group` is the block's first MIDI Group. The result is `None` if `address` is in an
    /// earlier Group (M2-105 Table 10).
    ///
    /// # Examples
    ///
    /// The first Channel of the block's second Group is number 17:
    ///
    /// ```
    /// use tutti_midi1::MidiChannel;
    /// use tutti_midi_ci_pe::resource::channels::Channel;
    /// use tutti_ump::{Address, Group};
    ///
    /// let first = Group::new(2).unwrap();
    /// let address = Address { group: Group::new(3).unwrap(), channel: MidiChannel::new(0).unwrap() };
    /// assert_eq!(Channel::from_address(first, address), Channel::new(17));
    /// let earlier = Address { group: Group::new(1).unwrap(), ..address };
    /// assert_eq!(Channel::from_address(first, earlier), None);
    /// ```
    #[must_use]
    pub fn from_address(first_group: Group, address: Address) -> Option<Self> {
        let groups = address.group.get().checked_sub(first_group.get())?;
        Self::new(u16::from(groups) * 16 + u16::from(address.channel.get()) + 1)
    }
}

/// Which Program to recall: a Bank Select and a Program Change (M2-105 Table 10, M2-107 §2.2).
///
/// It is the `bankPC` property, three 7-bit values counted from 0.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_pe::header::Json;
/// use tutti_midi_ci_pe::property::Data;
/// use tutti_midi_ci_pe::resource::Defined;
///
/// let text = br#"[{"title":"Grand","bankPC":[1,2,5]}]"#;
/// let json = Json::try_from(text.as_slice()).unwrap();
/// let Data::ProgramList(list) = Data::decode(Defined::ProgramList, &json).unwrap() else {
///     unreachable!()
/// };
/// let bank_pc = list.as_slice()[0].bank_pc;
/// assert_eq!((bank_pc.bank.msb.get(), bank_pc.bank.lsb.get()), (1, 2));
/// assert_eq!(bank_pc.program.get(), 5);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BankPc {
    /// The Bank, as its two halves (MSB and LSB).
    pub bank: Bank,
    /// The Program Change number.
    pub program: U7,
}

impl BankPc {
    /// Returns the three messages that recall the Program, in the order to send them.
    ///
    /// They are Bank Select MSB (Control Change 0), Bank Select LSB (Control Change 32), then
    /// Program Change (M2-107 §2.3). Send them on the Channel of the ChannelList entry that linked
    /// the ProgramList.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U7;
    /// use tutti_midi1::channel_voice::Message;
    /// use tutti_midi_ci_pe::resource::channels::BankPc;
    /// use tutti_ump::midi2::Bank;
    ///
    /// let u7 = |n| U7::new(n).unwrap();
    /// let messages = BankPc { bank: Bank { msb: u7(1), lsb: u7(2) }, program: u7(5) }.recall();
    /// assert_eq!(messages[2], Message::ProgramChange(u7(5)));
    /// ```
    #[must_use]
    pub const fn recall(self) -> [tutti_midi1::channel_voice::Message; 3] {
        let [msb, lsb] = self.bank.messages();
        [
            msb,
            lsb,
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
    /// `profile`: a Cluster set up by a MIDI-CI Profile (an agreed way of using MIDI), MPE's
    /// included.
    #[text("profile")]
    Profile,
    /// `mpe1`: an MPE zone of MPE 1.x, not the Profile. MPE gives each note its own Channel.
    #[text("mpe1")]
    Mpe1,
}

/// A number that is not a MIDI mode, because it is outside 1 to 4.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[error("{0} is not a MIDI mode (1 to 4)")]
#[non_exhaustive]
pub struct ModeError(i64);

impl ModeError {
    /// Returns the number that was refused.
    ///
    /// See [`midi_mode`](midi_mode#examples) for an example.
    #[must_use]
    pub const fn get(self) -> i64 {
        self.0
    }
}

/// Returns the MIDI mode that a property's number names (M2-108 §2.2).
///
/// The numbers 1 to 4 are the modes of the Complete MIDI 1.0 Detailed Specification.
///
/// # Errors
///
/// Returns [`ModeError`] for a number outside 1 to 4.
///
/// # Examples
///
/// ```
/// use tutti_midi1::channel_mode::Mode;
/// use tutti_midi_ci_pe::resource::channels::midi_mode;
///
/// assert_eq!(midi_mode(3), Ok(Mode::OmniOffPoly));
/// assert_eq!(midi_mode(5).unwrap_err().get(), 5);
/// ```
pub fn midi_mode(number: i64) -> Result<channel_mode::Mode, ModeError> {
    u8::try_from(number)
        .ok()
        .and_then(channel_mode::Mode::new)
        .ok_or(ModeError(number))
}
