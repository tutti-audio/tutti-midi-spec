use super::*;
use tutti_ump::midi2;

fn registered_controller(expression: ExpressionController, data: u32) -> midi2::ChannelVoice {
    midi2::ChannelVoice::RegisteredController {
        controller: expression.bipolar_rpn(),
        value: ControlValue::new(data),
    }
}

/// M2-120 Table 9: the bipolar controllers are the Registered Controllers
/// 0x20/0x20 and 0x20/0x21, and nothing else reads as one.
/// Spec: m2-120/4.9#4
#[test]
fn the_bipolar_controllers_are_registered_controllers_0x20_0x20_and_0x20_0x21() {
    let address =
        |e: ExpressionController| (e.bipolar_rpn().bank().get(), e.bipolar_rpn().index().get());
    assert_eq!(address(ExpressionController::Pressure), (0x20, 0x20));
    assert_eq!(
        address(ExpressionController::ThirdDimensionOfControl),
        (0x20, 0x21)
    );
    assert_eq!(
        ExpressionController::from_rpn(Rpn::new(U7::new(0x20).unwrap(), U7::new(0x20).unwrap())),
        Some(ExpressionController::Pressure)
    );
    assert_eq!(
        ExpressionController::from_rpn(Rpn::new(U7::new(0x20).unwrap(), U7::new(0x21).unwrap())),
        Some(ExpressionController::ThirdDimensionOfControl)
    );
    assert_eq!(
        ExpressionController::from_rpn(Rpn::new(U7::new(0x20).unwrap(), U7::new(0x22).unwrap())),
        None
    );
    assert_eq!(
        ExpressionController::from_rpn(Rpn::PITCH_BEND_SENSITIVITY),
        None
    );
}

/// Section 4.9: a property that is not bipolar is sent as the upper half of
/// the range, centred at 0x8000_0000: Channel Pressure at rest is the centre
/// and at full is the top; Control Change 74 is centred already.
/// Spec: m2-120/4.9#4
#[test]
fn pressure_is_the_upper_half_and_the_third_dimension_is_as_it_is() {
    let pressure = ExpressionController::Pressure;
    assert_eq!(
        pressure.bipolar(ControlValue::MIN),
        registered_controller(pressure, 0x8000_0000)
    );
    assert_eq!(
        pressure.bipolar(ControlValue::MAX),
        registered_controller(pressure, 0xFFFF_FFFF)
    );
    assert_eq!(
        pressure.bipolar(ControlValue::CENTER),
        registered_controller(pressure, 0xC000_0000)
    );
    let third = ExpressionController::ThirdDimensionOfControl;
    for data in [0, 0x4000_0000, 0x8000_0000, 0xFFFF_FFFF] {
        assert_eq!(
            third.bipolar(ControlValue::new(data)),
            registered_controller(third, data)
        );
        assert_eq!(
            ExpressionController::read(registered_controller(third, data)),
            Some((third, ControlValue::new(data)))
        );
    }
}

/// Section 4.9: a bipolar Pressure below its centre has no unipolar meaning and
/// is 0; above it, the upper half is the whole range.
#[test]
fn a_bipolar_pressure_below_the_centre_is_zero() {
    let read = |data| {
        ExpressionController::read(registered_controller(ExpressionController::Pressure, data))
    };
    let pressure = |value| Some((ExpressionController::Pressure, ControlValue::new(value)));
    assert_eq!(read(0), pressure(0));
    assert_eq!(read(0x7FFF_FFFF), pressure(0));
    assert_eq!(read(0x8000_0000), pressure(0));
    assert_eq!(read(0xC000_0000), pressure(0x8000_0000));
    assert_eq!(read(0xFFFF_FFFF), pressure(0xFFFF_FFFE));
}

/// A bipolar controller is read as the control it replaces, and either form is
/// read as its control.
/// Spec: m2-120/4.4#5, m2-120/4.5#6, m2-120/rx/bipolar-controllers
#[test]
fn both_forms_read_as_their_control_and_convert_to_the_control_change_form() {
    let value = ControlValue::new(0x1234_5678);
    for control in [
        ExpressionController::Pressure,
        ExpressionController::ThirdDimensionOfControl,
    ] {
        let form = control.control_change(value);
        assert_eq!(ExpressionController::read(form), Some((control, value)));
        assert_eq!(ExpressionController::control_change_form(form), form);
        let bipolar = control.bipolar(value);
        let (_, read) = ExpressionController::read(bipolar).unwrap();
        assert_eq!(
            ExpressionController::control_change_form(bipolar),
            control.control_change(read)
        );
    }
    let other = midi2::ChannelVoice::RegisteredController {
        controller: Rpn::PITCH_BEND_SENSITIVITY,
        value,
    };
    assert_eq!(ExpressionController::control_change_form(other), other);
    assert_eq!(ExpressionController::read(other), None);
}

/// Section 4.9: a receiver of the bipolar form is sent that form and not the
/// Control Change one; one of the Control Change form only is sent that; one
/// that does not use the control is sent none.
/// Spec: m2-120/4.9#2, m2-120/4.9#3, m2-120/rx/bipolar-controllers, m2-120/3.7#1
#[test]
fn a_form_is_the_one_the_receiver_supports_and_never_both() {
    let value = ControlValue::new(0x4000_0000);
    for control in [
        ExpressionController::Pressure,
        ExpressionController::ThirdDimensionOfControl,
    ] {
        assert_eq!(
            control.receiver_message(ControllerSupport::NoSupport, value),
            None
        );
        assert_eq!(
            control.receiver_message(ControllerSupport::CcOnlySupported, value),
            Some(control.control_change(value))
        );
        assert_eq!(
            control.receiver_message(ControllerSupport::BipolarControllerSupported, value),
            Some(control.bipolar(value))
        );
        assert_ne!(control.control_change(value), control.bipolar(value));
    }
}

/// Section 4.9: the upper half of the range starts at the centre and ends at the top, and the
/// way back doubles the distance above the centre, `MIN` at or below it.
/// Spec: m2-120/4.9#4
#[test]
fn the_upper_half_runs_from_the_centre_to_the_top() {
    let word = ControlValue::new;
    assert_eq!(in_upper_half(ControlValue::MIN), ControlValue::CENTER);
    assert_eq!(in_upper_half(word(0x4000_0000)), word(0xA000_0000));
    assert_eq!(in_upper_half(ControlValue::MAX), ControlValue::MAX);
    assert_eq!(from_upper_half(word(0xA000_0000)), word(0x4000_0000));
    assert_eq!(from_upper_half(ControlValue::CENTER), ControlValue::MIN);
    assert_eq!(from_upper_half(word(0x1000_0000)), ControlValue::MIN);
    assert_eq!(from_upper_half(ControlValue::MAX), word(0xFFFF_FFFE));
}
