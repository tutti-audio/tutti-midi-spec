use super::*;

fn u7(value: u8) -> U7 {
    U7::new(value).unwrap()
}

/// General MIDI 2 sections 4.4.1 and 4.4.2: the six Reverb Types, each with its default Reverb
/// Time value and the seconds the table gives for it.
///
/// Spec: gm2/rx/effect-parameters
#[test]
fn each_reverb_type_has_the_table_s_reverb_time() {
    let table = [
        (0, Type::SmallRoom, 44, 1.1),
        (1, Type::MediumRoom, 50, 1.3),
        (2, Type::LargeRoom, 56, 1.5),
        (3, Type::MediumHall, 64, 1.8),
        (4, Type::LargeHall, 64, 1.8),
        (8, Type::Plate, 50, 1.3),
    ];
    for (number, reverb_type, value, seconds) in table {
        assert_eq!(Type::from_number(u7(number)), Some(reverb_type));
        assert_eq!(reverb_type.number(), u7(number));
        let parameters = Parameters::new(reverb_type);
        assert_eq!(parameters.time, u7(value), "{reverb_type:?}");
        // The table gives the seconds to one decimal.
        assert!(
            (time(parameters.time).get() - seconds).abs() < 0.05,
            "{reverb_type:?}"
        );
    }
    let undefined: Vec<u8> = (0..128)
        .filter(|&n| Type::from_number(u7(n)).is_none())
        .collect();
    assert_eq!(undefined.len(), 122);
    assert_eq!(Parameters::default(), Parameters::new(Type::LargeHall));
}

/// General MIDI 2 section 4.4.2: `value = ln(rt) / 0.025 + 40`.
///
/// Spec: gm2/rx/effect-parameters
#[test]
fn the_reverb_time_is_the_formula_s() {
    for value in 0..128 {
        let back = libm::log(time(u7(value)).get()) / 0.025 + 40.0;
        assert!((back - f64::from(value)).abs() < 1e-9, "{value}");
    }
}
