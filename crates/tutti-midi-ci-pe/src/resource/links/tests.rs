//! Tests of the resource link.

use crate::property::InvalidValueError;
use crate::resource::Defined;
use crate::resource::links::ConfirmIcon;
use crate::resource::links::ConfirmType;
use crate::resource::links::CustomRole;
use crate::resource::links::LinkRole;
mod data;

use crate::header;
use crate::testing::*;
use crate::*;
use tutti_midi_ci::property_exchange::MessageKind;
use tutti_midi_testing::collected;

/// Spec: m2-105/4.5#2
// M2-117 §3.4.1 Table 17: a link has a `role`, `cluster` among them, of at most 32
// characters (M2-103 Table 64).
#[test]
fn a_link_role_is_at_most_32_characters() {
    let link = |role: &str| {
        format!(
            r#"[{{"title":"T","channel":1,"links":[{{"resource":"ChCtrlList","resId":"m","role":"{role}"}}]}}]"#
        )
    };
    assert!(decode(Defined::ChannelList, &link("cluster")).is_ok());
    assert!(decode(Defined::ChannelList, &link(&"r".repeat(32))).is_ok());
    assert!(decode(Defined::ChannelList, &link(&"r".repeat(33))).is_err());
}

// M2-103 §13.1.2: the options of a selector Link are a List Resource.
/// Spec: m2-103/13.1.2#5
#[test]
fn a_selector_link_needs_a_list_resource_for_its_options() {
    let entry = |resource: &str| {
        format!(
            r#"[{{"title":"T","channel":1,"links":[{{"resource":"{resource}","role":"selectorAction",
            "actionResource":"X-Set","selectedProperty":"value"}}]}}]"#
        )
    };
    let decode = |resource: &str| {
        crate::property::Data::decode(Defined::ChannelList, &json(&entry(resource)))
    };
    assert!(decode("X-OptionList").is_ok());
    assert!(matches!(
        decode("X-Options"),
        Err(property::Error {
            fault: property::ValueError::NotValid(InvalidValueError::NotAListResource),
            ..
        })
    ));
}

/// Spec: m2-103/13.1.1#1
// M2-103 §13.1.1 Table 69: a ProgramList entry with `simpleAction` Links, each with
// its `propData`.
#[test]
fn a_simple_action_link_reads_table_69() {
    let text = r#"[{"bankPC":[0,1,1],"title":"Piano","links":[
        {"resource":"X-Copy","propData":"0_1_1","role":"simpleAction","title":"copy"},
        {"resource":"X-Paste","propData":"0_1_1","role":"simpleAction","title":"paste",
         "confirmMsg":"Paste over Piano?","confirmType":"yesno","confirmIcon":"warning"}]}]"#;
    let data = crate::property::Data::decode(Defined::ProgramList, &json(text)).unwrap();
    let crate::property::Data::ProgramList(list) = &data else {
        panic!("not ProgramList");
    };
    let links = &list.as_slice()[0].links;
    let Some(LinkRole::SimpleAction(copy)) = &links[0].role else {
        panic!("not simple");
    };
    assert_eq!(copy.prop_data, header::Json::String("0_1_1".to_owned()));
    assert!(copy.confirmation.is_none());
    let Some(LinkRole::SimpleAction(paste)) = &links[1].role else {
        panic!("not simple");
    };
    let confirmation = paste.confirmation.as_ref().unwrap();
    assert_eq!(confirmation.confirm_type, Some(ConfirmType::YesNo));
    assert_eq!(confirmation.confirm_icon, Some(ConfirmIcon::Warning));
    assert_eq!(data.to_json(), Ok(json(text)));
}

