//! The pitch bend range of a channel, as RPN #00/00 carries it.

use tutti_ump::{RegisteredData, U7};
use tutti_units::{Semitones, Unit};

/// The cents of a [`PitchBendSensitivity`]: hundredths of a semitone, `0..=99` (M2-104
/// section 7.4.7.1: the data's LSB is "a value in Cents between 0 and 99").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(what = "within 0..=99", valid = |raw| raw <= 99))]
pub struct BendCents(u8);

impl BendCents {
    /// No cents: a whole-semitone range.
    pub const NONE: Self = Self::new(0).unwrap();
}

/// The pitch bend range of a channel: whole semitones, which the specification calls
/// Hundred-Cent Units, and cents (RPN #00/00, MIDI 1.0 and M2-104 section 7.4.7.1).
///
/// This is the range an MPE zone's Manager and Member Channels are set to (M1-100 section 2.2.5,
/// M2-120 section 3.5). It is not the range of Per-Note Pitch Bend, RPN #00/07, whose data is a
/// 7.25 fixed-point count of semitones (M2-104 section 7.4.13): that word is a
/// [`Pitch`](tutti_ump::Pitch), a different format that M2-104 itself sets apart. There is no
/// `Default`: the MIDI 1.0 range is 2 semitones and the MPE Member range 48, so each use names
/// its constant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PitchBendSensitivity {
    semitones: U7,
    cents: BendCents,
}

impl PitchBendSensitivity {
    /// The bend range an MPE 1.1 manager channel starts at, and an MPE
    /// Configuration Message resets it to: 2 semitones (M1-100 section 2.2.5).
    pub const MPE_MANAGER_DEFAULT: Self = Self::from_semitones(U7::new(2).unwrap());

    /// The bend range an MPE 1.1 member channel starts at, and an MPE
    /// Configuration Message resets it to: the per-note default of 48 semitones
    /// (MPE spec RP-053, M1-100 section 2.2.5).
    pub const MPE_MEMBER_DEFAULT: Self = Self::from_semitones(U7::new(48).unwrap());

    /// `semitones` whole semitones and `cents` cents.
    #[must_use]
    pub const fn new(semitones: U7, cents: BendCents) -> Self {
        Self { semitones, cents }
    }

    /// A whole-semitone range (the common MPE case, e.g. 48).
    #[must_use]
    pub const fn from_semitones(semitones: U7) -> Self {
        Self::new(semitones, BendCents::NONE)
    }

    /// The whole semitones.
    #[must_use]
    pub const fn whole_semitones(self) -> U7 {
        self.semitones
    }

    /// The cents beyond them.
    #[must_use]
    pub const fn cents(self) -> BendCents {
        self.cents
    }

    /// The range in semitones, whole and fractional: exact for any cents in `f64`.
    #[must_use]
    pub fn semitones(self) -> Semitones {
        Semitones::new(f64::from(self.semitones.get()) + f64::from(self.cents.get()) / 100.0)
    }

    /// The data of a Channel Pitch Bend Sensitivity message (RPN #00/00) that sets this range:
    /// whole semitones and cents (M2-104 section 7.4.7.1, M2-115 section 4.1).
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
