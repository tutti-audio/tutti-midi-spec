use super::MetaType;
use crate::smf::META_STATUS;
use crate::smf::meta;
use crate::smf::meta::TextType;

/// SMF 1.0 section 3.3 lists the meta event types: `00` Sequence Number, `01` to
/// `09` the text events, `20` MIDI Channel Prefix, `2F` End of Track, `51` Set
/// Tempo, `54` SMPTE Offset, `58` Time Signature, `59` Key Signature and `7F`
/// Sequencer Specific, each after `FF`.
/// Spec: smf/meta-events
#[test]
fn the_type_bytes_are_those_of_section_3_3() {
    assert_eq!(META_STATUS, 0xFF);
    assert_eq!(
        MetaType::ALL.map(MetaType::get),
        [0x00, 0x02, 0x03, 0x20, 0x2F, 0x51, 0x54, 0x58, 0x59, 0x7F]
    );
}

/// A type byte is a text kind or a `MetaType` or neither, never two, and the
/// bytes of the first two are those `meta::Type` refuses.
#[test]
fn every_byte_has_one_kind_and_other_refuses_the_typed_ones() {
    for byte in 0..=u8::MAX {
        let text = TextType::new(byte).is_some();
        let typed = MetaType::new(byte).is_some();
        assert!(!(text && typed), "{byte:#04X}");
        assert_eq!(
            meta::Type::new(byte).is_some(),
            byte < 0x80 && !text && !typed,
            "{byte:#04X}"
        );
    }
}
