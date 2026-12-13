//! The byte-valued Machine Control enums: each writes the byte RP-013 gives and reads back
//! only the bytes it defines.

use tutti_test_support::range_contract::{RangeContract, check_range_contract};
use tutti_units::{OutOfRange, RangeChecked};
use tutti_universal_sysex::MtcRate;
use tutti_universal_sysex::machine_control::{
    JamReference, MmcDirection, MmcEventDirection, MmcSegmentPlace, MmcShortFrames, MmcSign,
    MmcTimeCodeName,
};

/// **A wire enum keeps the range contract on exactly the bytes the spec defines**: `new`,
/// `get`, `TryFrom` and `From` agree on each defined byte, and every other byte is refused with
/// an [`OutOfRange`] that carries it.
fn assert_defined<T>(defined: &[u8], new: fn(u8) -> Option<T>)
where
    T: Copy
        + std::fmt::Debug
        + PartialEq
        + RangeChecked<Raw = u8>
        + TryFrom<u8, Error = OutOfRange<T>>,
    u8: From<T>,
{
    let undefined: Vec<u8> = (0..=u8::MAX).filter(|b| !defined.contains(b)).collect();
    check_range_contract(&RangeContract {
        new,
        get: u8::from,
        valid: defined,
        invalid: &undefined,
    });
    for &byte in &undefined {
        assert_eq!(T::try_from(byte), Err(OutOfRange(byte)));
    }
}

/// RP-013 pp.8, 9, 11, 30, 36, 5, 68 and 44 to 47: the bytes each field defines.
///
/// Spec: rp-013/p.8#7
#[test]
fn a_wire_enum_reads_exactly_the_bytes_the_spec_defines() {
    assert_defined(&[0, 1], MmcDirection::new);
    assert_defined(&[0, 1], MmcSign::new);
    assert_defined(&[0, 1], MmcSegmentPlace::new);
    assert_defined(&[0, 1, 2], MmcEventDirection::new);
    assert_defined(&[0, 1, 7], JamReference::new);
    let names: Vec<u8> = (0x01..=0x0F).collect();
    assert_defined(&names, MmcTimeCodeName::new);
    assert_defined(&[0, 1, 2, 3], MtcRate::new);
}

/// RP-013 p.9: a short time code's frames are `0` to `29`.
///
/// Spec: rp-013/p.9#2
#[test]
fn a_short_time_codes_frames_keep_the_range_contract() {
    check_range_contract(&RangeContract {
        new: MmcShortFrames::new,
        get: MmcShortFrames::get,
        valid: &[0, 1, 29],
        invalid: &[30, 31, 0x7F, 0x80, 0xFF],
    });
}