// M2-103 §13.1.1 Table 68: `propData` is required of a `simpleAction`; the question
// of a confirmation needs its message.
#[test]
fn a_simple_action_requires_its_properties() {
    let entry = |link: &str| format!(r#"[{{"title":"T","channel":1,"links":[{link}]}}]"#);
    let good = r#"{"resource":"X-A","role":"simpleAction","propData":1}"#;
    assert!(crate::property::Data::decode(Defined::ChannelList, &json(&entry(good))).is_ok());
    for bad in [
        r#"{"resource":"X-A","role":"simpleAction"}"#,
        r#"{"resource":"X-A","role":"simpleAction","propData":1,"confirmType":"yesno"}"#,
        r#"{"resource":"X-A","role":"simpleAction","propData":1,"confirmMsg":"?","confirmType":"maybe"}"#,
        r#"{"resource":"X-A","role":"simpleAction","propData":1,"confirmMsg":"?","confirmIcon":"star"}"#,
    ] {
        assert!(
            crate::property::Data::decode(Defined::ChannelList, &json(&entry(bad))).is_err(),
            "{bad}"
        );
    }
}

// M2-103 §13.1.2 Table 73: a ChannelList with a `selectorAction` Link.
/// Spec: m2-103/13.1.2#2, m2-103/13.1#1, m2-103/13.1.2#1
#[test]
fn a_selector_action_link_reads_table_73() {
    let data =
        crate::property::Data::decode(Defined::ChannelList, &json(selector_channels())).unwrap();
    let crate::property::Data::ChannelList(list) = &data else {
        panic!("not ChannelList");
    };
    let link = &list.as_slice()[0].links[0];
    let Some(LinkRole::SelectorAction(action)) = &link.role else {
        panic!("not a selector");
    };
    assert_eq!(link.resource, custom("X-AudioOutList"));
    assert_eq!(action.action_resource, custom("X-Output"));
    assert_eq!(action.action_res_id, Some(resource_id("ch1")));
    assert_eq!(action.selected_property.as_str(), "output");
    assert_eq!(data.to_json(), Ok(json(selector_channels())));
}

// M2-103 Table 72: `actionResource` and `selectedProperty` are required of a
// `selectorAction`.
#[test]
fn a_selector_action_requires_its_properties() {
    let entry = |link: &str| format!(r#"[{{"title":"T","channel":1,"links":[{link}]}}]"#);
    for bad in [
        r#"{"resource":"X-L","role":"selectorAction","selectedProperty":"output"}"#,
        r#"{"resource":"X-L","role":"selectorAction","actionResource":"X-O"}"#,
        r#"{"resource":"X-L","role":"selectorAction","actionResource":"X-O","selectedProperty":"not a name"}"#,
    ] {
        assert!(
            crate::property::Data::decode(Defined::ChannelList, &json(&entry(bad))).is_err(),
            "{bad}"
        );
    }
}

// M2-103 §13 Table 64: any other role is kept by its name, of at most 32
// characters, the manufacturer's `x-` roles among them.
#[test]
fn another_role_is_kept_by_name() {
    let entry = |role: &str| {
        format!(r#"[{{"title":"T","channel":1,"links":[{{"resource":"X-A","role":"{role}"}}]}}]"#)
    };
    let text = entry("x-vendorRole");
    let crate::property::Data::ChannelList(list) =
        crate::property::Data::decode(Defined::ChannelList, &json(&text)).unwrap()
    else {
        panic!("not ChannelList");
    };
    assert!(
        matches!(&list.as_slice()[0].links[0].role, Some(LinkRole::Custom(n)) if n.as_str() == "x-vendorRole")
    );
    assert!(
        crate::property::Data::decode(Defined::ChannelList, &json(&entry(&"r".repeat(33))))
            .is_err()
    );
}

// M2-103 Table 72: a `resId` of a Link, and the `actionResId` of a selector, are 1 to
// 36 characters of letters, digits and underscores, and no other.
/// Spec: m2-103/13.1.2#7
#[test]
fn a_link_res_id_has_only_the_characters_of_a_res_id() {
    let entry = |res_id: &str, action_res_id: &str| {
        format!(
            r#"[{{"title":"T","channel":1,"links":[{{"resource":"X-OptionList","resId":"{res_id}",
            "role":"selectorAction","actionResource":"X-O","actionResId":"{action_res_id}",
            "selectedProperty":"p"}}]}}]"#
        )
    };
    let reads =
        |text: String| crate::property::Data::decode(Defined::ChannelList, &json(&text)).is_ok();
    assert!(reads(entry("a_1", "b_2")));
    let too_long = "a".repeat(37);
    for bad in ["", "a b", "a-b", "a/b", "a.b", too_long.as_str()] {
        assert!(!reads(entry(bad, "b_2")), "resId {bad:?}");
        assert!(!reads(entry("a_1", bad)), "actionResId {bad:?}");
    }
    // The resId the Initiator fills into the Set it makes is the Link's, in those
    // characters.
    let text = r#"[{"title":"T","channel":1,"links":[{"resource":"X-OptionList","resId":"a_1",
        "role":"selectorAction","actionResource":"X-ProgramEdit","actionResId":"abcd",
        "selectedProperty":"p"}]}]"#;
    let crate::property::Data::ChannelList(list) =
        crate::property::Data::decode(Defined::ChannelList, &json(text)).unwrap()
    else {
        panic!("not ChannelList");
    };
    let mut chosen = header::Object::new();
    chosen.insert("p", program_edit().to_json().unwrap());
    let set = inquiry::Set::from_selection(&list.as_slice()[0].links[0], &chosen).unwrap();
    let mut link = Link::new(store(), 256);
    let made = collected(|out| link.init.set(&set, link.now, out));
    link.inquiry(made);
    let sent: Vec<_> = link
        .wire
        .iter()
        .filter_map(|(to_responder, m)| match chunk_of(m) {
            Some((kind, chunk))
                if *to_responder
                    && kind == MessageKind::SET_INQUIRY
                    && !chunk.header_data().is_empty() =>
            {
                match header::Data::try_from(chunk.header_data()) {
                    Ok(header::Data::Request(request)) => Some(request),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect();
    let [request] = &sent[..] else {
        panic!("one Set inquiry, got {sent:?}");
    };
    let res_id = request
        .res_id
        .as_ref()
        .expect("the resId is filled")
        .as_str();
    assert_eq!(res_id, "abcd");
    assert!(
        res_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    );
}

/// M2-103 §13: a manufacturer's own role starts with `x-`; only what is received holds another.
///
/// Spec: m2-103/13#4
#[test]
fn a_role_of_ones_own_needs_the_x_prefix() {
    assert!(CustomRole::new("x-preview").is_some());
    for bad in ["preview", "x-", "X-preview"] {
        assert_eq!(CustomRole::new(bad), None, "{bad}");
    }
}
