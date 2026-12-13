//! [`PitchBendSensitivity`]: the data of Registered Controller 0/0.

use crate::U7;
use crate::controller::RegisteredData;
use tutti_units::{Semitones, Unit};

/// A number of cents, 0 to 99: hundredths of a semitone, the fractional part of a
/// [`PitchBendSensitivity`] (M2-104 section 7.4.7.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(what = "within 0..=99", valid = |raw| raw <= 99))]
pub struct BendCents(u8);

impl BendCents {
    /// No cents: a whole-semitone range.
    pub const NONE: Self = Self::new(0).unwrap();
}

/// How far the pitch bend wheel moves the pitch of a channel, in semitones and cents (RPN 0/0,
/// M2-104 section 7.4.7.1, M2-115 section 4.1). The specification calls the whole semitones
/// Hundred-Cent Units.
///
/// The MIDI 1.0 default is 2 semitones; MPE Member Channels use 48 (M1-100 section 2.2.5). There
/// is no `Default` implementation because neither is right for every use. This is not the range
/// of Per-Note Pitch Bend (RPN 0/7), which counts semitones in a 7.25 fixed-point format
/// (M2-104 section 7.4.13).
///
/// ```
/// use tutti_midi1::channel_mode::{BendCents, PitchBendSensitivity};
/// use tutti_midi1::controller::RegisteredData;
/// use tutti_midi1::U7;
///
/// let range = PitchBendSensitivity::new(U7::new(2).unwrap(), BendCents::new(50).unwrap());
/// assert_eq!(range.semitones().get(), 2.5);
/// let data = RegisteredData::from(range);
/// assert_eq!((data.msb().get(), data.lsb().get()), (2, 50));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PitchBendSensitivity {
    semitones: U7,
    cents: BendCents,
}

impl PitchBendSensitivity {
    /// `semitones` whole semitones and `cents` cents.
    #[must_use]
    pub const fn new(semitones: U7, cents: BendCents) -> Self {
        Self { semitones, cents }
    }

    /// A whole-semitone range.
    #[must_use]
    pub const fn from_semitones(semitones: U7) -> Self {
        Self::new(semitones, BendCents::NONE)
    }

    /// Returns the cents part of the range, 0 to 99.
    #[must_use]
    pub const fn cents(self) -> BendCents {
        self.cents
    }

    /// Returns the whole range as semitones, for example 2.5 for 2 semitones and 50 cents.
    #[must_use]
    pub fn semitones(self) -> Semitones {
        Semitones::new(f64::from(self.semitones.get()) + f64::from(self.cents.get()) / 100.0)
    }

    /// Returns the Data Entry bytes that set this range through RPN 0/0: the whole semitones,
    /// then the cents (M2-104 section 7.4.7.1, M2-115 section 4.1).
    #[must_use]
    pub const fn to_channel_data(self) -> RegisteredData {
        RegisteredData::new(self.semitones, U7::masked(self.cents.get()))
    }
}

impl TryFrom<RegisteredData> for PitchBendSensitivity {
    type Error = tutti_units::OutOfRange<BendCents>;

    /// The range a Channel Pitch Bend Sensitivity message (RPN #00/00) sets: its MSB is whole
    /// semitones and its LSB cents.
    ///
    /// # Errors
    ///
    /// [`OutOfRange`](tutti_units::OutOfRange) when the cents field is 100 or more, which no
    /// cents are.
    fn try_from(data: RegisteredData) -> Result<Self, Self::Error> {
        Ok(Self::new(
            data.msb(),
            BendCents::try_from(data.lsb().get())?,
        ))
    }
}

impl From<PitchBendSensitivity> for RegisteredData {
    fn from(sensitivity: PitchBendSensitivity) -> Self {
        sensitivity.to_channel_data()
    }
}

#[cfg(test)]
mod tests;
