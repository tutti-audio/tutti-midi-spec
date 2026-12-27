//! [`PitchBendSensitivity`]: how far the pitch wheel bends, the data of RPN 0/0.

use crate::U7;
use crate::parameter_number::DataEntry;
use tutti_units::{Semitones, Unit};

/// A number of cents from 0 to 99: hundredths of a semitone.
///
/// It is the fraction of a [`PitchBendSensitivity`] (M2-104 section 7.4.7.1).
///
/// # Examples
///
/// ```
/// use tutti_midi1::parameter_number::Cents;
///
/// assert_eq!(Cents::new(99).map(Cents::get), Some(99));
/// assert_eq!(Cents::new(100), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[cfg_attr(feature = "serde", unit(Serde))]
#[unit(range(what = "within 0..=99", valid = |raw| raw <= 99))]
pub struct Cents(u8);

impl Cents {
    /// No cents: a range of whole semitones.
    pub const ZERO: Self = Self::new(0).unwrap();
}

/// How far the pitch wheel moves the pitch of a channel, in semitones and cents.
///
/// This is RPN 0/0 (M2-104 section 7.4.7.1, M2-115 section 4.1; MIDI 1.0 Pitch Bend Sensitivity).
/// M2-104 calls the whole semitones 100-Cent Units (HCU).
///
/// The MIDI 1.0 default is 2 semitones; MPE Member Channels use 48 (M1-100 section 2.2.5). Neither
/// is right everywhere, so there is no `Default`. This is not the range of Per-Note Pitch Bend (RPN
/// 0/7), which counts semitones in a 7.25 fixed-point format (M2-104 section 7.4.13).
///
/// # Examples
///
/// Two and a half semitones:
///
/// ```
/// use tutti_midi1::parameter_number::{Cents, DataEntry, PitchBendSensitivity};
/// use tutti_midi1::U7;
///
/// let range = PitchBendSensitivity::new(U7::new(2).unwrap(), Cents::new(50).unwrap());
/// assert_eq!(range.range().get(), 2.5);
/// assert_eq!(range.cents().get(), 50);
/// let data = DataEntry::from(range);
/// assert_eq!((data.msb().get(), data.lsb().get()), (2, 50));
/// assert_eq!(range.to_data_entry(), data);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PitchBendSensitivity {
    semitones: U7,
    cents: Cents,
}

impl PitchBendSensitivity {
    /// Creates a range of `semitones` semitones and `cents` cents.
    ///
    /// # Examples
    ///
    /// See [`PitchBendSensitivity`](PitchBendSensitivity#examples) for an example.
    #[must_use]
    pub const fn new(semitones: U7, cents: Cents) -> Self {
        Self { semitones, cents }
    }

    /// Creates a range of whole semitones.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U7, parameter_number::PitchBendSensitivity};
    ///
    /// let mpe = PitchBendSensitivity::from_semitones(U7::new(48).unwrap());
    /// assert_eq!(mpe.range().get(), 48.0);
    /// ```
    #[must_use]
    pub const fn from_semitones(semitones: U7) -> Self {
        Self::new(semitones, Cents::ZERO)
    }

    /// Returns the range nearest `range` that the data can carry: to the cent, from nothing
    /// to 127 semitones and 99 cents. A NaN is nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::parameter_number::PitchBendSensitivity;
    /// use tutti_units::Semitones;
    ///
    /// let sensitivity = PitchBendSensitivity::nearest(Semitones::new(2.504));
    /// assert_eq!(sensitivity.range(), Semitones::new(2.5));
    /// ```
    #[must_use]
    pub fn nearest(range: Semitones) -> Self {
        let cents = libm::round(range.get() * 100.0).clamp(0.0, 12_799.0) as u16;
        Self::new(U7::masked((cents / 100) as u8), Cents((cents % 100) as u8))
    }

    /// Returns the cents part of the range, 0 to 99.
    ///
    /// See [`PitchBendSensitivity`](PitchBendSensitivity#examples) for an example.
    #[must_use]
    pub const fn cents(self) -> Cents {
        self.cents
    }

    /// Returns the whole range in semitones, for example 2.5.
    ///
    /// See [`PitchBendSensitivity`] for an example.
    #[must_use]
    pub const fn range(self) -> Semitones {
        Semitones::new(self.semitones.get() as f64 + self.cents.get() as f64 / 100.0)
    }

    /// Returns the Data Entry bytes that set this range through RPN 0/0.
    ///
    /// The semitones are the high byte and the cents the low byte (M2-104 section 7.4.7.1, M2-115
    /// section 4.1).
    ///
    /// # Examples
    ///
    /// See [`PitchBendSensitivity`](PitchBendSensitivity#examples) for an example.
    #[must_use]
    pub const fn to_data_entry(self) -> DataEntry {
        DataEntry::new(self.semitones, U7::masked(self.cents.get()))
    }
}

impl TryFrom<DataEntry> for PitchBendSensitivity {
    type Error = tutti_units::OutOfRange<Cents>;

    /// Reads a Pitch Bend Sensitivity message: semitones in the high byte and cents in the low.
    ///
    /// # Errors
    ///
    /// Returns [`OutOfRange`](tutti_units::OutOfRange) if the cents byte is 100 or more.
    fn try_from(data: DataEntry) -> Result<Self, Self::Error> {
        Ok(Self::new(data.msb(), Cents::try_from(data.lsb().get())?))
    }
}

impl From<PitchBendSensitivity> for DataEntry {
    fn from(sensitivity: PitchBendSensitivity) -> Self {
        sensitivity.to_data_entry()
    }
}

#[cfg(test)]
mod tests;
