//! [`Rate`]: the frame rate MTC's two-bit code names.
//!
//! The frame rate that a MIDI Time Code message names with two bits: 24, 25, 29.97 drop-frame or
//! 30 frames per second. To convert to the general frame rate type, see
//! [`tutti_music::SmpteFrameRate`].

use tutti_midi_derive::WireEnum;
use tutti_midi1::U7;
use tutti_music::SmpteFrameRate;

use crate::bits::Bits;

/// The frame rate MTC names in its two-bit code: in the last Quarter Frame of a
/// cycle and in the hours byte of a Full Message (M1 p.53 and T-9). The
/// discriminants are the wire codes, [`get`](Self::get) and [`new`](Self::new).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, WireEnum)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Rate {
    /// Code 0: 24 frames per second.
    #[wire(0)]
    Fps24,
    /// Code 1: 25 frames per second.
    #[wire(1)]
    Fps25,
    /// Code 2: 30 frames per second, drop-frame (RP-004, Time Code Type; the rate is 29.97 frames a second, 30 labels a second).
    #[wire(2)]
    Fps30DropFrame,
    /// Code 3: 30 frames per second, non-drop.
    #[wire(3)]
    Fps30,
}

impl Rate {
    /// The hours byte `0rrhhhhh` of `hours` at this rate (M1 p.53): the rate
    /// code over the five hour bits.
    #[must_use]
    pub const fn hours_byte(self, hours: u8) -> U7 {
        Bits::zero()
            .with_field(5, 2, self.get())
            .with_field(0, 5, hours)
            .byte()
    }

    /// The rate and the hours (0..=31 as written) of a hours byte `0rrhhhhh`:
    /// the inverse of [`hours_byte`](Self::hours_byte).
    #[must_use]
    pub const fn from_hours_byte(hours_byte: U7) -> (Self, u8) {
        let bits = Bits::new(hours_byte);
        (Self::ALL[bits.field(5, 2) as usize], bits.field(0, 5))
    }
}

impl From<Rate> for SmpteFrameRate {
    fn from(rate: Rate) -> Self {
        match rate {
            Rate::Fps24 => Self::Fps24,
            Rate::Fps25 => Self::Fps25,
            Rate::Fps30DropFrame => Self::Fps2997Df,
            Rate::Fps30 => Self::Fps30,
        }
    }
}

/// A [`SmpteFrameRate`] MTC has no two-bit code for: every rate but 24, 25,
/// 29.97 drop-frame and 30 fps.
///
/// Specification: RP-004, section "Full Message", `yy` "Time Code Type".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[error("MTC has no rate code for {0:?}")]
pub struct RateError(pub SmpteFrameRate);

impl TryFrom<SmpteFrameRate> for Rate {
    type Error = RateError;

    fn try_from(rate: SmpteFrameRate) -> Result<Self, RateError> {
        match rate {
            SmpteFrameRate::Fps24 => Ok(Self::Fps24),
            SmpteFrameRate::Fps25 => Ok(Self::Fps25),
            SmpteFrameRate::Fps2997Df => Ok(Self::Fps30DropFrame),
            SmpteFrameRate::Fps30 => Ok(Self::Fps30),
            _ => Err(RateError(rate)),
        }
    }
}

#[cfg(test)]
mod tests;
