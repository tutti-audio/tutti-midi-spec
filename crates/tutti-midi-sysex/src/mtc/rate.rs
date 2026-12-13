//! [`MtcRate`]: the frame rate MTC's two-bit code names.
//!
//! Its own module because the code is the wire's, while the rate it names is
//! [`tutti_music::SmpteFrameRate`], which a project holds whether or not any MTC
//! is arriving.

use tutti_midi_derive::WireEnum;
use tutti_music::SmpteFrameRate;
use tutti_ump::U7;

use crate::bits::Bits;

/// The frame rate MTC names in its two-bit code: in the last Quarter Frame of a
/// cycle and in the hours byte of a Full Message (M1 p.53 and T-9). The
/// discriminants are the wire codes, [`get`](Self::get) and [`new`](Self::new).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, WireEnum)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MtcRate {
    /// Code 0: 24 frames per second.
    #[wire(0)]
    Fps24,
    /// Code 1: 25 frames per second.
    #[wire(1)]
    Fps25,
    /// Code 2: 29.97 frames per second, drop-frame (30 labels a second).
    #[wire(2)]
    Fps2997Df,
    /// Code 3: 30 frames per second, non-drop.
    #[wire(3)]
    Fps30,
}

impl MtcRate {
    /// Every rate, in code order.
    pub const ALL: [Self; 4] = [Self::Fps24, Self::Fps25, Self::Fps2997Df, Self::Fps30];

    /// The hours byte `0rrhhhhh` of `hours` at this rate (M1 p.53): the rate
    /// code over the five hour bits. This pair is the one home of the layout.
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
        let bits = Bits::of(hours_byte);
        (Self::ALL[bits.field(5, 2) as usize], bits.field(0, 5))
    }
}

impl From<MtcRate> for SmpteFrameRate {
    fn from(rate: MtcRate) -> Self {
        match rate {
            MtcRate::Fps24 => Self::Fps24,
            MtcRate::Fps25 => Self::Fps25,
            MtcRate::Fps2997Df => Self::Fps2997Df,
            MtcRate::Fps30 => Self::Fps30,
        }
    }
}

/// A [`SmpteFrameRate`] MTC has no two-bit code for: every rate but 24, 25,
/// 29.97 drop-frame and 30 fps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[error("MTC has no rate code for {0:?}")]
pub struct MtcRateError(pub SmpteFrameRate);

impl TryFrom<SmpteFrameRate> for MtcRate {
    type Error = MtcRateError;

    fn try_from(rate: SmpteFrameRate) -> Result<Self, MtcRateError> {
        match rate {
            SmpteFrameRate::Fps24 => Ok(Self::Fps24),
            SmpteFrameRate::Fps25 => Ok(Self::Fps25),
            SmpteFrameRate::Fps2997Df => Ok(Self::Fps2997Df),
            SmpteFrameRate::Fps30 => Ok(Self::Fps30),
            _ => Err(MtcRateError(rate)),
        }
    }
}

#[cfg(test)]
mod tests;
