use super::*;

fn value(parameter: Parameter, msb: u8, lsb: u8) -> Value {
    let [msb, lsb] = U7::array([msb, lsb]).unwrap();
    Value::from_data_entry(parameter, DataEntry::new(msb, lsb))
}

fn bytes_of(data: DataEntry) -> (u8, u8) {
    (data.msb().get(), data.lsb().get())
}

fn near(left: f64, right: f64) {
    assert!((left - right).abs() < 1e-9, "{left} is not {right}");
}

fn degrees(value: Value) -> f64 {
    match value {
        Value::Azimuth(azimuth) => azimuth.get(),
        Value::Elevation(angle) | Value::PanSpreadAngle(angle) | Value::RollAngle(angle) => {
            angle.get()
        }
        other => panic!("{other:?} is not an angle"),
    }
}

/// RP-049 p.3: bank 3DH, set with controllers 101, 100, 6 and 38; only the indexes 0 to 8 name a
/// parameter.
/// Spec: rp-049/p.3#1, rp-049/p.3#2, rp-049/p.3#3, rp-049/p.3#4
#[test]
fn a_value_is_sent_as_a_registered_parameter_with_both_data_bytes() {
    for index in 0..=127u8 {
        let index = U7::new(index).unwrap();
        let parameter = Parameter::from_rpn(Rpn::new(BANK, index));
        assert_eq!(parameter.is_some(), index.get() <= 8, "{}", index.get());
        if let Some(parameter) = parameter {
            assert_eq!(parameter.rpn(), Rpn::new(U7::new(61).unwrap(), index));
        }
    }
    assert_eq!(Parameter::from_rpn(Rpn::PITCH_BEND_SENSITIVITY), None);

    let sent = Parameter::PanSpreadAngle.default_value().messages();
    let channel = crate::MidiChannel::new(0).unwrap();
    assert_eq!(
        sent.map(|message| message.to_bytes(channel).as_slice().to_vec()),
        [
            [0xB0, 101, 0x3D],
            [0xB0, 100, 7],
            [0xB0, 6, 0x4A],
            [0xB0, 38, 0x55],
        ]
    );
}

/// RP-049 p.4: degrees are -180 plus the value times 360/16384, 0 in front, 90 on the right.
/// Spec: rp-049/p.4#1, rp-049/p.4#2
#[test]
fn azimuth_counts_to_the_right_on_the_wire() {
    // `Azimuth` counts to the left, so the signs are opposite.
    let table = [
        (0x40, 0, 0.0),
        (0x60, 0, -90.0),
        (0x20, 0, 90.0),
        (0, 0, -180.0),
    ];
    for (msb, lsb, angle) in table {
        let decoded = value(Parameter::Azimuth, msb, lsb);
        assert_eq!(decoded, Value::Azimuth(Azimuth::new(angle)));
        assert_eq!(bytes_of(decoded.to_data_entry()), (msb, lsb));
    }
    near(
        degrees(value(Parameter::Azimuth, 0x40, 1)),
        -360.0 / 16_384.0,
    );
    // A turn and a half is a half turn.
    let around = Value::Azimuth(Azimuth::new(540.0));
    assert_eq!(bytes_of(around.to_data_entry()), (0, 0));
    let nearly_behind = Value::Azimuth(Azimuth::new(-179.999));
    assert_eq!(bytes_of(nearly_behind.to_data_entry()), (0, 0));
}

