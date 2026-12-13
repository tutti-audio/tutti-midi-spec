//! The four MIDI modes of the Complete MIDI 1.0 Detailed Specification.

use tutti_midi1::channel_mode::ChannelMode;

/// Modes 1 to 4 are Omni On Poly, Omni On Mono, Omni Off Poly and Omni Off Mono, and a number
/// names its mode and no other.
#[test]
fn the_channel_modes_are_numbered_1_to_4() {
    assert_eq!(ChannelMode::OmniOnPoly.number(), 1);
    assert_eq!(ChannelMode::OmniOnMono.number(), 2);
    assert_eq!(ChannelMode::OmniOffPoly.number(), 3);
    assert_eq!(ChannelMode::OmniOffMono.number(), 4);
    for number in 0..=u8::MAX {
        match ChannelMode::new(number) {
            Some(mode) => assert_eq!(mode.number(), number),
            None => assert!(!(1..=4).contains(&number)),
        }
    }
}
