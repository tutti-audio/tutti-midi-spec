use tutti_midi_receiver::ChannelSettings;
use tutti_midi1::channel_voice::NoteNumber;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::{DataEntry, Rpn, modulation_depth_range as range_data};
use tutti_midi1::{U7, U14};
use tutti_ump::midi2::ControlValue;
use tutti_units::{Amplitude, Bipolar, Cents, Pan, Semitones};

use super::*;

fn pan_at(controller: u8) -> Pan {
    pan::stereo_position(U14::from_msb_lsb(U7::new(controller).unwrap(), U7::MIN))
}

fn time(value: u8) -> U14 {
    U14::from_msb_lsb(U7::new(value).unwrap(), U7::MIN)
}

fn note(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

fn general_midi_channel() -> ChannelSettings {
    INITIAL_VALUES
}

fn depth_of(channel: &ChannelSettings) -> Cents {
    modulation_depth_range::modulation_depth(channel.modulation(), channel.modulation_depth_range())
}

/// RP-036: 64 (40H) is centre, values 0 and 1 both pan hard left, and 127 is hard right; the
/// default, 64, is the centre.
/// Spec: rp-036/rx/pan-law, m1/p.13#4
#[test]
fn pan_64_is_true_centre_and_0_and_1_are_hard_left() {
    assert_eq!(pan_at(pan::DEFAULT.get()), Pan::NEUTRAL);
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
    assert!((portamento_time::rate(time(20)) - expected).abs() < 1e-12 * expected);
    let glide = portamento_time::glide_time(Semitones::new(12.0).to_cents(), time(20));
    assert!((glide.get() - 1200.0 / expected / 1000.0).abs() < 1e-12 * glide.get());
    // The curve's own end points: CC 5 = 0 and 127.
    assert_eq!(portamento_time::rate(time(0)), 1000.0);
    assert!((portamento_time::rate(time(127)) - 0.01).abs() < 1e-12 * 0.01);
}

/// General MIDI 2 section 3.3.3's figure: the rate falls from 1,000 cent/msec at 0 to 0.01 at
/// 127, and never rises.
/// Spec: gm2/rx/portamento-time
#[test]
fn the_portamento_rate_falls_from_the_figures_ends() {
    assert_eq!(portamento_time::rate(time(0)), 1000.0);
    assert!((portamento_time::rate(time(127)) - 0.01).abs() < 1e-12 * 0.01);
    for t in 1..=127u8 {
        assert!(
            portamento_time::rate(time(t)) < portamento_time::rate(time(t - 1)),
            "time {t}"
        );
    }
}

/// The interval between two keys is 100 cents to the key, in either direction: an octave at
/// Portamento Time 0, 1,000 cent/msec, takes 1.2 ms.
/// Spec: gm2/rx/portamento-time
#[test]
fn a_glide_between_keys_is_100_cents_to_the_key() {
    for (from, to) in [(48, 60), (60, 48)] {
        let glide = portamento_time::glide_time_between(note(from), note(to), 0.0);
        assert!((glide.get() - 0.0012).abs() < 1e-15, "{from} to {to}");
    }
}

/// A MIDI 2.0 Pan and Portamento Time reach the laws at their 32 bits: the ends and centre of
/// Pan are exact, and two words that share their top 14 bits are still two values.
#[test]
fn the_laws_read_a_32_bit_value() {
    let mut c = general_midi_channel();
    let position = |c: &ChannelSettings| pan::stereo_position_from_steps(c.pan_steps());
    c.set_controller(ControllerNumber::PAN, ControlValue::MAX);
    assert_eq!(position(&c), Pan::RIGHT);
    c.set_controller(ControllerNumber::PAN, ControlValue::CENTER);
    assert_eq!(position(&c), Pan::NEUTRAL);
    c.set_controller(ControllerNumber::PAN, ControlValue::new(0x4000_0000));
    let left_of_centre = position(&c);
    c.set_controller(ControllerNumber::PAN, ControlValue::new(0x4000_0001));
    assert!(position(&c) > left_of_centre);
    let glide = |c: &ChannelSettings| {
        portamento_time::glide_time_between(note(48), note(60), c.portamento_time_steps())
    };
    c.set_controller(
        ControllerNumber::PORTAMENTO_TIME,
        ControlValue::new(0x4000_0000),
    );
    let shorter = glide(&c);
    c.set_controller(
        ControllerNumber::PORTAMENTO_TIME,
        ControlValue::new(0x4000_0001),
    );
    assert!(glide(&c) > shorter);
}

/// General MIDI 2 sections 3.3.4 and 3.3.6: the gain in dB is `40 * log10(cc7/127)` and the
/// same for CC 11, added.
///
/// Spec: gm2/rx/volume-pan-expression, m1/p.13#5, m2-113/b#3
#[test]
fn channel_volume_and_expression_follow_the_square_law() {
    let at = |value: u8| Normalized::clamped(f64::from(value) / 127.0);
    let decibels = |volume, expression| {
        20.0 * libm::log10(channel_volume::gain(at(volume), at(expression)).get())
    };
    assert_eq!(decibels(127, 127), 0.0);
    // The specification's own examples, to its one decimal.
    for (volume, expression, expected) in [(96, 127, -4.9), (64, 64, -23.8), (32, 96, -28.8)] {
        let got = decibels(volume, expression);
        assert!(
            (got - expected).abs() < 0.05,
            "{volume} {expression}: {got}"
        );
    }
    assert_eq!(channel_volume::gain(at(0), at(127)), Amplitude::SILENT);
}

/// General MIDI 2 sections 3.3.4 to 3.3.6: a channel starts with Volume 100, Pan 64 and
/// Expression 127.
///
/// Spec: gm2/rx/volume-pan-expression
#[test]
fn a_fresh_channel_is_at_100_64_and_127() {
    let c = general_midi_channel();
    assert_eq!(c.volume().get(), f64::from(100 * 128) / 16383.0);
    assert_eq!(c.expression().get(), f64::from(127 * 128) / 16383.0);
    assert_eq!(c.pan_steps(), f64::from(64 * 128));
    assert_eq!(DEFAULT_LEVEL.get(), c.volume().get() * c.expression().get());
}

/// A full wheel reaches the Modulation Depth Range, and half of it half the range.
/// Spec: gm2/rx/modulation-depth
#[test]
fn the_modulation_depth_is_the_wheel_over_the_range() {
    let range = Cents::new(100.0);
    let depth = modulation_depth_range::modulation_depth;
    assert_eq!(depth(Normalized::MAX, range), range);
    assert_eq!(depth(Normalized::MIN, range), Cents::new(0.0));
    assert_eq!(depth(Normalized::clamped(0.5), range), Cents::new(50.0));
}

/// General MIDI 2 section 3.3.2: a channel nothing was told has no modulation, over the
/// default range.
/// Spec: gm2/rx/modulation-depth, rp-033/3.2.3#4
#[test]
fn a_fresh_channel_has_no_modulation() {
    let c = general_midi_channel();
    assert_eq!(depth_of(&c), Cents::new(0.0));
    assert_eq!(c.modulation_depth_range(), Cents::new(50.0));
}

/// General MIDI 2 section 3.4.4: the default range is the data 00H/40H, +/-50 cents.
/// Spec: gm2/rx/modulation-depth-range
#[test]
fn the_default_modulation_depth_range_is_the_data_00h_40h() {
    let data = DataEntry::new(U7::MIN, U7::new(0x40).unwrap());
    assert_eq!(
        modulation_depth_range::DEFAULT,
        range_data::from_data_entry(data)
    );
    assert_eq!(modulation_depth_range::DEFAULT, Cents::new(50.0));
}

/// General MIDI 2 sections 3.4.1 and 3.6: the wheel spans 2 semitones either way by default.
/// Spec: gm2/rx/default-bend
#[test]
fn the_wheel_spans_2_semitones_by_default() {
    let mut c = general_midi_channel();
    c.set_pitch_bend(Bipolar::MAX);
    assert_eq!(c.pitch(), Semitones::new(2.0));
    c.set_pitch_bend(Bipolar::MIN);
    assert_eq!(c.pitch(), Semitones::new(-2.0));
}

/// General MIDI 2 section 3.4.1: a device accommodates at least 12 semitones either way.
/// Spec: gm2/rx/bend-sensitivity
#[test]
fn rpn_0_widens_the_wheel_to_12_semitones() {
    let mut c = general_midi_channel();
    c.set_registered(
        Rpn::PITCH_BEND_SENSITIVITY,
        DataEntry::new(U7::new(12).unwrap(), U7::MIN),
    );
    c.set_pitch_bend(Bipolar::MAX);
    assert_eq!(c.pitch(), Semitones::new(12.0));
    c.set_pitch_bend(Bipolar::MIN);
    assert_eq!(c.pitch(), Semitones::new(-12.0));
}

/// General MIDI 2 sections 3.3.19 and 3.3.20: a send is linear in amplitude and 100 % at 127,
/// and a channel starts with a Reverb Send of 40 and no Chorus Send.
///
/// Spec: gm2/rx/effect-sends
#[test]
fn a_send_level_is_the_value_over_127() {
    for value in 0..=127u8 {
        let word = ControlValue::from(U7::new(value).unwrap());
        let level = effect_send::level(word).get();
        assert!(
            (level - f64::from(value) / 127.0).abs() < 1e-6,
            "{value}: {level}"
        );
    }
    assert_eq!(
        effect_send::level(ControlValue::MAX),
        Amplitude::clamped(1.0)
    );
    assert_eq!(effect_send::level(ControlValue::MIN), Amplitude::SILENT);
    let c = general_midi_channel();
    assert!((effect_send::level(c.reverb_send()).get() - 40.0 / 127.0).abs() < 1e-6);
    assert_eq!(effect_send::level(c.chorus_send()), Amplitude::SILENT);
}