/// RP-049 p.4 and p.7: elevation, pan spread and roll use the azimuth's mapping, so elevation runs
/// past the poles.
/// Spec: rp-049/p.4#4, rp-049/p.4#5, rp-049/p.7#1, rp-049/p.7#3
#[test]
fn the_other_angles_use_the_same_mapping() {
    for parameter in [
        Parameter::Elevation,
        Parameter::PanSpreadAngle,
        Parameter::RollAngle,
    ] {
        near(degrees(value(parameter, 0, 0)), -180.0);
        near(degrees(value(parameter, 0x20, 0)), -90.0);
        near(degrees(value(parameter, 0x60, 0)), 90.0);
        near(
            degrees(value(parameter, 0x7F, 0x7F)),
            180.0 - 360.0 / 16_384.0,
        );
    }
    let behind = Value::Elevation(ArcDegrees::new(135.0));
    assert_eq!(bytes_of(behind.to_data_entry()), (0x70, 0));
}

/// RP-049 p.5: steps of 0.01 dB up to 0 dB at 7F/7F, -163.82 dB at 00/01, silence at 00/00.
/// Spec: rp-049/p.5#1, rp-049/p.5#2
#[test]
fn gain_is_in_hundredths_of_a_decibel_down_to_silence() {
    let gain = |msb, lsb| value(Parameter::Gain, msb, lsb);
    assert_eq!(gain(0x7F, 0x7F), Value::Gain(Db::new(0.0)));
    assert_eq!(gain(0, 1), Value::Gain(Db::new(-163.82)));
    assert_eq!(gain(0, 0), Value::Gain(Db::new(f64::NEG_INFINITY)));
    let encoded = |db| bytes_of(Value::Gain(Db::new(db)).to_data_entry());
    assert_eq!(encoded(3.0), (0x7F, 0x7F));
    assert_eq!(encoded(-163.82), (0, 1));
    assert_eq!(encoded(-163.824), (0, 1));
    assert_eq!(encoded(-164.0), (0, 0));
    assert_eq!(encoded(f64::NEG_INFINITY), (0, 0));
}

/// RP-049 p.5: a share of the maximum distance in steps of 1/16384, with 7F/7F exactly 1.
/// Spec: rp-049/p.5#5, rp-049/p.5#6
#[test]
fn distance_ratio_reaches_exactly_one() {
    let ratio = |share| Value::DistanceRatio(Normalized::new(share).unwrap());
    let decoded = |msb, lsb| value(Parameter::DistanceRatio, msb, lsb);
    assert_eq!(decoded(0, 0), ratio(0.0));
    assert_eq!(decoded(0, 1), ratio(1.0 / 16_384.0));
    assert_eq!(decoded(0x7F, 0x7E), ratio(16_382.0 / 16_384.0));
    assert_eq!(decoded(0x7F, 0x7F), ratio(1.0));
    assert_eq!(bytes_of(ratio(1.0).to_data_entry()), (0x7F, 0x7F));
    let above = ratio(16_383.5 / 16_384.0);
    assert_eq!(bytes_of(above.to_data_entry()), (0x7F, 0x7F));
    let below = ratio(16_382.4 / 16_384.0);
    assert_eq!(bytes_of(below.to_data_entry()), (0x7F, 0x7E));
}

/// RP-049 p.6: maximum distance in steps of 1000/16384 units with 7F/7F exactly 1000; the gain
/// there in steps of 0.01 dB from -163.83 dB; the reference ratio one plus the value over 16384.
/// Spec: rp-049/p.6#1, rp-049/p.6#2, rp-049/p.6#4, rp-049/p.6#6
#[test]
fn the_distance_model_parameters_have_their_ranges() {
    let metres = |value| Value::MaximumDistance(Metres::new(value).unwrap());
    let maximum = |msb, lsb| value(Parameter::MaximumDistance, msb, lsb);
    assert_eq!(maximum(0, 1), metres(1_000.0 / 16_384.0));
    assert_eq!(maximum(0x7F, 0x7F), metres(1_000.0));
    assert_eq!(bytes_of(metres(5_000.0).to_data_entry()), (0x7F, 0x7F));
    assert_eq!(bytes_of(metres(500.0).to_data_entry()), (0x40, 0));

    let gain = |db| Value::GainAtMaximumDistance(Db::new(db));
    let at_maximum = |msb, lsb| value(Parameter::GainAtMaximumDistance, msb, lsb);
    assert_eq!(at_maximum(0, 0), gain(-163.83));
    assert_eq!(at_maximum(0x7F, 0x7F), gain(0.0));
    assert_eq!(bytes_of(gain(-200.0).to_data_entry()), (0, 0));

    let ratio = |share| Value::ReferenceDistanceRatio(Normalized::new(share).unwrap());
    let reference = |msb, lsb| value(Parameter::ReferenceDistanceRatio, msb, lsb);
    assert_eq!(reference(0, 0), ratio(1.0 / 16_384.0));
    assert_eq!(reference(0x7F, 0x7F), ratio(1.0));
    assert_eq!(bytes_of(ratio(0.5).to_data_entry()), (0x3F, 0x7F));
    assert_eq!(bytes_of(ratio(0.0).to_data_entry()), (0, 0));
}

