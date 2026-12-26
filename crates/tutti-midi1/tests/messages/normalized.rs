//! A data byte and a 14-bit value as a position on `0..=1`: `get / MAX`.

use tutti_midi1::{U7, U14};
use tutti_units::{Normalized, RoundFrom, Velocity};

/// A wire value is its field over the field's largest value.
#[test]
fn a_data_byte_is_its_value_over_127() {
    for raw in 0..=127u8 {
        assert_eq!(
            Normalized::round_from(U7::new(raw).unwrap()).get(),
            f64::from(raw) / 127.0
        );
    }
    assert_eq!(
        Normalized::round_from(U7::new(64).unwrap()).get(),
        64.0 / 127.0
    );
}

#[test]
fn a_14_bit_value_is_its_value_over_16383() {
    for raw in 0..=16383u16 {
        assert_eq!(
            Normalized::round_from(U14::new(raw).unwrap()).get(),
            f64::from(raw) / 16383.0
        );
    }
    assert_eq!(
        Normalized::round_from(U14::new(8192).unwrap()).get(),
        8192.0 / 16383.0
    );
}

/// Spec: m1/p.13#1, m1/p.13#2
#[test]
fn the_ends_of_the_wire_are_the_ends_of_the_unit_interval() {
    assert_eq!(Normalized::round_from(U7::MIN).get(), 0.0);
    assert_eq!(Normalized::round_from(U7::MAX).get(), 1.0);
    assert_eq!(Normalized::round_from(U14::MIN).get(), 0.0);
    assert_eq!(Normalized::round_from(U14::MAX).get(), 1.0);
    assert_eq!(U7::round_from(Normalized::new(0.0).unwrap()), U7::MIN);
    assert_eq!(U7::round_from(Normalized::new(1.0).unwrap()), U7::MAX);
    assert_eq!(U14::round_from(Normalized::new(0.0).unwrap()), U14::MIN);
    assert_eq!(U14::round_from(Normalized::new(1.0).unwrap()), U14::MAX);
}

/// Every wire value survives the trip to `0..=1` and back.
#[test]
fn every_data_byte_survives_the_round_trip() {
    for raw in 0..=127u8 {
        let unit = Normalized::round_from(U7::new(raw).unwrap());
        assert_eq!(U7::round_from(unit).get(), raw);
    }
}

#[test]
fn every_14_bit_value_survives_the_round_trip() {
    for raw in 0..=16383u16 {
        let unit = Normalized::round_from(U14::new(raw).unwrap());
        assert_eq!(U14::round_from(unit).get(), raw);
    }
}

/// A position lands on the nearest step: within half a step of the exact product.
#[test]
fn a_position_lands_on_the_nearest_data_byte() {
    for i in 0..=10_000u32 {
        let v = f64::from(i) / 10_000.0;
        let got = f64::from(U7::round_from(Normalized::new(v).unwrap()).get());
        let error = (got - v * 127.0).abs();
        assert!(error <= 0.5, "{v}: {got} is {error} steps away");
    }
}

#[test]
fn a_position_lands_on_the_nearest_14_bit_value() {
    for i in 0..=100_000u32 {
        let v = f64::from(i) / 100_000.0;
        let got = f64::from(U14::round_from(Normalized::new(v).unwrap()).get());
        let error = (got - v * 16383.0).abs();
        assert!(error <= 0.5, "{v}: {got} is {error} steps away");
    }
}

/// A position below the midpoint of two steps takes the lower, above it the upper, and the exact
/// midpoint of the interval, `0.5`, which is half a step past 63 and past 8191, takes the upper.
#[test]
fn a_half_step_rounds_up() {
    let at7 = |v: f64| U7::round_from(Normalized::new(v).unwrap()).get();
    assert_eq!(at7(1.4 / 127.0), 1);
    assert_eq!(at7(1.6 / 127.0), 2);
    // 63.5 / 127 is exactly 0.5: a tie between 63 and 64.
    assert_eq!(at7(0.5), 64);
    let at14 = |v: f64| U14::round_from(Normalized::new(v).unwrap()).get();
    assert_eq!(at14(1.4 / 16383.0), 1);
    assert_eq!(at14(1.6 / 16383.0), 2);
    // 8191.5 / 16383 is exactly 0.5: a tie between 8191 and 8192.
    assert_eq!(at14(0.5), 8192);
}

#[test]
fn a_velocity_is_the_nearest_of_128_and_every_byte_round_trips() {
    for raw in 0..=127 {
        let byte = U7::new(raw).unwrap();
        assert_eq!(Velocity::round_from(byte).get(), f64::from(raw) / 127.0);
        assert_eq!(U7::round_from(Velocity::round_from(byte)), byte);
    }
    // 0.5 is 63.5 of 127, and a half rounds away from zero.
    let half = Velocity::new(0.5).unwrap();
    assert_eq!(U7::round_from(half).get(), 64);
    assert_eq!(U7::round_from(Velocity::new(0.49).unwrap()).get(), 62);
}
