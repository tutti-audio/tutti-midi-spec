//! The Chorus's parameters, which Global Parameter Control sets at [`slot_path::chorus`]
//! (General MIDI 2 section 4.5; CA-024).
//!
//! The parameters assume an effect that modulates the delay time of the send; the waveform and
//! the stereo output are the instrument's.
//!
//! [`slot_path::chorus`]: crate::slot_path::chorus

use tutti_midi1::U7;
use tutti_units::{Hz, Normalized, Seconds};

/// The Chorus Type's parameter number, `pp` 0 (section 4.5.1).
pub const TYPE: u32 = 0;

/// The Mod Rate's parameter number, `pp` 1 (section 4.5.2).
pub const MOD_RATE: u32 = 1;

/// The Mod Depth's parameter number, `pp` 2 (section 4.5.3).
pub const MOD_DEPTH: u32 = 2;

/// The Feedback's parameter number, `pp` 3 (section 4.5.4).
pub const FEEDBACK: u32 = 3;

/// The parameter number of Send to Reverb, `pp` 4 (section 4.5.5).
pub const SEND_TO_REVERB: u32 = 4;

/// A Chorus Type (section 4.5.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Type {
    /// 0: Chorus 1.
    Chorus1,
    /// 1: Chorus 2.
    Chorus2,
    /// 2: Chorus 3, the Chorus Type at first.
    #[default]
    Chorus3,
    /// 3: Chorus 4.
    Chorus4,
    /// 4: FB Chorus.
    FeedbackChorus,
    /// 5: Flanger.
    Flanger,
}

impl Type {
    /// The type `number` names, or `None` for a number the specification gives no type.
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

    /// The value that selects this type.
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

/// The modulation frequency at the Mod Rate value `value`: `value * 0.122` Hz (section 4.5.2).
#[must_use]
pub fn mod_rate(value: U7) -> Hz {
    Hz::new(f64::from(value.get()) * 0.122)
}

/// The peak-to-peak swing of the modulation at the Mod Depth value `value`:
/// `(value + 1) / 3.2` ms (section 4.5.3).
#[must_use]
pub fn mod_depth(value: U7) -> Seconds {
    Seconds::new((f64::from(value.get()) + 1.0) / 3.2 / 1000.0)
}

/// The part of the Chorus's output fed back at the Feedback value `value`: `value * 0.763`
/// percent (section 4.5.4).
#[must_use]
pub fn feedback(value: U7) -> Normalized {
    Normalized::clamped(f64::from(value.get()) * 0.763 / 100.0)
}

/// The send level from the Chorus to the Reverb at the Send to Reverb value `value`:
/// `value * 0.787` percent (section 4.5.5).
#[must_use]
pub fn send_to_reverb(value: U7) -> Normalized {
    Normalized::clamped(f64::from(value.get()) * 0.787 / 100.0)
}

/// What the Chorus is set to, each parameter as its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Parameters {
    /// The Chorus Type.
    pub chorus_type: Type,
    /// The Mod Rate value, [`mod_rate`] in Hz.
    pub mod_rate: U7,
    /// The Mod Depth value, [`mod_depth`] in seconds.
    pub mod_depth: U7,
    /// The Feedback value, [`feedback`].
    pub feedback: U7,
    /// The Send to Reverb value, [`send_to_reverb`].
    pub send_to_reverb: U7,
}

impl Parameters {
    /// `chorus_type` as selecting it leaves the Chorus, with the parameters of section
    /// 4.5.1's table.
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

    /// Takes the parameter `pp` at `value`: selecting a type, the one selected too, sets the
    /// parameters of its row. A parameter or a type the specification does not define changes
    /// nothing.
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
    /// The initial status: Chorus 3.
    fn default() -> Self {
        Self::new(Type::default())
    }
}

#[cfg(test)]
mod tests;
