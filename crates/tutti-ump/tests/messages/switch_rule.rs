//! The switch rule: 0 to 63 off, 64 to 127 on.

use tutti_midi1::U7;
use tutti_ump::midi2::ControlValue;

/// MIDI 1.0 Detailed Specification, Control Change messages: a switch is off from 0 to 63 and on
/// from 64; M2-115 §4.1 scales a 7-bit value so the rule holds on the 32-bit word.
/// Spec: m1/control-change-switch, m1/rx/switches
#[test]
fn a_switch_is_on_from_64_in_both_protocols() {
    for raw in 0..=127u8 {
        let seven = U7::new(raw).unwrap();
        assert_eq!(ControlValue::from(seven).is_on(), raw >= 64, "{raw}");
    }
    assert!(!ControlValue::new(0x7FFF_FFFF).is_on());
    assert!(ControlValue::new(0x8000_0000).is_on());
}
