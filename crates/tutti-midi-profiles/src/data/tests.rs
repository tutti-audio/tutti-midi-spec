use super::*;

/// M2-125 Table 11, M2-123 Figure 7: bit `n` is `D(n % 7)` of byte `n / 7`, the first byte lowest.
#[test]
fn a_bit_is_d_of_n_mod_7_in_byte_n_div_7() {
    for (bit, bytes) in [
        (0, [0x01, 0x00, 0x00]),
        (6, [0x40, 0x00, 0x00]),
        (7, [0x00, 0x01, 0x00]),
        (13, [0x00, 0x40, 0x00]),
        (14, [0x00, 0x00, 0x01]),
        (20, [0x00, 0x00, 0x40]),
    ] {
        let bitmap = Bitmap::new(1 << bit);
        assert_eq!(bitmap.to_bytes::<3>(), bytes, "bit {bit}");
        assert_eq!(Bitmap::read::<3>(&bytes, u64::MAX), Ok(bitmap), "bit {bit}");
        assert!(bitmap.flag(bit));
    }
}

#[test]
fn flags_are_the_first_bits_in_order() {
    let bitmap = Bitmap::of_flags([true, false, true, true]);
    assert_eq!(bitmap.bits(), 0b1101);
    assert_eq!(bitmap.to_bytes::<1>(), [0b1101]);
}

#[test]
fn nine_bytes_hold_63_bits() {
    let full = Bitmap::new((1 << 63) - 1);
    assert_eq!(full.to_bytes::<9>(), [0x7F; 9]);
    assert_eq!(Bitmap::read::<9>(&[0x7F; 9], (1 << 63) - 1), Ok(full));
}

#[test]
fn reading_refuses_a_wrong_length_a_top_bit_and_a_reserved_bit() {
    assert_eq!(
        Bitmap::read::<2>(&[0], u64::MAX),
        Err(DataError::Length {
            expected: 2,
            got: 1
        })
    );
    assert_eq!(
        Bitmap::read::<2>(&[0, 0x80], u64::MAX),
        Err(DataError::NotSevenBit { index: 1 })
    );
    // Bit 8 is D1 of byte 1, outside the defined bit 0.
    assert_eq!(
        Bitmap::read::<2>(&[0x01, 0x02], 0x01),
        Err(DataError::ReservedBits { bits: 0x100 })
    );
}
