//! A pitch bend as a position on `-1..=1`, centre-exact (M2-104 section 7.4.13 gives bending up the
//! same range as bending down): `k / 2^31` below the centre and `k / (2^31 - 1)` from it up, with
//! `k = get - 2^31`.

use tutti_ump::midi2::BendValue;
use tutti_units::{Bipolar, RoundFrom};

const DOWN: f64 = 2_147_483_648.0;
const UPPER_SPAN: f64 = 2_147_483_647.0;

fn samples() -> impl Iterator<Item = u32> {
    let edges = [
        0,
        1,
        2,
        0x4000_0000,
        0x7FFF_FFFF,
        0x8000_0000,
        0x8000_0001,
        0xC000_0000,
        u32::MAX - 1,
        u32::MAX,
    ];
    edges.into_iter().chain((0..=u32::MAX).step_by(65_521))
}

#[test]
fn the_bend_ends_and_centre_are_minus_one_zero_and_plus_one() {
    assert_eq!(Bipolar::round_from(BendValue::MIN), Bipolar::MIN);
    assert_eq!(Bipolar::round_from(BendValue::CENTER), Bipolar::NEUTRAL);
    assert_eq!(Bipolar::round_from(BendValue::MAX), Bipolar::MAX);
    assert_eq!(
        Bipolar::round_from(BendValue::new(0x8000_0001)).get(),
        1.0 / UPPER_SPAN
    );
    assert_eq!(
        Bipolar::round_from(BendValue::new(0x7FFF_FFFF)).get(),
        -1.0 / DOWN
    );
    assert_eq!(Bipolar::round_from(BendValue::new(0x4000_0000)).get(), -0.5);
}

#[test]
fn a_bend_is_its_distance_from_the_centre_over_the_size_of_its_side() {
    for raw in samples() {
        let k = f64::from(raw) - DOWN;
        let want = if k < 0.0 { k / DOWN } else { k / UPPER_SPAN };
        assert_eq!(
            Bipolar::round_from(BendValue::new(raw)).get(),
            want,
            "{raw:#x}"
        );
    }
}

#[test]
fn the_top_word_is_plus_one() {
    assert_eq!(
        Bipolar::round_from(BendValue::new(u32::MAX)),
        Bipolar::new(1.0).unwrap()
    );
    assert_eq!(
        Bipolar::round_from(BendValue::MIN),
        Bipolar::new(-1.0).unwrap()
    );
}

#[test]
fn half_either_way_is_a_quarter_of_the_wire_range_from_the_centre() {
    assert_eq!(Bipolar::round_from(BendValue::new(0x4000_0000)).get(), -0.5);
    // Up the range is `2^31 - 1` words, so `2^30` words above the centre is a hair over half.
    assert_eq!(
        Bipolar::round_from(BendValue::new(0xC000_0000)).get(),
        1_073_741_824.0 / UPPER_SPAN
    );
}

/// Every sampled bend word survives the trip to `-1..=1` and back.
#[test]
fn every_bend_word_survives_the_round_trip() {
    for raw in samples() {
        let unit = Bipolar::round_from(BendValue::new(raw));
        assert_eq!(BendValue::round_from(unit).get(), raw, "{raw:#x}");
    }
}

/// A position lands on the nearest word on its side's scale, with the ends and the centre
/// exact.
#[test]
fn a_position_lands_on_the_nearest_bend_word() {
    assert_eq!(BendValue::round_from(Bipolar::MIN), BendValue::MIN);
    assert_eq!(BendValue::round_from(Bipolar::NEUTRAL), BendValue::CENTER);
    assert_eq!(BendValue::round_from(Bipolar::MAX), BendValue::MAX);
    for i in -10_000..=10_000i32 {
        let x = f64::from(i) / 10_000.0;
        let word = BendValue::round_from(Bipolar::new(x).unwrap()).get();
        let exact = DOWN + x * if x < 0.0 { DOWN } else { UPPER_SPAN };
        let error = (f64::from(word) - exact).abs();
        assert!(error <= 0.5, "{x}: {word:#x} is {error} steps away");
    }
}

/// A centred controller takes the same scale as a bend: 0 at the middle, -1 and +1 at the ends
/// (M2-115 section 4.1 keeps the centre).
#[test]
fn a_centred_controller_value_converts_as_a_bend_does() {
    use tutti_ump::midi2::ControlValue;

    for (raw, want) in [
        (0, -1.0),
        (0x4000_0000, -0.5),
        (0x8000_0000, 0.0),
        (0x8000_0001, 1.0 / UPPER_SPAN),
        (u32::MAX, 1.0),
    ] {
        let got = Bipolar::round_from(ControlValue::new(raw));
        assert_eq!(got.get(), want, "{raw:#x}");
        assert_eq!(ControlValue::round_from(got).get(), raw, "{raw:#x}");
    }
}