/// The defaults of RP-049 pp.4-7, as data.
#[test]
fn every_parameter_has_its_default_data() {
    let table = [
        (0x40, 0x00),
        (0x40, 0x00),
        (0x7F, 0x7F),
        (0x00, 0x10),
        (0x7F, 0x7F),
        (0x51, 0x0F),
        (0x00, 0x10),
        (0x4A, 0x55),
        (0x40, 0x00),
    ];
    for (parameter, data) in Parameter::ALL.into_iter().zip(table) {
        let default = parameter.default_value();
        assert_eq!(default.parameter(), parameter);
        assert_eq!(bytes_of(default.to_data_entry()), data, "{parameter:?}");
    }
    let nan = Value::PanSpreadAngle(ArcDegrees::new(f64::NAN));
    assert_eq!(bytes_of(nan.to_data_entry()), (0x4A, 0x55));
    assert_eq!(
        bytes_of(Value::Gain(Db::new(f64::NAN)).to_data_entry()),
        (0x7F, 0x7F)
    );
}

fn field(azimuth: f64, elevation: f64, spread: f64, roll: f64) -> StereoField {
    StereoField {
        azimuth: Azimuth::new(azimuth),
        elevation: ArcDegrees::new(elevation),
        spread: ArcDegrees::new(spread),
        roll: ArcDegrees::new(roll),
    }
}

/// The direction `pan` gives, as degrees to the right and upwards.
fn placed(field: StereoField, pan: u8) -> (f64, f64) {
    let direction = field.direction(U7::new(pan).unwrap());
    (-direction.azimuth.get(), direction.elevation.get())
}

fn at(field: StereoField, pan: u8, right: f64, up: f64) {
    let (azimuth, elevation) = placed(field, pan);
    let turn = Azimuth::new(azimuth).shortest_arc_to(Azimuth::new(right));
    assert!(
        turn.get().abs() < 1e-6 && (elevation - up).abs() < 1e-6,
        "pan {pan}: ({azimuth}, {elevation}) is not ({right}, {up})"
    );
}

/// RP-049 pp.7-8: the field is centred on azimuth and elevation and twice the spread wide, and Pan
/// 0, 64 and 127 are its left edge, middle and right edge.
/// Spec: rp-049/p.7#5, rp-049/p.8#1, rp-049/p.8#2, rp-049/p.8#4
#[test]
fn pan_moves_across_the_stereo_field() {
    let ahead = field(0.0, 0.0, 30.0, 0.0);
    at(ahead, 0, -30.0, 0.0);
    at(ahead, 32, -15.0, 0.0);
    at(ahead, 64, 0.0, 0.0);
    at(ahead, 127, 30.0, 0.0);

    // 90 degrees to the right on the wire.
    let right = field(-90.0, 0.0, 30.0, 0.0);
    at(right, 0, 60.0, 0.0);
    at(right, 127, 120.0, 0.0);

    at(field(0.0, 45.0, 30.0, 0.0), 64, 0.0, 45.0);
    // Past the zenith the middle is behind.
    at(field(0.0, 135.0, 30.0, 0.0), 64, 180.0, 45.0);

    // The page's examples: no spread is one point, and a full one wraps round behind.
    let point = field(0.0, 0.0, 0.0, 0.0);
    at(point, 0, 0.0, 0.0);
    at(point, 127, 0.0, 0.0);
    let around = field(0.0, 0.0, -180.0, -180.0);
    at(around, 0, 180.0, 0.0);
    at(around, 64, 0.0, 0.0);
    at(around, 127, 180.0, 0.0);
}

