//! [`DataStep`]: what the Data Increment and Decrement messages do to a parameter (RP-018).

use crate::control_change::ControllerNumber;
use crate::{U7, U14};

use super::{DataEntry, Rpn};

/// Data Increment (controller 96) or Data Decrement (97): step a parameter up or down.
///
/// Their value byte is ignored (RP-018).
///
/// # Examples
///
/// Pitch Bend Sensitivity counts in cents, so 99 cents steps into a semitone:
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_midi1::parameter_number::{DataEntry, DataStep, Rpn};
///
/// let data = DataEntry::new(U7::new(2).unwrap(), U7::new(99).unwrap());
/// let up = DataStep::Increment.apply(Rpn::PITCH_BEND_SENSITIVITY, data);
/// assert_eq!((up.msb().get(), up.lsb().get()), (3, 0));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DataStep {
    /// Data Increment.
    Increment,
    /// Data Decrement.
    Decrement,
}

impl DataStep {
    /// Returns the step `controller` asks for, or `None` if it asks for neither.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::control_change::ControllerNumber;
    /// use tutti_midi1::parameter_number::DataStep;
    ///
    /// assert_eq!(DataStep::from_controller(ControllerNumber::DATA_INCREMENT), Some(DataStep::Increment));
    /// assert_eq!(DataStep::from_controller(ControllerNumber::DATA_ENTRY_MSB), None);
    /// ```
    #[must_use]
    pub fn from_controller(controller: ControllerNumber) -> Option<Self> {
        match controller {
            ControllerNumber::DATA_INCREMENT => Some(Self::Increment),
            ControllerNumber::DATA_DECREMENT => Some(Self::Decrement),
            _ => None,
        }
    }

    /// Returns the value of parameter `rpn` after this step from `data` (RP-018).
    ///
    /// Pitch Bend Sensitivity steps its cents, which carry into semitones at 100. Channel Coarse
    /// Tuning and the Tuning Program and Bank Selects step the high byte. Every other parameter
    /// steps the 14-bit value. Each stops at its ends.
    ///
    /// # Examples
    ///
    /// See [`DataStep`](DataStep#examples) for an example.
    #[must_use]
    pub fn apply(self, rpn: Rpn, data: DataEntry) -> DataEntry {
        let by: i32 = match self {
            Self::Increment => 1,
            Self::Decrement => -1,
        };
        let stepped = |value: u16, max: u16| {
            let value = (i32::from(value) + by).clamp(0, i32::from(max));
            u16::try_from(value).unwrap_or(max)
        };
        match rpn {
            Rpn::PITCH_BEND_SENSITIVITY => {
                let cents = u16::from(data.lsb().get().min(99));
                let all = stepped(u16::from(data.msb().get()) * 100 + cents, 127 * 100 + 99);
                DataEntry::new(U7::masked((all / 100) as u8), U7::masked((all % 100) as u8))
            }
            Rpn::CHANNEL_COARSE_TUNING | Rpn::TUNING_PROGRAM_SELECT | Rpn::TUNING_BANK_SELECT => {
                let msb = stepped(u16::from(data.msb().get()), 127);
                DataEntry::new(U7::masked(msb as u8), data.lsb())
            }
            _ => DataEntry::from_u14(U14::masked(stepped(data.to_u14().get(), U14::MAX.get()))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(msb: u8, lsb: u8) -> DataEntry {
        DataEntry::new(U7::new(msb).unwrap(), U7::new(lsb).unwrap())
    }

    /// RP-018: parameters 0 and 1 step the LSB and 2, 3 and 4 the MSB; Pitch Bend
    /// Sensitivity's cents wrap into the semitones at 100, and any other parameter steps the
    /// LSB.
    ///
    /// Spec: rp-018/rx/increment-and-decrement
    #[test]
    fn each_parameter_steps_the_byte_rp_018_names() {
        use DataStep::{Decrement, Increment};
        let bend = Rpn::PITCH_BEND_SENSITIVITY;
        assert_eq!(Increment.apply(bend, data(2, 0)), data(2, 1));
        assert_eq!(Increment.apply(bend, data(2, 99)), data(3, 0));
        assert_eq!(Decrement.apply(bend, data(3, 0)), data(2, 99));
        assert_eq!(Decrement.apply(bend, data(0, 0)), data(0, 0));
        assert_eq!(Increment.apply(bend, data(127, 99)), data(127, 99));
        let fine = Rpn::CHANNEL_FINE_TUNING;
        assert_eq!(Increment.apply(fine, data(64, 127)), data(65, 0));
        for rpn in [
            Rpn::CHANNEL_COARSE_TUNING,
            Rpn::TUNING_PROGRAM_SELECT,
            Rpn::TUNING_BANK_SELECT,
        ] {
            assert_eq!(Increment.apply(rpn, data(64, 5)), data(65, 5));
            assert_eq!(Decrement.apply(rpn, data(0, 5)), data(0, 5));
        }
        let depth = Rpn::MODULATION_DEPTH_RANGE;
        assert_eq!(Decrement.apply(depth, data(1, 0)), data(0, 127));
    }

    /// MTS Tuning Program and Bank Select: Data Increment and Data Decrement step the
    /// selection.
    ///
    /// Spec: mts/rx/program-step
    #[test]
    fn a_step_moves_the_selected_tuning_program_by_one() {
        let program = Rpn::TUNING_PROGRAM_SELECT;
        let up = DataStep::from_controller(ControllerNumber::DATA_INCREMENT).unwrap();
        let down = DataStep::from_controller(ControllerNumber::DATA_DECREMENT).unwrap();
        assert_eq!(up.apply(program, data(3, 0)), data(4, 0));
        assert_eq!(down.apply(program, data(3, 0)), data(2, 0));
        assert_eq!(
            DataStep::from_controller(ControllerNumber::DATA_ENTRY_MSB),
            None
        );
    }
}
