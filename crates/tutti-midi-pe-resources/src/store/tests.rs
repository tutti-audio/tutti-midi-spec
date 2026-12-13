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
        PeData::decode(StandardResource::ChannelList, &json(&text)).unwrap()
    };
    let selector = PeData::decode(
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
    let PeData::ChannelList(list) = selector.clone() else {
        panic!("not ChannelList");
    };
    let mut entries = list.into_vec();
    entries[0].links[0].resource = custom("X-Options");
    assert_eq!(
        store.put(None, PeData::ChannelList(EntryList::new(entries))),
        Err(StoreError::OptionsNotAList(custom("X-Options")))
    );
    assert_eq!(
        store.put(None, selector),
        Err(StoreError::ActionNotDeclared(custom("X-Nowhere")))
    );
}
