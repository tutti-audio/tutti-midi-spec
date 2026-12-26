//! The two expression controls that MPE can also send as a two-way Registered Controller (M2-120
//! sections 4.8 and 4.9, Table 9).

use crate::mpe::ControllerSupport;
use tutti_midi1::U7;
use tutti_midi1::{control_change::ControllerNumber, parameter_number::Rpn};
use tutti_ump::midi2;
use tutti_ump::midi2::ControlValue;

/// A value that is not bipolar as the data of a bipolar controller: the upper half of the range,
/// from the centre `0x8000_0000` up (M2-120 section 4.9: "send only the upper half of the total
/// range"). `MIN` is the centre and `MAX` is `0xFFFF_FFFF`; the low bit is dropped.
const fn in_upper_half(value: ControlValue) -> ControlValue {
    ControlValue::new(ControlValue::CENTER.get() + (value.get() >> 1))
}

/// The value a bipolar controller's upper half carries: the distance above the centre, doubled,
/// and `MIN` at or below the centre. It undoes [`in_upper_half`] up to the dropped low bit.
const fn from_upper_half(data: ControlValue) -> ControlValue {
    ControlValue::new(
        data.get()
            .saturating_sub(ControlValue::CENTER.get())
            .saturating_mul(2),
    )
}

/// How hard a finger presses, or the third control of an MPE note.
///
/// A receiver may take either one as a *bipolar* Registered Controller, whose values run both ways
/// from a middle, in place of the ordinary message (M2-120 Table 9). The methods take and return
/// the ordinary (Control Change form) value unless they say bipolar.
///
/// # Examples
///
/// ```
/// use tutti_midi_ci_profiles::mpe::{ControllerSupport, ExpressionController};
/// use tutti_ump::midi2::ControlValue;
///
/// let full = ExpressionController::Pressure
///     .receiver_message(ControllerSupport::BipolarControllerSupported, ControlValue::MAX)
///     .unwrap();
/// assert_eq!(
///     ExpressionController::control_change_form(full),
///     tutti_ump::midi2::ChannelVoice::ChannelPressure(ControlValue::new(0xFFFF_FFFE))
/// );
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExpressionController {
    /// Channel Pressure, or the Registered Controller `0x20/0x20`.
    Pressure,
    /// Control Change 74, or the Registered Controller `0x20/0x21`.
    ThirdDimensionOfControl,
}

impl ExpressionController {
    /// The Registered Controller that carries the control bipolar (Table 9).
    #[must_use]
    const fn bipolar_rpn(self) -> Rpn {
        let index = match self {
            Self::Pressure => 0x20,
            Self::ThirdDimensionOfControl => 0x21,
        };
        Rpn::new(U7::new(0x20).unwrap(), U7::new(index).unwrap())
    }

    /// The control a Registered Controller carries bipolar, if it is one.
    #[must_use]
    pub(crate) fn from_rpn(rpn: Rpn) -> Option<Self> {
        [Self::Pressure, Self::ThirdDimensionOfControl]
            .into_iter()
            .find(|e| e.bipolar_rpn() == rpn)
    }

    /// The message that carries `value` of the control in the form a receiver
    /// that supports `support` of it takes (M2-120 section 3.7, Table 8), or
    /// `None` when it does not use the control. A receiver of the bipolar form
    /// is sent that form and never the Control Change one (section 4.9).
    #[must_use]
    pub fn receiver_message(
        self,
        support: ControllerSupport,
        value: ControlValue,
    ) -> Option<midi2::ChannelVoice> {
        match support {
            ControllerSupport::NoSupport => None,
            ControllerSupport::CcOnlySupported => Some(self.control_change(value)),
            ControllerSupport::BipolarControllerSupported => Some(self.bipolar(value)),
        }
    }

    /// The message of the Control Change form: Channel Pressure, or Control
    /// Change 74.
    const fn control_change(self, value: ControlValue) -> midi2::ChannelVoice {
        match self {
            Self::Pressure => midi2::ChannelVoice::ChannelPressure(value),
            Self::ThirdDimensionOfControl => midi2::ChannelVoice::ControlChange {
                controller: ControllerNumber::SOUND_CONTROLLER_5,
                value,
            },
        }
    }

    /// The message of the bipolar form, carrying what `value` is of the
    /// Control Change form: unsigned, centred at `0x8000_0000` (section 4.9).
    #[must_use]
    fn bipolar(self, value: ControlValue) -> midi2::ChannelVoice {
        let data = match self {
            // A property that is not bipolar is sent as the upper half only.
            Self::Pressure => in_upper_half(value).get(),
            // Control Change 74 is centred at `0x8000_0000` already.
            Self::ThirdDimensionOfControl => value.get(),
        };
        midi2::ChannelVoice::RegisteredController {
            controller: self.bipolar_rpn(),
            value: ControlValue::new(data),
        }
    }

    /// The control and its Control Change form value that `voice` carries, in
    /// either form, or `None` for any other message. A bipolar Pressure below
    /// the centre is `0`: Pressure has no lower half.
    #[must_use]
    pub(crate) fn read(voice: midi2::ChannelVoice) -> Option<(Self, ControlValue)> {
        match voice {
            midi2::ChannelVoice::ChannelPressure(value) => Some((Self::Pressure, value)),
            midi2::ChannelVoice::ControlChange {
                controller: ControllerNumber::SOUND_CONTROLLER_5,
                value,
            } => Some((Self::ThirdDimensionOfControl, value)),
            midi2::ChannelVoice::RegisteredController { controller, value } => {
                let control = Self::from_rpn(controller)?;
                let data = value.get();
                let value = match control {
                    Self::Pressure => from_upper_half(value).get(),
                    Self::ThirdDimensionOfControl => data,
                };
                Some((control, ControlValue::new(value)))
            }
            _ => None,
        }
    }

    /// `voice` as the Control Change form of the control it carries bipolar,
    /// or as it is when it carries none.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi_ci_profiles::mpe::ExpressionController;
    /// use tutti_ump::midi2::{ChannelVoice, ControlValue};
    ///
    /// // A message that is no bipolar controller comes back unchanged.
    /// let pressure = ChannelVoice::ChannelPressure(ControlValue::MAX);
    /// assert_eq!(ExpressionController::control_change_form(pressure), pressure);
    /// ```
    #[must_use]
    pub fn control_change_form(voice: midi2::ChannelVoice) -> midi2::ChannelVoice {
        match voice {
            midi2::ChannelVoice::RegisteredController { .. } => {
                Self::read(voice).map_or(voice, |(control, value)| control.control_change(value))
            }
            _ => voice,
        }
    }
}

#[cfg(test)]
mod tests;
