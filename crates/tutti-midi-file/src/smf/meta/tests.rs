use crate::smf::meta::TextType;

/// SMF 1.0 section 3.3: the text meta types are 01 to 09. The copyright
/// notice (02) and the Track Name (03) are a track's fields, so no kind
/// has them; every kind is in the lookup's list under its own type.
#[test]
fn every_text_kind_round_trips_its_meta_type() {
    assert_eq!(
        TextType::ALL.map(TextType::get),
        [0x01, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09]
    );
    for kind in TextType::ALL {
        assert_eq!(TextType::new(kind.get()), Some(kind));
    }
    for lead_or_unknown in [0x00, 0x02, 0x03, 0x0A] {
        assert_eq!(TextType::new(lead_or_unknown), None);
    }
}
