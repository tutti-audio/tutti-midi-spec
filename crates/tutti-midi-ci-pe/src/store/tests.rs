//! Tests of the store.

use crate::resource::Defined;
use crate::resource::list::EntryList;
use crate::resource::mode_list;
use crate::resource::resource_list;
use crate::store::Error;
use crate::testing::*;
use crate::*;
use tutti_midi_testing::collected;

// M2-103 §13.1.1: an action Resource is listed in the ResourceList, so a store takes no
// data whose action Link names a Resource it has not declared.
/// Spec: m2-103/13.1.1#4
#[test]
fn a_store_refuses_a_link_to_an_undeclared_action_resource() {
    let simple = |resource: &str| {
        let text = format!(
            r#"[{{"title":"Piano","channel":1,"links":[
            {{"resource":"{resource}","propData":1,"role":"simpleAction"}}]}}]"#
        );
        property::Data::decode(Defined::ChannelList, &json(&text)).unwrap()
    };
    let selector = property::Data::decode(
        Defined::ChannelList,
        &json(
            r#"[{"title":"Piano","channel":1,"links":[{"resource":"X-OptionList",
            "role":"selectorAction","actionResource":"X-Nowhere","selectedProperty":"v"}]}]"#,
        ),
    )
    .unwrap();
    let mut store = crate::testing::empty_store();
    store
        .declare(
            resource_list::Entry::standard(Defined::ChannelList)
                .build()
                .unwrap(),
        )
        .unwrap();
    store
        .declare(
            custom_entry("X-Copy", r#"{"title":"Copy","type":"integer"}"#)
                .can_set(resource_list::CanSet::Full)
                .build()
                .unwrap(),
        )
        .unwrap();
    assert_eq!(store.put(None, simple("X-Copy")), Ok(()));
    assert_eq!(
        store.put(None, simple("X-Paste")),
        Err(Error::ActionNotDeclared(custom("X-Paste")))
    );
    // The options of a selector are a List Resource on write too (§13.1.2).
    let property::Data::ChannelList(list) = selector.clone() else {
        panic!("not ChannelList");
    };
    let mut entries = list.into_vec();
    entries[0].links[0].resource = custom("X-Options");
    assert_eq!(
        store.put(None, property::Data::ChannelList(EntryList::new(entries))),
        Err(Error::OptionsNotAList(custom("X-Options")))
    );
    assert_eq!(
        store.put(None, selector),
        Err(Error::ActionNotDeclared(custom("X-Nowhere")))
    );
}

