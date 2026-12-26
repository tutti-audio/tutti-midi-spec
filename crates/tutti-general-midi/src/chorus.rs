//! The settings of the shared chorus effect (General MIDI 2 section 4.5; CA-024).
//!
//! A *chorus* makes one sound seem like several by playing slightly delayed copies and wobbling
//! the delay. A message called Global Parameter Control changes the settings below, at the address
//! [`slot_path::chorus`]. Each setting is a value from 0 to 127, and the functions here turn it into
//! real units. The waveform and the stereo spread are up to your synthesizer.
//!
//! [`slot_path::chorus`]: crate::slot_path::chorus

use tutti_midi1::U7;
use tutti_units::{Hz, Normalized, Seconds};

/// The parameter number that selects the kind of chorus: `pp` 0 (section 4.5.1).
pub const TYPE: u32 = 0;

/// The parameter number of the wobble speed: `pp` 1 (section 4.5.2).
pub const MOD_RATE: u32 = 1;

/// The parameter number of the wobble size: `pp` 2 (section 4.5.3).
pub const MOD_DEPTH: u32 = 2;

/// The parameter number of the output fed back into the chorus: `pp` 3 (section 4.5.4).
pub const FEEDBACK: u32 = 3;

/// The parameter number of how much of the chorus goes into the reverb: `pp` 4 (section 4.5.5).
pub const SEND_TO_REVERB: u32 = 4;

/// A kind of chorus (section 4.5.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Type {
    /// 0: Chorus 1.
    Chorus1,
    /// 1: Chorus 2.
    Chorus2,
    /// 2: Chorus 3, which a device starts with.
    #[default]
    Chorus3,
    /// 3: Chorus 4.
    Chorus4,
    /// 4: FB Chorus, a chorus that feeds its output back.
    FeedbackChorus,
    /// 5: Flanger, a chorus with a short delay and strong feedback.
    Flanger,
}

impl Type {
    /// Returns the type that `number` selects, or `None` if the specification lists no such type.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::chorus::Type;
    /// use tutti_midi1::U7;
    ///
    /// assert_eq!(Type::from_number(Type::Flanger.number()), Some(Type::Flanger));
    /// assert_eq!(Type::from_number(U7::MAX), None);
    /// ```
    #[must_use]
    pub const fn from_number(number: U7) -> Option<Self> {
        match number.get() {
            0 => Some(Self::Chorus1),
            1 => Some(Self::Chorus2),
            2 => Some(Self::Chorus3),
            3 => Some(Self::Chorus4),
            4 => Some(Self::FeedbackChorus),
            5 => Some(Self::Flanger),
            _ => None,
        }
    }

    /// Returns the value that selects this type.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::chorus::Type;
    ///
    /// assert_eq!(Type::default().number().get(), 2);
    /// ```
    #[must_use]
    pub const fn number(self) -> U7 {
        U7::masked(match self {
            Self::Chorus1 => 0,
            Self::Chorus2 => 1,
            Self::Chorus3 => 2,
            Self::Chorus4 => 3,
            Self::FeedbackChorus => 4,
            Self::Flanger => 5,
        })
    }
}

/// Returns how fast the delay wobbles at setting `value`: `value * 0.122` Hz (section 4.5.2).
///
/// # Examples
///
/// ```
/// use tutti_general_midi::chorus::mod_rate;
/// use tutti_midi1::U7;
/// use tutti_units::Hz;
///
/// assert_eq!(mod_rate(U7::MIN), Hz::new(0.0));
/// ```
#[must_use]
pub fn mod_rate(value: U7) -> Hz {
    Hz::new(f64::from(value.get()) * 0.122)
}

/// Returns how far the delay swings at setting `value`, from lowest to highest.
///
/// The swing is `(value + 1) / 3.2` milliseconds (section 4.5.3).
///
/// # Examples
///
/// ```
/// use tutti_general_midi::chorus::mod_depth;
/// use tutti_midi1::U7;
///
/// let swing = mod_depth(U7::new(31).unwrap());
/// assert!((swing.get() - 0.010).abs() < 1e-12);
/// ```
#[must_use]
pub fn mod_depth(value: U7) -> Seconds {
    Seconds::new((f64::from(value.get()) + 1.0) / 3.2 / 1000.0)
}

