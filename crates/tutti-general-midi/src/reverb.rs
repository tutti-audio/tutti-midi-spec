//! The settings of the shared reverb effect (General MIDI 2 section 4.4; CA-024).
//!
//! A *reverb* adds the echoes of a room, so a dry sound seems to be played in a space. A message
//! called Global Parameter Control changes the settings below, at the address
//! [`slot_path::reverb`].
//!
//! [`slot_path::reverb`]: crate::slot_path::reverb

use tutti_midi1::U7;
use tutti_units::Seconds;

/// The parameter number that selects the kind of room: `pp` 0 (section 4.4.1).
pub const TYPE: u32 = 0;

/// The parameter number of the reverb's length: `pp` 1 (section 4.4.2).
pub const TIME: u32 = 1;

/// A kind of reverb, named after the room it imitates (section 4.4.1).
///
/// The names are the specification's examples of designs. They do not fix an algorithm.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Type {
    /// 0: a room of about 5 m.
    SmallRoom,
    /// 1: a room of about 10 m.
    MediumRoom,
    /// 2: the large room, the kind live music is played in.
    LargeRoom,
    /// 3: a medium concert hall.
    MediumHall,
    /// 4: a large concert hall, which a device starts with.
    #[default]
    LargeHall,
    /// 8: a plate reverb, the sound of a vibrating metal sheet.
    Plate,
}

impl Type {
    /// Returns the type that `number` selects, or `None` if the specification lists no such type.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::reverb::Type;
    /// use tutti_midi1::U7;
    ///
    /// assert_eq!(Type::from_number(U7::new(8).unwrap()), Some(Type::Plate));
    /// assert_eq!(Type::from_number(U7::new(5).unwrap()), None);
    /// ```
    #[must_use]
    pub const fn from_number(number: U7) -> Option<Self> {
        match number.get() {
            0 => Some(Self::SmallRoom),
            1 => Some(Self::MediumRoom),
            2 => Some(Self::LargeRoom),
            3 => Some(Self::MediumHall),
            4 => Some(Self::LargeHall),
            8 => Some(Self::Plate),
            _ => None,
        }
    }

    /// Returns the value that selects this type.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::reverb::Type;
    ///
    /// assert_eq!(Type::default().number().get(), 4);
    /// ```
    #[must_use]
    pub const fn number(self) -> U7 {
        U7::masked(match self {
            Self::SmallRoom => 0,
            Self::MediumRoom => 1,
            Self::LargeRoom => 2,
            Self::MediumHall => 3,
            Self::LargeHall => 4,
            Self::Plate => 8,
        })
    }

    /// Returns the length setting that selecting this type gives (section 4.4.2).
    ///
    /// The settings stand for 1.1 s, 1.3 s, 1.5 s, 1.8 s, 1.8 s and, for the plate, 1.3 s.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::reverb::Type;
    ///
    /// assert_eq!(Type::Plate.default_time().get(), 50);
    /// ```
    #[must_use]
    pub const fn default_time(self) -> U7 {
        U7::masked(match self {
            Self::SmallRoom => 44,
            Self::MediumRoom | Self::Plate => 50,
            Self::LargeRoom => 56,
            Self::MediumHall | Self::LargeHall => 64,
        })
    }
}

/// Returns how long the reverb takes to fade by 60 dB (to near silence) at setting `value`.
///
/// It measures the low part of the sound. The specification gives `ln(time) / 0.025 + 40` as the
/// value (section 4.4.2), so 0 is 0.37 s and 127 is 8.8 s.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::reverb::time;
/// use tutti_midi1::U7;
/// use tutti_units::Seconds;
///
/// assert_eq!(time(U7::new(40).unwrap()), Seconds::new(1.0));
/// ```
#[must_use]
pub fn time(value: U7) -> Seconds {
    Seconds::new(libm::exp((f64::from(value.get()) - 40.0) * 0.025))
}

/// All the settings of the reverb.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::reverb::{self, Parameters, Type};
///
/// let mut settings = Parameters::default();
/// settings.set(reverb::TYPE, Type::Plate.number());
/// assert_eq!(settings, Parameters::new(Type::Plate));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Parameters {
    /// The kind of reverb.
    pub reverb_type: Type,
    /// The length setting; [`time`] turns it into seconds.
    pub time: U7,
}

impl Parameters {
    /// Returns the settings a device has after selecting `reverb_type`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::reverb::{Parameters, Type};
    ///
    /// assert_eq!(Parameters::new(Type::SmallRoom).time.get(), 44);
    /// ```
    #[must_use]
    pub const fn new(reverb_type: Type) -> Self {
        Self {
            reverb_type,
            time: reverb_type.default_time(),
        }
    }

    /// Changes one setting, given its parameter number and value.
    ///
    /// Selecting a kind, even the current one, resets the length to that kind's own (section
    /// 4.4.1). A parameter number or kind that the specification does not list changes nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::reverb::{self, Parameters};
    /// use tutti_midi1::U7;
    ///
    /// let mut settings = Parameters::default();
    /// settings.set(reverb::TIME, U7::MAX);
    /// assert_eq!(settings.time, U7::MAX);
    /// ```
    pub fn set(&mut self, parameter: u32, value: U7) {
        match parameter {
            TYPE => {
                if let Some(reverb_type) = Type::from_number(value) {
                    *self = Self::new(reverb_type);
                }
            }
            TIME => self.time = value,
            _ => {}
        }
    }
}

impl Default for Parameters {
    /// The settings a device starts with: the large hall.
    fn default() -> Self {
        Self::new(Type::default())
    }
}

#[cfg(test)]
mod tests;
