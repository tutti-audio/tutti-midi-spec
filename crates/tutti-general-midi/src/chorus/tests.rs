use super::*;

fn u7(value: u8) -> U7 {
    U7::new(value).unwrap()
}

/// General MIDI 2 section 4.5.1's table: each Chorus Type's Feedback, Mod Rate, Mod Depth and
/// Reverb Send values, with the percent, Hz and ms the table gives for them.
///
/// Spec: gm2/rx/effect-parameters
#[test]
fn each_chorus_type_has_the_table_s_parameters() {
    let table = [
        (0, Type::Chorus1, (0, 0.0), (3, 0.4), (5, 1.9)),
        (1, Type::Chorus2, (5, 4.0), (9, 1.1), (19, 6.3)),
        (2, Type::Chorus3, (8, 6.0), (3, 0.4), (19, 6.3)),
        (3, Type::Chorus4, (16, 12.0), (9, 1.1), (16, 5.3)),
        (4, Type::FeedbackChorus, (64, 49.0), (2, 0.2), (24, 7.8)),
        (5, Type::Flanger, (112, 86.0), (1, 0.1), (5, 1.9)),
    ];
    for (number, chorus_type, (fed, percent), (rate, hertz), (depth, millis)) in table {
        assert_eq!(Type::from_number(u7(number)), Some(chorus_type));
        assert_eq!(chorus_type.number(), u7(number));
        let p = Parameters::new(chorus_type);
        assert_eq!(
            (p.feedback, p.mod_rate, p.mod_depth, p.send_to_reverb),
            (u7(fed), u7(rate), u7(depth), u7(0)),
            "{chorus_type:?}"
        );
        // The table's figures are rounded: the percent to a whole one, the others to a
        // decimal.
        assert!(
            (feedback(p.feedback).get() * 100.0 - percent).abs() < 0.6,
            "{chorus_type:?}"
        );
        assert!(
            (mod_rate(p.mod_rate).get() - hertz).abs() < 0.05,
            "{chorus_type:?}"
        );
        assert!(
            (mod_depth(p.mod_depth).get() * 1000.0 - millis).abs() < 0.051,
            "{chorus_type:?}"
        );
    }
    assert_eq!((6..128).filter_map(|n| Type::from_number(u7(n))).count(), 0);
    assert_eq!(Parameters::default(), Parameters::new(Type::Chorus3));
}

/// General MIDI 2 sections 4.5.2 to 4.5.5: the laws of each value.
///
/// Spec: gm2/rx/effect-parameters
#[test]
fn the_chorus_values_follow_their_formulas() {
    for value in 0..128 {
        let x = f64::from(value);
        assert_eq!(mod_rate(u7(value)).get(), x * 0.122);
        assert_eq!(mod_depth(u7(value)).get(), (x + 1.0) / 3.2 / 1000.0);
        assert_eq!(feedback(u7(value)).get(), x * 0.763 / 100.0);
        assert_eq!(send_to_reverb(u7(value)).get(), x * 0.787 / 100.0);
    }
}
