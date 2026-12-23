//! The Reverb's parameters, which Global Parameter Control sets at [`slot_path::reverb`]
//! (General MIDI 2 section 4.4; CA-024).
//!
//! [`slot_path::reverb`]: crate::slot_path::reverb

use tutti_midi1::U7;
use tutti_units::Seconds;

/// The Reverb Type's parameter number, `pp` 0 (section 4.4.1).
pub const TYPE: u32 = 0;

/// The Reverb Time's parameter number, `pp` 1 (section 4.4.2).
pub const TIME: u32 = 1;

/// A Reverb Type (section 4.4.1). The names are the specification's examples of designs, not
/// algorithms.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Type {
    /// 0: a room of about 5 m.
    SmallRoom,
    /// 1: a room of about 10 m.
    MediumRoom,
    /// 2: a large room suitable for live performances.
    LargeRoom,
    /// 3: a medium concert hall.
    MediumHall,
    /// 4: a large concert hall, the Reverb Type at first.
    #[default]
    LargeHall,
    /// 8: a plate reverb.
    Plate,
}

impl Type {
    /// The type `number` names, or `None` for a number the specification gives no type.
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

    /// The value that selects this type.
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

    /// The Reverb Time value the type has when it is selected (section 4.4.2): 1.1 s, 1.3 s,
    /// 1.5 s, 1.8 s, 1.8 s and, for the plate, 1.3 s.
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

/// The time in which the low frequency part of a sound falls by 60 dB at the Reverb Time
/// value `value`: `ln(time) / 0.025 + 40` is the value (section 4.4.2), so 0 is 0.37 s and 127
/// is 8.8 s.
#[must_use]
pub fn time(value: U7) -> Seconds {
    Seconds::new(libm::exp((f64::from(value.get()) - 40.0) * 0.025))
}

/// What the Reverb is set to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Parameters {
    /// The Reverb Type.
    pub reverb_type: Type,
    /// The Reverb Time value, [`time`] in seconds.
    pub time: U7,
}

impl Parameters {
    /// `reverb_type` as selecting it leaves the Reverb, with that type's Reverb Time.
    #[must_use]
    pub const fn new(reverb_type: Type) -> Self {
        Self {
            reverb_type,
            time: reverb_type.default_time(),
        }
    }

    /// Takes the parameter `pp` at `value`: selecting a type, the one selected too, sets its
    /// Reverb Time (section 4.4.1). A parameter or a type the specification does not define
    /// changes nothing.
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
    /// The initial status: the Large Hall.
    fn default() -> Self {
        Self::new(Type::default())
    }
}

#[cfg(test)]
mod tests;
