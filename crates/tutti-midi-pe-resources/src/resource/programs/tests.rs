//! Tests of the resource programs.

use crate::testing::*;
use crate::*;

// M2-107 §2.2: ProgramList entries have a title, the Bank Select and Program Change
// that recall the Program, its categories and its tags.
/// Spec: m2-103/8.6.1#1
#[test]
fn program_list_reads_its_entries() {
    let text = r#"[{"title":"Acoustic Grand Piano","bankPC":[121,0,1],"category":["Piano","Keys"],
        "tags":["grand","acoustic"]},{"title":"60s Strings","bankPC":[121,2,49]}]"#;
    let PeData::ProgramList(list) = round_trips(StandardResource::ProgramList, text) else {
        panic!("not ProgramList");
    };
    assert_eq!(list.as_slice()[0].categories, ["Piano", "Keys"]);
    assert_eq!(list.as_slice()[1].bank_program.program.get(), 49);
}

// M2-107 §2.2: `bankPC` is required, three integers 0 to 127.
#[test]
fn a_program_has_a_3_item_7_bit_bank_pc() {
    assert_eq!(
        fails(StandardResource::ProgramList, r#"[{"title":"A"}]"#).fault,
        PeDataValueError::Missing
    );
    for bad in [
        "[0,0]",
        "[0,0,0,0]",
        "[0,0,128]",
        "[0,0,-1]",
        r#"["a",0,0]"#,
    ] {
        let text = format!(r#"[{{"title":"A","bankPC":{bad}}}]"#);
        assert!(
            decode(StandardResource::ProgramList, &text).is_err(),
            "{text}"
        );
    }
}

// M2-106 §2.2: ModeList entries have a `modeId` of at most 36 characters, a
// title, and a description.
#[test]
fn mode_list_reads_its_entries() {
    let text = r#"[{"modeId":"singleChannelMode","title":"Single MIDI Channel Mode",
        "description":"This describes a single Program that plays one source."},
        {"modeId":"multiChannelMode","title":"Multiple MIDI Channel Mode"}]"#;
    let PeData::ModeList(list) = round_trips(StandardResource::ModeList, text) else {
        panic!("not ModeList");
    };
    assert_eq!(list.as_slice()[0].mode_id.as_str(), "singleChannelMode");
    assert!(list.as_slice()[1].description.is_none());
    let long = format!(r#"[{{"modeId":"{}","title":"T"}}]"#, "m".repeat(37));
    assert!(decode(StandardResource::ModeList, &long).is_err());
}

// M2-106 §3.2: CurrentMode is the `modeId` as a string.
#[test]
fn current_mode_is_a_mode_id_string() {
    let PeData::CurrentMode(mode) =
        round_trips(StandardResource::CurrentMode, r#""multiChannelMode""#)
    else {
        panic!("not CurrentMode");
    };
    assert_eq!(mode.as_str(), "multiChannelMode");
    assert!(decode(StandardResource::CurrentMode, "3").is_err());
    assert!(decode(StandardResource::CurrentMode, r#""""#).is_err());
}

// M2-103 §14.4, §14: an entry a peer sent is read as it is, where a device building one
// is refused.
#[test]
fn a_received_entry_is_taken_where_a_built_one_is_refused() {
    let from_json = |text: &str| ResourceEntry::from_json(&json(text));
    assert!(from_json(r#"{"resource":"X-NoSchema"}"#).is_ok());
    // A schema is the sender's to complete, and a standard Resource's entry in
    // M2-107's example carries one.
    assert!(from_json(r#"{"resource":"X-A","schema":{"title":"A"}}"#).is_ok());
    assert!(
        from_json(r#"{"resource":"ProgramList","schema":{"type":"array","title":"Program List"}}"#)
            .is_ok()
    );
    assert!(matches!(
        custom_entry("X-A", r#"{"title":"A"}"#).build(),
        Err(EntryError::SchemaIncomplete(_))
    ));
    assert!(from_json(r#"{"resource":"ResourceList"}"#).is_ok());
    assert_eq!(
        ResourceEntry::standard(StandardResource::ResourceList).build(),
        Err(EntryError::ListsItself)
    );
    // The list that holds it refuses it.
    assert!(
        decode(
            StandardResource::ResourceList,
            r#"[{"resource":"ResourceList"}]"#
        )
        .is_err()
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
    let edit_data = || PeData::decode(custom("X-Edit"), &json(r#"{"a":1}"#)).unwrap();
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
        store.put(Some(id("a")), PeData::LocalOn(true)),
        Err(StoreError::ResIdDisagrees {
            resource: StandardResource::LocalOn.into(),
            required: false
        })
    );
    let list = store.resource_list();
    let requires = |resource: PeResource| list.entry(&resource).unwrap().require_res_id();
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
