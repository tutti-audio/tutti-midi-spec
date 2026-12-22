use tutti_units::{Cents, Pan, Semitones};

use super::*;

fn pan_at(controller: u8) -> Pan {
    pan(U14::from_msb_lsb(U7::new(controller).unwrap(), U7::MIN))
}

fn time(value: u8) -> U14 {
    U14::from_msb_lsb(U7::new(value).unwrap(), U7::MIN)
}

/// RP-036: 64 (40H) is centre, values 0 and 1 both pan hard left, and 127 is hard right; the
/// default, 64, is the centre.
/// Spec: rp-036/rx/pan-law
#[test]
fn pan_64_is_true_centre_and_0_and_1_are_hard_left() {
    assert_eq!(pan_at(DEFAULT_PAN.get()), Pan::NEUTRAL);
    assert_eq!(pan_at(64), Pan::NEUTRAL);
    assert_eq!(pan_at(0), Pan::LEFT);
    assert_eq!(pan_at(1), Pan::LEFT);
    assert_eq!(pan_at(127), Pan::RIGHT);
    assert!(pan_at(2) > Pan::LEFT);
}

/// RP-036's gains, `cos (Pi/2 * max(0,CC#10 - 1)/126)` and the `sin`, for every value of CC
/// 10, from the formula as written.
/// Spec: rp-036/rx/pan-law
#[test]
fn the_pan_angle_is_rp_036s_for_every_value() {
    for cc in 0..=127u8 {
        let expected = std::f64::consts::FRAC_PI_2 * f64::from(cc.saturating_sub(1)) / 126.0;
        let angle = std::f64::consts::FRAC_PI_4 * (pan_at(cc).get() + 1.0);
        assert!((angle - expected).abs() < 1e-14, "CC 10 = {cc}");
    }
}

/// General MIDI 2 section 3.3.3's figure, read in log: halfway along a segment of the curve
/// the rate is the geometric mean of its ends, and a glide of `n` keys takes `100 n / rate` ms.
/// Spec: gm2/rx/portamento-time
#[test]
fn the_glide_rate_is_the_geometric_mean_halfway_along_a_segment() {
    // CC 5 = 20 is halfway from the curve's (8, 30) to its (32, 8) cent/msec.
    let expected = (30.0f64 * 8.0).sqrt();
    // `pow` rounds: a few ulps from the exact mean.
    assert!((portamento_rate(time(20)) - expected).abs() < 1e-12 * expected);
    let glide = glide_time(Semitones::new(12.0).to_cents(), time(20));
    assert!((glide.get() - 1200.0 / expected / 1000.0).abs() < 1e-12 * glide.get());
    // The curve's own end points: CC 5 = 0 and 127.
    assert_eq!(portamento_rate(time(0)), 1000.0);
    assert!((portamento_rate(time(127)) - 0.01).abs() < 1e-12 * 0.01);
}

/// General MIDI 2 section 3.3.3's figure: the rate falls from 1,000 cent/msec at 0 to 0.01 at
/// 127, and never rises.
/// Spec: gm2/rx/portamento-time
#[test]
fn the_portamento_rate_falls_from_the_figures_ends() {
    assert_eq!(portamento_rate(time(0)), 1000.0);
    assert!((portamento_rate(time(127)) - 0.01).abs() < 1e-12 * 0.01);
    for t in 1..=127u8 {
        assert!(
            portamento_rate(time(t)) < portamento_rate(time(t - 1)),
            "time {t}"
        );
    }
}

/// A full wheel reaches the Modulation Depth Range, and half of it half the range.
/// Spec: gm2/rx/modulation-depth
#[test]
fn the_modulation_depth_is_the_wheel_over_the_range() {
    let range = Cents::new(100.0);
    assert_eq!(modulation_depth(Normalized::MAX, range), range);
    assert_eq!(modulation_depth(Normalized::MIN, range), Cents::new(0.0));
    assert_eq!(
        modulation_depth(Normalized::clamped(0.5), range),
        Cents::new(50.0)
    );
}