// M2-103 §8.5, §14.2: a Resource that has entries says `requireResId` true in the
// ResourceList, and one that has none says it is not; the store holds each to it.
/// Spec: m2-103/8.5#5, m2-103/8.5#1
#[test]
fn a_resource_with_entries_says_require_res_id_true_in_the_resource_list() {
    let mut store = crate::testing::empty_store();
    store.declare(entry_of(Defined::ProgramList)).unwrap();
    let edit = custom_entry("X-Edit", r#"{"title":"Edit","type":"object"}"#)
        .require_res_id(true)
        .build()
        .unwrap();
    store.declare(edit).unwrap();
    store.declare(entry_of(Defined::LocalOn)).unwrap();
    let edit_data = || property::Data::decode(custom("X-Edit"), &json(r#"{"a":1}"#)).unwrap();
    assert!(store.put(Some(resource_id("a")), programs(1)).is_ok());
    assert!(store.put(Some(resource_id("a")), edit_data()).is_ok());
    assert_eq!(
        store.put(None, programs(1)),
        Err(Error::ResIdDisagrees {
            resource: Defined::ProgramList.into(),
            required: true
        })
    );
    assert_eq!(
        store.put(None, edit_data()),
        Err(Error::ResIdDisagrees {
            resource: custom("X-Edit"),
            required: true
        })
    );
    assert_eq!(
        store.put(Some(resource_id("a")), property::Data::LocalOn(true)),
        Err(Error::ResIdDisagrees {
            resource: Defined::LocalOn.into(),
            required: false
        })
    );
    let list = store.resource_list();
    let requires = |resource: resource::Resource| list.entry(&resource).unwrap().require_res_id();
    assert!(requires(Defined::ProgramList.into()));
    assert!(requires(custom("X-Edit")));
    assert!(!requires(Defined::LocalOn.into()));
    // On the wire a manufacturer's entry says so.
    let written = list.entry(&custom("X-Edit")).unwrap().to_json().encode();
    assert!(
        String::from_utf8(written)
            .unwrap()
            .contains(r#""requireResId":true"#)
    );
}

// M2-103 §8.5: a Resource with entries has one entry for each `resId`: data put under
// a `resId` kept already replaces it, and other `resId`s keep theirs.
/// Spec: m2-103/8.5#3, m2-103/8.5#2
#[test]
fn a_store_keeps_one_entry_for_each_res_id() {
    let mut store = crate::testing::empty_store();
    store.declare(entry_of(Defined::ProgramList)).unwrap();
    let target =
        |name: &str| inquiry::Target::entry(Defined::ProgramList, resource_id(name)).unwrap();
    store.put(Some(resource_id("a")), programs(1)).unwrap();
    store.put(Some(resource_id("b")), programs(2)).unwrap();
    store.put(Some(resource_id("a")), programs(3)).unwrap();
    assert_eq!(store.get(&target("a")), Some(&programs(3)));
    assert_eq!(store.get(&target("b")), Some(&programs(2)));
    assert_eq!(store.get(&target("c")), None);
}

fn mode(id: &str) -> mode_list::Entry {
    mode_list::Entry::new(mode_id(id), text(id))
}

fn mode_id(id: &str) -> mode_list::ModeId {
    mode_list::ModeId::try_from(id).unwrap()
}

/// M2-105 §2, §3: every Property Exchange device has DeviceInfo, with the ids of its Discovery.
///
/// Spec: m2-105/2#1, m2-105/3.2#3
#[test]
fn a_new_store_has_device_info_with_the_ids_it_was_given() {
    let info = device_info();
    let mut store = Store::new(info.clone());
    let target = inquiry::Target::try_from(Defined::DeviceInfo).unwrap();
    assert_eq!(
        store.get(&target),
        Some(&property::Data::DeviceInfo(info.clone()))
    );
    assert_eq!(store.resource_list().as_slice().len(), 1);
    let mut other = info.clone();
    other.identity.family_code = tutti_midi1::U14::MAX;
    assert_eq!(
        store.put(None, property::Data::DeviceInfo(other)),
        Err(Error::IdentityDisagrees)
    );
    assert_eq!(store.put(None, property::Data::DeviceInfo(info)), Ok(()));
}

/// M2-105 §5: a manufacturer's schema that points at a JSONSchema needs that Resource.
///
/// Spec: m2-105/2#3
#[test]
fn a_schema_reference_needs_the_json_schema_resource() {
    let entry = || {
        custom_entry(
            "X-Panel",
            r#"{"title":"Panel","type":"object","allOf":[{"$ref":"midi+jsonschema://panel"}]}"#,
        )
        .build()
        .unwrap()
    };
    let mut store = crate::testing::empty_store();
    assert_eq!(
        store.declare(entry()),
        Err(Error::SchemaResourceNotDeclared(custom("X-Panel")))
    );
    store
        .declare(
            resource_list::Entry::standard(Defined::JsonSchema)
                .build()
                .unwrap(),
        )
        .unwrap();
    assert_eq!(store.declare(entry()), Ok(()));
}

/// M2-106 §2.1, §3.1: ModeList and CurrentMode come together, for two Modes or more.
///
/// Spec: m2-106/2.1#2, m2-106/2.1#3, m2-106/3.1#2
#[test]
fn modes_are_declared_together_and_only_two_or_more() {
    let mut store = crate::testing::empty_store();
    for defined in [Defined::ModeList, Defined::CurrentMode] {
        let entry = resource_list::Entry::standard(defined).build().unwrap();
        assert_eq!(
            store.declare(entry),
            Err(Error::ModesNotDeclared(defined.into()))
        );
    }
    for few in [vec![], vec![mode("a")], vec![mode("a"), mode("a")]] {
        assert_eq!(
            store.declare_modes(few, mode_id("a")),
            Err(Error::TooFewModes)
        );
    }
    assert_eq!(
        store.declare_modes(vec![mode("a"), mode("b")], mode_id("c")),
        Err(Error::UnknownMode(mode_id("c")))
    );
    assert!(store.entry(&Defined::ModeList).is_none());
    store
        .declare_modes(vec![mode("a"), mode("b")], mode_id("b"))
        .unwrap();
    assert!(store.entry(&Defined::ModeList).is_some());
    assert!(store.entry(&Defined::CurrentMode).is_some());
    // Later writes keep both rules.
    assert_eq!(
        store.put(None, property::Data::ModeList(vec![mode("b")].into())),
        Err(Error::TooFewModes)
    );
    assert_eq!(
        store.put(
            None,
            property::Data::ModeList(vec![mode("a"), mode("c")].into())
        ),
        Err(Error::UnknownMode(mode_id("b")))
    );
    assert_eq!(
        store.put(None, property::Data::CurrentMode(mode_id("c"))),
        Err(Error::UnknownMode(mode_id("c")))
    );
    assert_eq!(
        store.put(None, property::Data::CurrentMode(mode_id("a"))),
        Ok(())
    );
}

fn action(role: &str, resource: &str, rest: &str) -> property::Data {
    let text = format!(
        r#"[{{"title":"T","channel":1,"links":[{{"resource":"{resource}","role":"{role}",{rest}}}]}}]"#
    );
    property::Data::decode(Defined::ChannelList, &json(&text)).unwrap()
}

/// M2-103 §13.1, §13.1.2: no role is declared that the Responder cannot act on, and a selector
/// sends its choice to one value.
///
/// Spec: m2-103/13.1#4, m2-103/13.1.2#3
#[test]
fn an_action_link_needs_a_settable_target_and_a_selector_a_simple_one() {
    let mut store = crate::testing::empty_store();
    let channel_list = resource_list::Entry::standard(Defined::ChannelList)
        .build()
        .unwrap();
    store.declare(channel_list).unwrap();
    let entry = |name: &str, kind: &str, can_set| {
        custom_entry(name, &format!(r#"{{"title":"T","type":"{kind}"}}"#))
            .can_set(can_set)
            .build()
            .unwrap()
    };
    use resource_list::CanSet;
    for added in [
        entry("X-Fixed", "string", CanSet::None),
        entry("X-Value", "string", CanSet::Full),
        entry("X-Object", "object", CanSet::Full),
    ] {
        store.declare(added).unwrap();
    }
    let simple = |to| action("simpleAction", to, r#""propData":1"#);
    let selector = |to| {
        action(
            "selectorAction",
            "X-List",
            &format!(r#""actionResource":"{to}","selectedProperty":"v""#),
        )
    };
    let fixed = Err(Error::ActionNotSettable(custom("X-Fixed")));
    assert_eq!(store.put(None, simple("X-Fixed")), fixed);
    assert_eq!(store.put(None, selector("X-Fixed")), fixed);
    assert_eq!(store.put(None, simple("X-Object")), Ok(()));
    assert_eq!(
        store.put(None, selector("X-Object")),
        Err(Error::ActionNotSimple(custom("X-Object")))
    );
    assert_eq!(store.put(None, selector("X-Value")), Ok(()));
}

// M2-106 §2.2, §3.2: a Get of ModeList is answered with an array of objects.
/// Spec: m2-106/2.2#2
#[test]
fn a_get_of_mode_list_is_an_array_of_objects() {
    let mut store = crate::testing::empty_store();
    store
        .declare_modes(vec![mode("a"), mode("b")], mode_id("b"))
        .unwrap();
    let mut link = Link::new(store, 4096);
    let actions = collected(|out| link.init.get(&get(Defined::ModeList), link.now, out));
    let call = link.inquiry(actions);
    let data = link.got(call).unwrap();
    let header::Json::Array(modes) = data.to_json().unwrap() else {
        panic!("not an array");
    };
    assert_eq!(modes.len(), 2);
    assert!(modes.iter().all(|m| matches!(m, header::Json::Object(_))));
}