/// Returns the share of the chorus's output that goes back into it at setting `value`.
///
/// The share is `value * 0.763` percent (section 4.5.4), as a number from 0 to 1.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::chorus::feedback;
/// use tutti_midi1::U7;
///
/// assert_eq!(feedback(U7::MIN).get(), 0.0);
/// assert!((feedback(U7::new(100).unwrap()).get() - 0.763).abs() < 1e-12);
/// ```
#[must_use]
pub fn feedback(value: U7) -> Normalized {
    Normalized::clamped(f64::from(value.get()) * 0.763 / 100.0)
}

/// Returns how much of the chorus's output goes into the reverb at setting `value`.
///
/// The amount is `value * 0.787` percent (section 4.5.5), as a number from 0 to 1.
///
/// # Examples
///
/// ```
/// use tutti_general_midi::chorus::send_to_reverb;
/// use tutti_midi1::U7;
///
/// assert_eq!(send_to_reverb(U7::MIN).get(), 0.0);
/// ```
#[must_use]
pub fn send_to_reverb(value: U7) -> Normalized {
    Normalized::clamped(f64::from(value.get()) * 0.787 / 100.0)
}

/// All the settings of the chorus, each as its 0 to 127 value.
///
/// A device starts with [`Parameters::default`], which is Chorus 3.
///
/// # Examples
///
/// Choosing a kind resets the other settings to that kind's row of section 4.5.1:
///
/// ```
/// use tutti_general_midi::chorus::{self, Parameters, Type};
/// use tutti_midi1::U7;
///
/// let mut settings = Parameters::default();
/// settings.set(chorus::TYPE, Type::Flanger.number());
/// assert_eq!(settings, Parameters::new(Type::Flanger));
/// assert_eq!(settings.feedback.get(), 112);
///
/// settings.set(chorus::FEEDBACK, U7::MIN);
/// assert_eq!(settings.chorus_type, Type::Flanger);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Parameters {
    /// The kind of chorus.
    pub chorus_type: Type,
    /// How fast the delay wobbles; [`mod_rate`] turns it into Hz.
    pub mod_rate: U7,
    /// How far the delay swings; [`mod_depth`] turns it into seconds.
    pub mod_depth: U7,
    /// How much output goes back in; [`feedback`] turns it into a share.
    pub feedback: U7,
    /// How much goes into the reverb; [`send_to_reverb`] turns it into a share.
    pub send_to_reverb: U7,
}

impl Parameters {
    /// Returns the settings a device has after selecting `chorus_type`, from section 4.5.1's table.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::chorus::{Parameters, Type};
    ///
    /// assert_eq!(Parameters::new(Type::Chorus3), Parameters::default());
    /// ```
    #[must_use]
    pub const fn new(chorus_type: Type) -> Self {
        let (feedback, mod_rate, mod_depth, send_to_reverb) = match chorus_type {
            Type::Chorus1 => (0, 3, 5, 0),
            Type::Chorus2 => (5, 9, 19, 0),
            Type::Chorus3 => (8, 3, 19, 0),
            Type::Chorus4 => (16, 9, 16, 0),
            Type::FeedbackChorus => (64, 2, 24, 0),
            Type::Flanger => (112, 1, 5, 0),
        };
        Self {
            chorus_type,
            mod_rate: U7::masked(mod_rate),
            mod_depth: U7::masked(mod_depth),
            feedback: U7::masked(feedback),
            send_to_reverb: U7::masked(send_to_reverb),
        }
    }

    /// Changes one setting, given its parameter number and value.
    ///
    /// Selecting a kind, even the current one, resets the other settings to that kind's row. A
    /// parameter number or a kind that the specification does not list changes nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_general_midi::chorus::{self, Parameters};
    /// use tutti_midi1::U7;
    ///
    /// let mut settings = Parameters::default();
    /// settings.set(chorus::MOD_RATE, U7::new(9).unwrap());
    /// assert_eq!(settings.mod_rate.get(), 9);
    /// settings.set(99, U7::MIN);
    /// assert_eq!(settings.mod_rate.get(), 9);
    /// ```
    pub fn set(&mut self, parameter: u32, value: U7) {
        match parameter {
            TYPE => {
                if let Some(chorus_type) = Type::from_number(value) {
                    *self = Self::new(chorus_type);
                }
            }
            MOD_RATE => self.mod_rate = value,
            MOD_DEPTH => self.mod_depth = value,
            FEEDBACK => self.feedback = value,
            SEND_TO_REVERB => self.send_to_reverb = value,
            _ => {}
        }
    }
}

impl Default for Parameters {
    /// The settings a device starts with: Chorus 3.
    fn default() -> Self {
        Self::new(Type::default())
    }
}

#[cfg(test)]
mod tests;
