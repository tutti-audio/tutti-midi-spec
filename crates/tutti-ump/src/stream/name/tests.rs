use super::*;
use crate::Form;
use crate::stream::text_packets;

fn collect<const W: usize>(bytes: &[u8]) -> Vec<(Form, [u8; W])> {
    text_packets::<W>(bytes).collect()
}

// The longest text of each kind, from the packet counts of M2-104 section 7.1.4,
// section 7.1.5 and section 7.1.9.
/// Spec: m2-104/7.1.4#3, m2-104/7.1.5#6, m2-104/7.1.9#5, m2-124/4.4#6
#[test]
fn a_name_holds_exactly_what_its_packets_carry() {
    assert!(EndpointName::new(&"a".repeat(98)).is_ok());
    assert!(EndpointName::new(&"a".repeat(99)).is_err());
    assert!(FunctionBlockName::new(&"a".repeat(91)).is_ok());
    assert!(FunctionBlockName::new(&"a".repeat(92)).is_err());
    assert!(ProductInstanceId::new(&"a".repeat(42)).is_ok());
    assert!(ProductInstanceId::new(&"a".repeat(43)).is_err());
}

/// The text bytes of a message are UTF-8, and an Id's are ASCII
/// `32..=126`; the two types read them, and give them back, the same way.
///
/// Spec: m2-104/7.1.4, m2-104/7.1.5
#[test]
fn a_name_and_an_instance_id_have_one_method_set() {
    let name = EndpointName::new("Pi\u{e8}ce").unwrap();
    assert_eq!(
        (name.as_str(), name.as_bytes()),
        ("Pi\u{e8}ce", "Pi\u{e8}ce".as_bytes())
    );
    let id = ProductInstanceId::from_bytes(b"SN-0001").unwrap();
    assert_eq!(
        (id.as_str(), id.as_bytes()),
        ("SN-0001", b"SN-0001".as_slice())
    );
    assert!(ProductInstanceId::from_bytes(&[0xFF]) == Err(InstanceIdError::NotUtf8));
    assert!(!id.is_empty());
    assert!(ProductInstanceId::new("").unwrap().is_empty());
    assert_eq!(format!("{id:?}"), "\"SN-0001\"");
}

#[test]
fn a_nul_cannot_be_in_a_name_because_it_ends_one() {
    assert!(EndpointName::new("a\0b").is_err());
    assert_eq!(EndpointName::new("").unwrap().as_str(), "");
    assert!(EndpointName::new("").unwrap().is_empty());
    assert_eq!(EndpointName::new("Pièce 5").unwrap().as_str(), "Pièce 5");
}

/// M2-104 section 1.8: MIDI messages carry only NFC-normalized UTF-8 text. A name is kept as given: text in NFC
/// is kept, text that is not is refused, never composed.
#[test]
fn a_name_is_refused_unless_it_is_in_nfc() {
    // "e" and a combining acute accent are not NFC: the one character "é" is.
    let decomposed = "Cafe\u{301}";
    let composed = "Caf\u{e9}";
    assert_eq!(EndpointName::new(decomposed), Err(NameError::NotNfc));
    assert_eq!(FunctionBlockName::new(decomposed), Err(NameError::NotNfc));
    assert!(EndpointName::new(decomposed).is_err());
    assert_eq!(EndpointName::new(composed).unwrap().as_str(), composed);
    // The bound is on the bytes given: 49 composed "é" are 98 bytes and fit an Endpoint Name,
    // a fiftieth does not.
    assert!(EndpointName::new(&"\u{e9}".repeat(49)).is_ok());
    assert_eq!(
        EndpointName::new(&"\u{e9}".repeat(50)),
        Err(NameError::Text(BoundedTextError::TooLong { max: 98 }))
    );
    // Hangul jamo that compose into a syllable are not NFC, the syllable is.
    assert!(EndpointName::new("\u{ac00}").is_ok());
    assert_eq!(
        EndpointName::new("\u{1100}\u{1161}"),
        Err(NameError::NotNfc)
    );
}

/// Spec: m2-104/1.8#2
#[test]
fn a_leading_byte_order_mark_is_refused() {
    let bom = "\u{FEFF}Piano";
    assert!(EndpointName::new(bom).is_err());
    assert!(FunctionBlockName::new(bom).is_err());
    assert!(EndpointName::new("Piano").is_ok());
}

// section 7.1.5: ASCII 32 to 126.
/// Spec: m2-104/7.1.5#4
#[test]
fn an_instance_id_is_printable_ascii() {
    assert!(ProductInstanceId::new(" ~").is_ok());
    assert!(ProductInstanceId::new("\u{1f}").is_err());
    assert!(ProductInstanceId::new("\u{7f}").is_err());
    assert!(ProductInstanceId::new("é").is_err());
}

