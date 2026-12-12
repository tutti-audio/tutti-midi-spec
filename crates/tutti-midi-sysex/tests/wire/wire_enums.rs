//! The byte-valued Machine Control enums: each writes the byte RP-013 gives and reads back
//! only the bytes it defines.

use tutti_midi_sysex::machine_control::{
    JamReference, MmcDirection, MmcEventDirection, MmcSegmentPlace, MmcSign, MmcTimeCodeName,
};
use tutti_units::{OutOfRange, RangeChecked};

/// **`new` is the inverse of `get` on the defined bytes and `None` elsewhere, and `TryFrom`
/// and `From` agree with them**: over every byte, the enum reads exactly `defined`, writes each
/// back unchanged, and refuses any other byte as an [`OutOfRange`] carrying it.
fn assert_defined<T>(defined: &[u8], new: fn(u8) -> Option<T>)
where
    T: Copy
        + std::fmt::Debug
        + PartialEq
        + RangeChecked<Raw = u8>
        + TryFrom<u8, Error = OutOfRange<T>>,
    u8: From<T>,
{
    for byte in 0..=u8::MAX {
        match new(byte) {
            Some(value) => {
                assert!(
                    defined.contains(&byte),
                    "{byte:#04x} is undefined: {value:?}"
                );
                assert_eq!(u8::from(value), byte, "{value:?}");
                assert_eq!(T::try_from(byte), Ok(value));
            }
            None => {
                assert!(!defined.contains(&byte), "{byte:#04x} is defined");
                assert_eq!(T::try_from(byte), Err(OutOfRange(byte)));
            }
        }
    }
}

/// RP-013 pp.8, 9, 11, 30, 36, 5, 68 and 44 to 47: the bytes each field defines.
#[test]
fn a_wire_enum_reads_exactly_the_bytes_the_spec_defines() {
    assert_defined(&[0, 1], MmcDirection::new);
    assert_defined(&[0, 1], MmcSign::new);
    assert_defined(&[0, 1], MmcSegmentPlace::new);
    assert_defined(&[0, 1, 2], MmcEventDirection::new);
    assert_defined(&[0, 1, 7], JamReference::new);
    let names: Vec<u8> = (0x01..=0x0F).collect();
    assert_defined(&names, MmcTimeCodeName::new);
}
