//! Tests of the field types of the Resources.

use crate::header;
use crate::property::Error;
use crate::property::InvalidValueError;
use crate::property::ManufacturerSpecific;
use crate::property::ManufacturerSpecificError;
use crate::property::ValueError;
use crate::resource::Defined;
use crate::resource::controllers::CtrlType;
use crate::resource::controllers::CtrlValueKind;
use crate::resource::controllers::CtrlValueKindError;
use crate::testing::*;
use crate::*;

/// **A property value reads back the variant that writes it, and other text lists every
/// value in declaration order** (M2-117 Table 5): `chPress` is spelled with a capital P
/// and `cc` is not `CC`.
#[test]
fn a_text_enum_reads_back_its_values_and_lists_them_for_other_text() {
    assert_eq!(CtrlType::new("chPress"), Some(CtrlType::ChannelPressure));
    assert_eq!(CtrlType::ChannelPressure.as_str(), "chPress");
    assert_eq!(CtrlType::new("CC"), None);
    let refused = CtrlValueKind::try_from("never").expect_err("not a value kind");
    assert_eq!(
        refused,
        CtrlValueKindError {
            allowed: &["absolute", "relative", "both", "none"],
        }
    );
    for text in refused.allowed {
        let kind = CtrlValueKind::new(text).expect("a listed value reads");
        assert_eq!(kind.as_str(), *text);
    }
}

// M2-103 §8.6.1: a list object holds plain values and arrays of plain values or
// strings, never a nested object; an `x-` property is no exception, read or inserted.
/// Spec: m2-103/8.6.1#3
#[test]
fn a_list_object_extension_holds_no_nested_object() {
    let entry = |extra: &str| format!(r#"[{{"title":"T","channel":1,{extra}}}]"#);
    let decode = |extra: &str| property::Data::decode(Defined::ChannelList, &json(&entry(extra)));
    for plain in [
        r#""x-s":"a""#,
        r#""x-n":null"#,
        r#""x-a":[1,"b",true,null]"#,
        r#""x-e":[]"#,
    ] {
        assert!(decode(plain).is_ok(), "{plain}");
    }
    for nested in [
        r#""x-obj":{"a":1}"#,
        r#""x-arrobj":[{"a":1}]"#,
        r#""x-arrarr":[[1]]"#,
    ] {
        assert!(
            matches!(
                decode(nested),
                Err(Error {
                    fault: ValueError::NotValid(InvalidValueError::Extension(
                        ManufacturerSpecificError::Nested
                    )),
                    ..
                })
            ),
            "{nested}"
        );
    }
    let name = crate::header::PropertyName::new("x-obj").unwrap();
    let mut manufacturer_specific = ManufacturerSpecific::default();
    assert_eq!(
        manufacturer_specific.insert(name.clone(), json(r#"{"a":1}"#)),
        Err(ManufacturerSpecificError::Nested)
    );
    assert_eq!(
        manufacturer_specific.insert(name, json(r#"[{"a":1}]"#)),
        Err(ManufacturerSpecificError::Nested)
    );
    assert!(manufacturer_specific.is_empty());
}

// An extension is the manufacturer's when its name starts `x-` (M2-103 §6.1.4).
/// Spec: m2-103/6.1.4#2
#[test]
fn only_a_vendor_name_is_an_extension() {
    let mut manufacturer_specific = ManufacturerSpecific::default();
    let plain = crate::header::PropertyName::new("title").unwrap();
    assert!(
        manufacturer_specific
            .insert(plain, header::Json::Null)
            .is_err()
    );
    let vendor = crate::header::PropertyName::new("x-key").unwrap();
    assert!(
        manufacturer_specific
            .insert(vendor, header::Json::Bool(true))
            .is_ok()
    );
}