// section 7.1.4: a message under 15 bytes is Complete, else a Start, up to five
// Continue and an End.
/// Spec: m2-104/7.1.4#3, m2-104/7.1.4#4, m2-104/7.1.4#5
#[test]
fn packets_are_complete_start_continue_end() {
    // Each filter bit set is due a reply, so an empty name is a Complete of zeros.
    assert_eq!(collect::<14>(b""), [(Form::Complete, [0; 14])]);
    let one = collect::<14>(&[b'a'; 14]);
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].0, Form::Complete);
    let two = collect::<14>(&[b'a'; 15]);
    assert_eq!(
        two.iter().map(|p| p.0).collect::<Vec<_>>(),
        [Form::Start, Form::End]
    );
    assert_eq!(two[1].1[..2], [b'a', 0]);
    let seven = collect::<14>(&[b'a'; 98]);
    assert_eq!(
        seven.iter().map(|p| p.0).collect::<Vec<_>>(),
        [
            Form::Start,
            Form::Continue,
            Form::Continue,
            Form::Continue,
            Form::Continue,
            Form::Continue,
            Form::End
        ]
    );
    assert!(seven[6].1.iter().all(|&b| b == b'a'));
}

// section 7.1.4, section 7.1.5, section 7.1.9: a name at its limit is seven, seven and three packets.
/// Spec: m2-104/7.1.4#3, m2-104/7.1.5#6, m2-104/7.1.9#5
#[test]
fn the_longest_names_are_seven_seven_and_three_packets() {
    assert_eq!(
        collect::<14>(EndpointName::new(&"a".repeat(98)).unwrap().as_bytes()).len(),
        7
    );
    assert_eq!(
        collect::<13>(FunctionBlockName::new(&"a".repeat(91)).unwrap().as_bytes()).len(),
        7
    );
    assert_eq!(
        collect::<14>(
            ProductInstanceId::new(&"a".repeat(42))
                .unwrap()
                .as_str()
                .as_bytes()
        )
        .len(),
        3
    );
}

// A refusal says which rule it broke, and the text types read, show and parse
// as text.
#[test]
fn a_refused_text_says_why() {
    assert_eq!(
        EndpointName::new(&"a".repeat(99)),
        Err(NameError::Text(BoundedTextError::TooLong { max: 98 }))
    );
    assert_eq!(
        FunctionBlockName::new(&"a".repeat(92)),
        Err(NameError::Text(BoundedTextError::TooLong { max: 91 }))
    );
    assert_eq!(
        EndpointName::new("a\0b"),
        Err(NameError::Text(BoundedTextError::Nul))
    );
    assert_eq!(
        EndpointName::new("\u{FEFF}Keys"),
        Err(NameError::Text(BoundedTextError::Bom))
    );
    assert_eq!(EndpointName::new("Cafe\u{301}"), Err(NameError::NotNfc));
    assert_eq!(
        ProductInstanceId::new("a\0"),
        Err(InstanceIdError::NotPrintableAscii)
    );
    assert_eq!(
        ProductInstanceId::new("caf\u{e9}"),
        Err(InstanceIdError::NotPrintableAscii)
    );
    assert_eq!(
        ProductInstanceId::new(&"a".repeat(43)),
        Err(InstanceIdError::Text(BoundedTextError::TooLong { max: 42 }))
    );
}

#[test]
fn the_text_types_convert_display_and_parse() {
    let name: EndpointName = "Keystep".parse().unwrap();
    assert_eq!(name.to_string(), "Keystep");
    assert_eq!(name.as_ref() as &str, "Keystep");
    assert_eq!(
        "Keys".parse::<FunctionBlockName>().unwrap().as_str(),
        "Keys"
    );
    let id: ProductInstanceId = "SN-0001".parse().unwrap();
    assert_eq!(
        (id.to_string(), id.as_ref() as &str),
        ("SN-0001".into(), "SN-0001")
    );
    assert!("a\0".parse::<EndpointName>().is_err());
}

#[test]
fn product_instance_ids_order_by_their_text() {
    let instance_id = |text| ProductInstanceId::new(text).unwrap();
    assert!(instance_id("a") < instance_id("ab"));
    assert!(instance_id("ab") < instance_id("b"));
    assert!(instance_id("") < instance_id("a"));
    assert!(instance_id("Z") < instance_id("a"));
    assert_eq!(
        instance_id("x").cmp(&instance_id("x")),
        std::cmp::Ordering::Equal
    );
}

