//! `tutti_ump::sysex7::Message`: a borrowed, checked, complete MIDI 1.0 SysEx message.

use tutti_ump::sysex7;
use tutti_ump::sysex7::first_non_seven_bit;

/// The least message is the two delimiters.
#[test]
fn the_minimum_message_is_f0_f7() {
    let message = sysex7::Message::try_from(&[0xF0, 0xF7][..]).unwrap();
    assert_eq!(message.bytes(), [0xF0, 0xF7]);
    assert_eq!(message.payload().bytes(), [] as [u8; 0]);
}

/// A message with a payload hands back both views.
#[test]
fn bytes_and_payload() {
    let raw = [0xF0, 0x7E, 0x7F, 0x00, 0xF7];
    let message = sysex7::Message::try_from(&raw[..]).unwrap();
    assert_eq!(message.bytes(), raw);
    assert_eq!(message.payload().bytes(), [0x7E, 0x7F, 0x00]);
    assert_eq!(<&[u8]>::from(message), raw);
}

/// A message that does not start with `F0` (or is empty) is refused as
/// `MissingStart`, whatever else is wrong with it, and the error says why in words.
#[test]
fn no_f0_is_missing_start() {
    for raw in [
        &[][..],
        &[0x7E, 0x7F, 0xF7],
        &[0xF7, 0xF7],
        &[0xF7],
        &[0x80, 0xF7],
    ] {
        assert_eq!(
            sysex7::Message::try_from(raw),
            Err(sysex7::Error::MissingStart),
            "{raw:x?}"
        );
    }
    let why = sysex7::Message::try_from(&[1u8, 2][..])
        .unwrap_err()
        .to_string();
    assert!(why.contains("0xF0"), "{why}");
}

/// A message that starts with `F0` but does not end with `F7` is refused as
/// `MissingEnd`; the lone `F0` is one such byte, since one byte cannot be both
/// delimiters.
#[test]
fn no_f7_is_missing_end() {
    for raw in [
        &[0xF0][..],
        &[0xF0, 0x7E, 0x7F],
        &[0xF0, 0xF0],
        &[0xF0, 0x01, 0xFF],
    ] {
        assert_eq!(
            sysex7::Message::try_from(raw),
            Err(sysex7::Error::MissingEnd),
            "{raw:x?}"
        );
    }
}

/// An interior byte of 0x80 or more (a status byte and `F7` included) is
/// refused with its position counted from the `F0`.
#[test]
fn a_wide_interior_byte_names_its_index() {
    for bad in [0x80, 0x90, 0xF0, 0xF7, 0xFF] {
        assert_eq!(
            sysex7::Message::try_from(&[0xF0, 0x01, bad, 0x02, 0xF7][..]),
            Err(sysex7::Error::NotSevenBit { index: 2 }),
            "{bad:#x}"
        );
    }
    assert!(sysex7::Message::try_from(&[0xF0, 0x7F, 0xF7][..]).is_ok());
}

/// The index of the first byte with its top bit set, or `None` when every byte is a
/// 7-bit data byte.
#[test]
fn the_first_byte_with_its_top_bit_set_is_found() {
    assert_eq!(first_non_seven_bit(&[0, 0x7F, 0x80, 0xFF]), Some(2));
    assert_eq!(first_non_seven_bit(&[0, 0x7F]), None);
    assert_eq!(first_non_seven_bit(&[]), None);
}
