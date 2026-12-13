//! Tests of the store.

use crate::testing::*;
use crate::*;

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
        data::Property::decode(StandardResource::ChannelList, &json(&text)).unwrap()
    };
    let selector = data::Property::decode(
        StandardResource::ChannelList,
        &json(
            r#"[{"title":"Piano","channel":1,"links":[{"resource":"X-OptionList",
            "role":"selectorAction","actionResource":"X-Nowhere","selectedProperty":"v"}]}]"#,
        ),
    )
    .unwrap();
    let mut store = ResourceStore::new();
    store.declare(
        ResourceEntry::standard(StandardResource::ChannelList)
            .build()
            .unwrap(),
    );
    store.declare(
        custom_entry("X-Copy", r#"{"title":"Copy","type":"integer"}"#)
            .build()
            .unwrap(),
    );
    assert_eq!(store.put(None, simple("X-Copy")), Ok(()));
    assert_eq!(
        store.put(None, simple("X-Paste")),
        Err(StoreError::ActionNotDeclared(custom("X-Paste")))
    );
    // The options of a selector are a List Resource on write too (§13.1.2).
    let data::Property::ChannelList(list) = selector.clone() else {
        panic!("not ChannelList");
    };
    let mut entries = list.into_vec();
    entries[0].links[0].resource = custom("X-Options");
    assert_eq!(
        store.put(None, data::Property::ChannelList(EntryList::new(entries))),
        Err(StoreError::OptionsNotAList(custom("X-Options")))
    );
    assert_eq!(
        store.put(None, selector),
        Err(StoreError::ActionNotDeclared(custom("X-Nowhere")))
    );
}

// M2-103 §8.5, §14.2: a Resource that has entries says `requireResId` true in the
// ResourceList, and one that has none says it is not; the store holds each to it.
/// Spec: m2-103/8.5#5
#[test]
fn a_resource_with_entries_says_require_res_id_true_in_the_resource_list() {
    let mut store = ResourceStore::new();
    store.declare(entry_of(StandardResource::ProgramList));
    let edit = custom_entry("X-Edit", r#"{"title":"Edit","type":"object"}"#)
        .require_res_id(true)
        .build()
        .unwrap();
    store.declare(edit);
    store.declare(entry_of(StandardResource::LocalOn));
    let edit_data = || data::Property::decode(custom("X-Edit"), &json(r#"{"a":1}"#)).unwrap();
    assert!(store.put(Some(id("a")), programs(1)).is_ok());
    assert!(store.put(Some(id("a")), edit_data()).is_ok());
    assert_eq!(
        store.put(None, programs(1)),
        Err(StoreError::ResIdDisagrees {
            resource: StandardResource::ProgramList.into(),
            required: true
        })
    );
    assert_eq!(
        store.put(None, edit_data()),
        Err(StoreError::ResIdDisagrees {
            resource: custom("X-Edit"),
            required: true
        })
    );
    assert_eq!(
        store.put(Some(id("a")), data::Property::LocalOn(true)),
        Err(StoreError::ResIdDisagrees {
            resource: StandardResource::LocalOn.into(),
            required: false
        })
    );
    let list = store.resource_list();
    let requires = |resource: kind::Resource| list.entry(&resource).unwrap().require_res_id();
    assert!(requires(StandardResource::ProgramList.into()));
    assert!(requires(custom("X-Edit")));
    assert!(!requires(StandardResource::LocalOn.into()));
    // On the wire a manufacturer's entry says so.
    let written = list.entry(&custom("X-Edit")).unwrap().to_json().encode();
    assert!(
        String::from_utf8(written)
            .unwrap()
            .contains(r#""requireResId":true"#)
    );
}

// M2-103 §8.5: a Resource with entries has one entry for each `resId`: data put under
// a `resId` held already replaces it, and other `resId`s keep theirs.
/// Spec: m2-103/8.5#3
#[test]
fn a_store_keeps_one_entry_for_each_res_id() {
    let mut store = ResourceStore::new();
    store.declare(entry_of(StandardResource::ProgramList));
    let target =
        |name: &str| ResourceTarget::entry(StandardResource::ProgramList, id(name)).unwrap();
    store.put(Some(id("a")), programs(1)).unwrap();
    store.put(Some(id("b")), programs(2)).unwrap();
    store.put(Some(id("a")), programs(3)).unwrap();
    assert_eq!(store.get(&target("a")), Some(&programs(3)));
    assert_eq!(store.get(&target("b")), Some(&programs(2)));
    assert_eq!(store.get(&target("c")), None);
}
