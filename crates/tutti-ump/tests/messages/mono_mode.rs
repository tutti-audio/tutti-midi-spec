//! Mono Mode On, Control Change 126: its channel count (M2-104 §7.4.6.1, and
//! the MIDI 1.0 Detailed Specification's Omni-Off/Mono).

use tutti_midi1::U7;
use tutti_midi1::{channel_mode::NumberOfChannels, control_change::ControllerNumber};
use tutti_ump::channel_voice::ControlValue;
use tutti_ump::midi2;
use tutti_ump::{Message, Ump};

/// The value of the MIDI 2.0 Control Change 126 packet `words` carry.
fn cc126_value(value: u32) -> ControlValue {
    let packet = Ump::masked([0x40B0_7E00, value, 0, 0]);
    match packet.decode() {
        Ok(Message::Midi2ChannelVoice(
            _,
            midi2::ChannelVoice::ControlChange { controller, value },
        )) if controller == ControllerNumber::MONO_MODE_ON => value,
        other => panic!("{other:?}"),
    }
}

/// The channel count is the top 7 bits of the 32-bit value and the other 25
/// are ignored, whatever they hold; a count the MIDI 1.0 specification does
/// not define (past 16) is no count.
/// Spec: m2-104/7.4.6.1#2
#[test]
fn the_channel_count_is_the_top_seven_bits_of_the_value() {
    for count in 0..=127u32 {
        for low in [0, 1, 0x00FF_FFFF, 0x01FF_FFFF] {
            let read = NumberOfChannels::try_from(cc126_value(count << 25 | low)).ok();
            // M = 1 to 16 channels, 0 for every voice, and nothing past 16.
            let want = match count {
                0..=16 => Some(count as u8),
                _ => None,
            };
            assert_eq!(
                read.map(NumberOfChannels::get),
                want,
                "count {count}, low bits {low:#x}"
            );
        }
    }
}

/// A count writes as the top 7 bits with the low 25 zero, and the MIDI 1.0
/// data byte is the count itself; 0 is the special case that gives every voice
/// a channel.
/// Spec: m2-104/7.4.6.1#2
#[test]
fn a_channel_count_writes_as_the_top_seven_bits_and_the_data_byte() {
    for count in 0..=16u8 {
        let channels = NumberOfChannels::new(count).unwrap();
        assert_eq!(ControlValue::from(channels).get(), u32::from(count) << 25);
        assert_eq!(
            NumberOfChannels::try_from(ControlValue::from(channels)),
            Ok(channels)
        );
        assert_eq!(channels.to_data_byte().get(), count);
        assert_eq!(
            NumberOfChannels::from_data_byte(channels.to_data_byte()),
            Some(channels)
        );
    }
    assert_eq!(NumberOfChannels::NUMBER_OF_VOICES.get(), 0);
    assert_eq!(NumberOfChannels::from_data_byte(U7::new(17).unwrap()), None);
    assert_eq!(NumberOfChannels::new(17), None);
}

fn mono_channel_counts()
-> tutti_test_support::range_contract::RangeContract<'static, NumberOfChannels, u8> {
    tutti_test_support::range_contract::RangeContract {
        new: NumberOfChannels::new,
        get: NumberOfChannels::get,
        valid: &[0, 1, 15, 16],
        invalid: &[17, 18, 255],
    }
}

/// Mono Mode On carries a channel count of 0 to 16 (M2-104 §7.4.6.1).
/// Spec: m2-104/7.4.6.1#1
#[test]
fn a_mono_channel_count_keeps_the_range_contract() {
    tutti_test_support::range_contract::check_range_contract(&mono_channel_counts());
}

/// A channel count reads back through its own range check.
#[cfg(feature = "serde")]
#[test]
fn a_mono_channel_count_keeps_the_range_through_serde() {
    tutti_test_support::range_contract::check_range_serde(&mono_channel_counts());
}