/// A multibyte character that would straddle the bound is refused whole: 90
/// bytes and an e-acute is 92, 89 and one is exactly 91.
#[test]
fn a_character_straddling_the_bound_is_refused_not_split() {
    let straddling = format!("{}é", "a".repeat(90));
    assert!(
        FunctionBlockName::new(&straddling).is_err(),
        "an e-acute across byte 91 is refused"
    );
    assert_eq!(
        FunctionBlockName::new(&straddling),
        Err(NameError::Text(BoundedTextError::TooLong { max: 91 }))
    );
    let exact = format!("{}é", "a".repeat(89));
    assert_eq!(FunctionBlockName::new(&exact).unwrap().as_bytes().len(), 91);
}

#[cfg(feature = "serde")]
mod serde_text {
    use super::*;

    /// A name and an Id serialise as their bare text and read back; a decode
    /// that is not a name is refused.
    #[test]
    fn the_text_types_round_trip_as_text_and_refuse_a_bad_decode() {
        let name = EndpointName::new("Caf\u{e9}").unwrap();
        assert_eq!(serde_json::to_string(&name).unwrap(), "\"Caf\u{e9}\"");
        assert_eq!(
            serde_json::from_str::<EndpointName>("\"Caf\u{e9}\"").unwrap(),
            name
        );
        let id = ProductInstanceId::new("SN-0001").unwrap();
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"SN-0001\"");
        assert_eq!(
            serde_json::from_str::<ProductInstanceId>("\"SN-0001\"").unwrap(),
            id
        );
        assert!(serde_json::from_str::<EndpointName>(&format!("\"{}\"", "a".repeat(99))).is_err());
        assert!(serde_json::from_str::<EndpointName>("\"\\u0000\"").is_err());
        assert!(serde_json::from_str::<EndpointName>("\"Cafe\u{301}\"").is_err());
        assert!(serde_json::from_str::<ProductInstanceId>("\"caf\u{e9}\"").is_err());
        assert!(
            serde_json::from_str::<ProductInstanceId>(&format!("\"{}\"", "a".repeat(43))).is_err()
        );
    }
}

/// M2-104 section 7.1.5 sets no minimum, so an empty Id is one.
#[test]
fn an_empty_instance_id_is_accepted() {
    assert_eq!(ProductInstanceId::new("").unwrap().as_str(), "");
}

/// The character check runs before the length: text that is too long and also
/// holds a non-printable byte is refused as `NotPrintableAscii`.
#[test]
fn an_instance_id_names_its_character_before_its_length() {
    let both = format!("{}\u{7f}", "a".repeat(50));
    assert_eq!(
        ProductInstanceId::new(&both),
        Err(InstanceIdError::NotPrintableAscii)
    );
}

/// A display name is composed to NFC, cut at a character boundary
/// within the bound, and refused for a NUL or leading BOM even in the part that is cut.
///
/// Spec: m2-104/1.8#1
#[test]
fn a_truncated_name_is_composed_cut_on_a_boundary_and_refuses_nul_and_bom() {
    // "e" and a combining acute compose to one two-byte character.
    let composed = FunctionBlockName::truncated("e\u{301}").unwrap();
    assert_eq!(composed.as_str(), "\u{e9}");
    // 90 bytes then a two-byte character: the cut falls before it, not inside.
    let text = format!("{}\u{e9}", "a".repeat(90));
    assert_eq!(
        FunctionBlockName::truncated(&text).unwrap().as_str(),
        "a".repeat(90)
    );
    assert_eq!(
        FunctionBlockName::truncated(&"a".repeat(98))
            .unwrap()
            .as_str(),
        "a".repeat(91)
    );
    // The NUL is in the cut-off tail.
    assert_eq!(
        FunctionBlockName::truncated(&format!("{}\0", "a".repeat(100))),
        Err(NameError::Text(BoundedTextError::Nul))
    );
    assert_eq!(
        FunctionBlockName::truncated("\u{FEFF}a"),
        Err(NameError::Text(BoundedTextError::Bom))
    );
    assert_eq!(
        FunctionBlockName::truncated(""),
        Ok(FunctionBlockName::EMPTY)
    );
}

/// The display cut composes before it cuts: 49 "e" with a combining
/// accent are 147 bytes as sent and 98 composed, and a fiftieth is cut away whole.
///
/// Spec: m2-104/1.8#1
#[test]
fn a_truncated_name_is_composed_before_it_is_cut() {
    assert_eq!(
        FunctionBlockName::truncated(&"e\u{301}".repeat(60))
            .unwrap()
            .as_str(),
        "\u{e9}".repeat(45)
    );
}
