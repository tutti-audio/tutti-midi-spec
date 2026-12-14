//! Tests of the resource device_info.

use crate::encoding::Mutual;
use crate::header::MediaType;
use crate::resource::Defined;
use crate::resource::resource_list;
use crate::resource::resource_list::CanSet;
use crate::resource::resource_list::EntryError;
use crate::testing::*;
use crate::*;

// M2-103 §14.1 Table 82: ResourceList entries, the `encodings` of one spelled
// MCoded7, and defaults filled in where an entry names nothing (§14.3).
#[test]
fn resource_list_reads_table_82() {
    let text = r#"[{"resource":"DeviceInfo"},{"resource":"ChannelList","canSubscribe":true},
        {"resource":"ProgramList"},
        {"resource":"X-Buffer","canSet":"full","mediaTypes":["application/octet-stream"],
         "encodings":["MCoded7"],"schema":{"title":"Buffer"}}]"#;
    let property::Data::ResourceList(list) = ok(Defined::ResourceList, text) else {
        panic!("not ResourceList");
    };
    let device = list.entry(&Defined::DeviceInfo).unwrap();
    assert!(device.can_get());
    assert_eq!(device.can_set(), CanSet::None);
    assert!(!device.can_subscribe());
    assert_eq!(device.encodings(), [Mutual::Ascii]);
    assert!(list.entry(&Defined::ChannelList).unwrap().can_subscribe());
    let buffer = list.entry(&custom("X-Buffer")).unwrap();
    assert_eq!(buffer.can_set(), CanSet::Full);
    assert_eq!(buffer.encodings(), [Mutual::Mcoded7]);
    assert_eq!(
        buffer.media_types(),
        [MediaType::new("application/octet-stream").unwrap()]
    );
}

// M2-103 §14: ResourceList has no entry for itself, and each Resource has one entry.
/// Spec: m2-103/9.1#3, m2-103/14#4
#[test]
fn resource_list_does_not_list_itself_or_repeat() {
    assert_eq!(
        resource_list::Entry::standard(Defined::ResourceList).build(),
        Err(EntryError::ListsItself)
    );
    assert!(decode(Defined::ResourceList, r#"[{"resource":"ResourceList"}]"#).is_err());
    let twice = r#"[{"resource":"DeviceInfo"},{"resource":"DeviceInfo"}]"#;
    assert!(decode(Defined::ResourceList, twice).is_err());
}
