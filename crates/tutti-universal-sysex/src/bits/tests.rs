use tutti_midi1::U7;

use super::Bits;

/// A flag sits in its bit alone, and a field keeps only its width and sits at its offset.
///
/// Spec: m1/data-byte#1
#[test]
fn flags_and_fields_sit_at_their_bits() {
    let byte = Bits::zero()
        .with_flag(6, true)
        .with_flag(5, false)
        .with_field(0, 4, 0b1_0110)
        .with_field(4, 1, 0b11)
        .byte();
    assert_eq!(byte.get(), 0b0101_0110);
    let bits = Bits::new(byte);
    assert!(bits.is_set(6) && !bits.is_set(5));
    assert_eq!(bits.field(0, 4), 0b0110);
    assert_eq!(bits.field(4, 3), 0b101);
    assert!(bits.any(1, 2) && !bits.any(3, 1));
}

/// Every data byte is the sum of its seven bits read as flags.
///
/// Spec: m1/data-byte#2
#[test]
fn a_byte_read_flag_by_flag_builds_itself() {
    for raw in 0..=127 {
        let bits = Bits::new(U7::new(raw).unwrap());
        let built = (0..7).fold(Bits::zero(), |built, bit| {
            built.with_flag(bit, bits.is_set(bit))
        });
        assert_eq!(built.byte().get(), raw);
    }
}