/// RP-049 p.8, figure 3: roll turns the field about the line to its middle, and a positive angle
/// lowers the right edge.
/// Spec: rp-049/p.8#3
#[test]
fn roll_turns_the_field_about_its_middle() {
    let tipped = field(0.0, 0.0, 30.0, 90.0);
    at(tipped, 0, 0.0, 30.0);
    at(tipped, 64, 0.0, 0.0);
    at(tipped, 127, 0.0, -30.0);

    let reversed = field(0.0, 0.0, 30.0, -180.0);
    at(reversed, 0, 30.0, 0.0);
    at(reversed, 127, -30.0, 0.0);

    // The turn is about the middle wherever it is.
    let overhead = field(0.0, 90.0, 30.0, 0.0);
    at(overhead, 127, 90.0, 60.0);
}

/// RP-049 p.9 and p.10: no attenuation below the reference distance, the set gain from the
/// maximum on, and the rolloff law between them.
/// Spec: rp-049/p.9#1, rp-049/p.9#2, rp-049/p.9#3, rp-049/p.9#4, rp-049/p.10#4
#[test]
fn distance_attenuates_between_the_reference_and_the_maximum() {
    let ratio = |share| Normalized::new(share).unwrap();
    // The worked example: a reference of 1 at a maximum of 1000, -60 dB there, rolloff 1.
    let model = DistanceModel {
        gain_at_maximum: Db::new(-60.0),
        reference_ratio: ratio(0.001),
    };
    assert_eq!(model.gain(ratio(0.0005)), Db::UNITY);
    assert_eq!(model.gain(ratio(0.001)), Db::UNITY);
    assert_eq!(model.gain(ratio(1.0)), Db::new(-60.0));
    // With rolloff 1 the gain at twice the reference is a half, at ten times a tenth.
    near(model.gain(ratio(0.002)).get(), -20.0 * libm::log10(2.0));
    near(model.gain(ratio(0.01)).get(), -20.0);

    // Another rolloff, from the two formulas as printed.
    let model = DistanceModel {
        gain_at_maximum: Db::new(-40.0),
        reference_ratio: ratio(0.1),
    };
    let (reference, maximum, distance) = (10.0, 100.0, 55.0);
    let rolloff = (reference * libm::pow(10.0, 40.0 / 20.0) - reference) / (maximum - reference);
    let law = 20.0 * libm::log10(reference / (reference + rolloff * (distance - reference)));
    near(model.gain(ratio(0.55)).get(), law);

    let edge = DistanceModel {
        gain_at_maximum: Db::new(-40.0),
        reference_ratio: ratio(1.0),
    };
    assert_eq!(edge.gain(ratio(0.999)), Db::UNITY);
    assert_eq!(edge.gain(ratio(1.0)), Db::new(-40.0));
}

/// RP-049 p.10: a distance is its ratio times the maximum distance.
/// Spec: rp-049/p.10#1, rp-049/p.10#2
#[test]
fn distances_are_shares_of_the_maximum() {
    let maximum = Metres::new(10.0).unwrap();
    let fly = distance(Normalized::new(0.01).unwrap(), maximum);
    near(fly.get(), 0.1);
    assert_eq!(
        DistanceModel::default().reference_ratio.get(),
        17.0 / 16_384.0
    );
}
