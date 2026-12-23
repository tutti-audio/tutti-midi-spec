use super::*;

fn pair(parameter: u8, range: u8) -> Destination {
    Destination {
        parameter: MaybeReserved::from_raw(parameter),
        range: U7::new(range).unwrap(),
    }
}

/// General MIDI 2 section 4.6's table: each parameter's range at the ends and the centre of
/// its bytes, and the section's own example of 42H, 60H and 20H.
///
/// Spec: gm2/rx/controller-destinations
#[test]
fn each_range_byte_is_the_table_s_figure() {
    let at = |parameter, range| Ranges::from_destinations(&[pair(parameter, range)]);
    assert_eq!(
        [0x28, 0x40, 0x42, 0x58].map(|r| at(0, r).pitch_offset().get()),
        [-24.0, 0.0, 2.0, 24.0]
    );
    assert_eq!(
        [0x00, 0x40, 0x60, 0x7F].map(|r| at(1, r).filter_cutoff_offset().get()),
        [-9600.0, 0.0, 4800.0, 9450.0]
    );
    assert_eq!(
        [0x00, 0x40, 0x7F].map(|r| at(2, r).amplitude_ratio().get()),
        [0.0, 1.0, 127.0 / 64.0]
    );
    assert_eq!(
        [0x00, 0x7F].map(|r| at(3, r).lfo_pitch().get()),
        [0.0, 600.0]
    );
    assert_eq!(
        [0x00, 0x7F].map(|r| at(4, r).lfo_filter().get()),
        [0.0, 2400.0]
    );
    assert_eq!(
        [0x00, 0x7F].map(|r| at(5, r).lfo_amplitude().get()),
        [0.0, 1.0]
    );
    // "25 %" for 20H, which is 32 of 127.
    assert!((at(5, 0x20).lfo_amplitude().get() - 0.25).abs() < 0.005);
}

/// General MIDI 2 section 4.6's defaults, and what is not in the table: a reserved parameter
/// and a Pitch Control range outside 28H to 58H set nothing.
///
/// Spec: gm2/rx/controller-destinations
#[test]
fn a_pair_outside_the_table_leaves_the_default() {
    let default = Ranges::default();
    assert_eq!(
        [
            default.pitch,
            default.filter_cutoff,
            default.amplitude,
            default.lfo_pitch_depth,
            default.lfo_filter_depth,
            default.lfo_amplitude_depth,
        ]
        .map(U7::get),
        [0x40, 0x40, 0x40, 0, 0, 0]
    );
    for stray in [
        pair(6, 0x50),
        pair(0x7F, 0x50),
        pair(0, 0x27),
        pair(0, 0x59),
    ] {
        assert_eq!(Ranges::from_destinations(&[stray]), default, "{stray:?}");
    }
    let all: Vec<Destination> = (0..6).map(|p| pair(p, 0x50)).collect();
    let ranges = Ranges::from_destinations(&all);
    assert_eq!(ranges.destinations().collect::<Vec<_>>(), all);
    assert_eq!(default.destinations().count(), 0);
}
