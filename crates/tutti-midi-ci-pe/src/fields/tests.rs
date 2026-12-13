//! Tests of the field types of the Resources.

use crate::fields::DataError;
use crate::fields::Extensions;
use crate::fields::ValueError;
use crate::header;
use crate::header::UnlistedTextError;
use crate::testing::*;
use crate::*;
use crate::{CtrlKind, CtrlValueKind};

/// **A property value reads back the variant that writes it, and other text lists every
/// value in declaration order** (M2-117 Table 5): `chPress` is spelled with a capital P
/// and `cc` is not `CC`.
#[test]
fn a_text_enum_reads_back_its_values_and_lists_them_for_other_text() {
    assert_eq!(CtrlKind::new("chPress"), Some(CtrlKind::ChannelPressure));
    assert_eq!(CtrlKind::ChannelPressure.as_str(), "chPress");
    assert_eq!(CtrlKind::new("CC"), None);
    let refused = CtrlValueKind::try_from("never").expect_err("not a value kind");
    assert_eq!(
        refused,
        UnlistedTextError {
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
    let decode =
        |extra: &str| data::Property::decode(StandardResource::ChannelList, &json(&entry(extra)));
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
                Err(DataError {
                    fault: ValueError::NotValid(InvalidValueError::Extension(
                        ExtensionError::Nested
                    )),
                    ..
                })
            ),
            "{nested}"
        );
    }
    let name = crate::header::PropertyName::new("x-obj").unwrap();
    let mut extensions = Extensions::default();
    assert_eq!(
        extensions.insert(name.clone(), json(r#"{"a":1}"#)),
        Err(ExtensionError::Nested)
    );
    assert_eq!(
        extensions.insert(name, json(r#"[{"a":1}]"#)),
        Err(ExtensionError::Nested)
    );
    assert!(extensions.is_empty());
}

// An extension is the manufacturer's when its name starts `x-` (M2-103 §6.1.4).
/// Spec: m2-103/6.1.4#2
#[test]
fn only_a_vendor_name_is_an_extension() {
    let mut extensions = Extensions::default();
    let plain = crate::header::PropertyName::new("title").unwrap();
    assert!(extensions.insert(plain, header::Json::Null).is_err());
    let vendor = crate::header::PropertyName::new("x-key").unwrap();
    assert!(extensions.insert(vendor, header::Json::Bool(true)).is_ok());
}
