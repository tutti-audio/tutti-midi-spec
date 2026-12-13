use super::*;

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
    /// The Channel of a Function Block that starts on `first_group` that `address`
    /// is, counted from the first Channel of the first Group and on across the Groups
    /// (M2-105 Table 10), or `None` for an address of a Group before `first_group`.
    #[must_use]
    pub fn from_address(first_group: MidiGroup, address: Address) -> Option<Self> {
        let groups = address.group.get().checked_sub(first_group.get())?;
        Self::new(u16::from(groups) * 16 + u16::from(address.channel.get()) + 1)
    }
}

/// The priority of a controller: 1, the most important, to 5, hidden
/// (M2-117 §2.1.1.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a priority (1 to 5)", valid = |raw| raw >= 1 && raw <= 5))]
pub struct Priority(u8);

/// The significant bits of a 32-bit controller value: 1 to 32 (M2-117
/// Table 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(
    what = "a count of significant bits (1 to 32)",
    valid = |raw| raw >= 1 && raw <= 32
))]
pub struct SignificantBits(u8);

/// The number of steps of a stepped controller (M2-117 Table 5): at least 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Unit)]
#[unit(range(what = "a step count (at least 1)", valid = |raw| raw >= 1))]
pub struct StepCount(u32);

// Owned: the type has no bound, or counts characters, which no byte-bounded
// `Text` expresses.
/// A string a Resource requires: not empty (M2-103 §8.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = header::TextError, check = |t| if t.is_empty() { Err(header::TextError::Empty) } else { Ok(()) })]
pub struct Text(String);

/// The identifier of a Mode: 1 to 36 characters (M2-106 §2.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = header::TextError, check = |t| chars_between(t, 36))]
pub struct ModeId(String);

/// The name of a Link role this crate has no type for: 1 to 32 characters
/// (M2-103 Table 64).
#[derive(Clone, Debug, PartialEq, Eq, Hash, CheckedText)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[checked_text(error = header::TextError, check = |t| chars_between(t, 32))]
pub struct RoleName(String);

/// `text` of 1 to `max` characters.
fn chars_between(text: &str, max: usize) -> Result<(), header::TextError> {
    match text.chars().count() {
        0 => Err(header::TextError::Empty),
        n if n > max => Err(header::TextError::TooManyChars { max }),
        _ => Ok(()),
    }
}

/// A JSON Pointer that names a parameter: at most 256 bytes (M2-117 Table 5).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ParamPath(crate::header::JsonPointer);

impl ParamPath {
    /// The most bytes a path takes, 256.
    pub const MAX_LEN: usize = 256;

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

/// The path `text` spells: a JSON Pointer of at most [`MAX_LEN`](ParamPath::MAX_LEN)
/// bytes; [`ParamPathError::TooLong`] past that, and
/// [`ParamPathError::NotJsonPointer`] for text that is no JSON Pointer.
impl TryFrom<&str> for ParamPath {
    type Error = ParamPathError;

    fn try_from(text: &str) -> Result<Self, ParamPathError> {
        if text.len() > Self::MAX_LEN {
            return Err(ParamPathError::TooLong { len: text.len() });
        }
        crate::header::JsonPointer::new(text)
            .map(Self)
            .ok_or(ParamPathError::NotJsonPointer)
    }
}

/// Text that is no [`ParamPath`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Hash)]
#[non_exhaustive]
pub enum ParamPathError {
    /// More than [`ParamPath::MAX_LEN`] bytes (M2-117 Table 5).
    #[error("the path is {len} bytes, and at most {} fit", ParamPath::MAX_LEN)]
    TooLong {
        /// Its length in bytes.
        len: usize,
    },
    /// Not a JSON Pointer (RFC 6901).
    #[error("the path is no JSON Pointer")]
    NotJsonPointer,
}

impl fmt::Display for ParamPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A Bank Select and Program Change, as the `bankPC` property carries them: the
/// three 7-bit values, 0-based (M2-105 Table 10, M2-107 §2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BankProgram {
    /// The Bank MSB and LSB.
    pub bank: Bank,
    /// The Program Change number.
    pub program: U7,
}

impl BankProgram {
    /// The messages that recall the Program on a Channel, in the order to send them:
    /// Bank Select MSB (Control Change 0), Bank Select LSB (Control Change 32), then
    /// Program Change (M2-107 §2.3). The Channel is the one of the ChannelList entry
    /// whose `links` declared the Program Collection.
    #[must_use]
    pub const fn recall(self) -> [tutti_midi1::channel_voice::ChannelVoice; 3] {
        [
            tutti_midi1::channel_voice::ChannelVoice::ControlChange {
                controller: ControllerNumber::BANK_SELECT,
                value: self.bank.msb,
            },
            tutti_midi1::channel_voice::ChannelVoice::ControlChange {
                controller: ControllerNumber::BANK_SELECT_LSB,
                value: self.bank.lsb,
            },
            tutti_midi1::channel_voice::ChannelVoice::ProgramChange(self.program),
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
