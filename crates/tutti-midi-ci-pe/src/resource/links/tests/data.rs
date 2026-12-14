//! Tests of the resource link.

use crate::resource::links::Column;
use crate::resource::links::ColumnSource;
use crate::resource::resource_list::EntryError;
use crate::testing::*;

// M2-103 §14.2.1: `canPaginate` and `columns` are List Resource properties.
/// Spec: m2-103/14.2.1#1
#[test]
fn only_a_list_resource_paginates_and_has_columns() {
    let schema = r#"{"title":"Song","type":"object"}"#;
    let entry = || custom_entry("X-Song", schema);
    assert!(matches!(
        entry().can_paginate(true).build(),
        Err(EntryError::NotAList(_))
    ));
    let columns = vec![Column {
        source: ColumnSource::Property(crate::header::PropertyName::new("title").unwrap()),
        title: Some("Title".to_owned()),
    }];
    assert!(matches!(
        entry().columns(columns.clone()).build(),
        Err(EntryError::NotAList(_))
    ));
    let list = || custom_entry("X-SongList", schema);
    assert!(list().can_paginate(true).build().is_ok());
    assert!(list().columns(columns).build().is_ok());
}
