use super::*;

fn control(number: u8, value: u8) -> Control {
    Control {
        controller: ControllerNumber::new(number).unwrap(),
        value: U7::new(value).unwrap(),
    }
}

/// General MIDI 2 section 4.8's table: Volume (07H) is relative with 40H for 100 %, up to
/// 127/64, and Pan (0AH), Reverb Send (5BH) and Chorus Send (5DH) are in place of the preset.
///
/// Spec: gm2/rx/key-based-controllers
#[test]
fn the_four_controllers_of_the_table_set_a_key() {
    let mut controls = Controls::default();
    for pair in [control(1, 9), control(0x0B, 9), control(0x78, 9)] {
        controls.set(pair);
    }
    assert_eq!(controls, Controls::PRESET, "not in the table");
    assert_eq!(controls.controls().count(), 0);
    let table = [
        control(0x07, 1),
        control(0x0A, 2),
        control(0x5B, 3),
        control(0x5D, 4),
    ];
    table.into_iter().for_each(|pair| controls.set(pair));
    assert_eq!(
        [
            Some(controls.volume),
            controls.pan,
            controls.reverb_send,
            controls.chorus_send
        ]
        .map(|value| value.map(U7::get)),
        [Some(1), Some(2), Some(3), Some(4)]
    );
    assert_eq!(controls.controls().collect::<Vec<_>>(), table);
    assert_eq!(
        [0, 0x40, 0x7F].map(|v| volume_ratio(U7::new(v).unwrap()).get()),
        [0.0, 1.0, 127.0 / 64.0]
    );
}
