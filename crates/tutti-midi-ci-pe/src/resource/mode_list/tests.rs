//! Tests of ModeList and CurrentMode.

use crate::resource::Defined;
use crate::testing::*;
use crate::*;

// M2-106 §2.2: ModeList entries have a `modeId` of at most 36 characters, a
// title, and a description.
#[test]
fn mode_list_reads_its_entries() {
    let text = r#"[{"modeId":"singleChannelMode","title":"Single MIDI Channel Mode",
        "description":"This describes a single Program that plays one source."},
        {"modeId":"multiChannelMode","title":"Multiple MIDI Channel Mode"}]"#;
    let property::Data::ModeList(list) = round_trips(Defined::ModeList, text) else {
        panic!("not ModeList");
    };
    assert_eq!(list.as_slice()[0].mode_id.as_str(), "singleChannelMode");
    assert!(list.as_slice()[1].description.is_none());
    let long = format!(r#"[{{"modeId":"{}","title":"T"}}]"#, "m".repeat(37));
    assert!(decode(Defined::ModeList, &long).is_err());
}

// M2-106 §3.2: CurrentMode is the `modeId` as a string.
#[test]
fn current_mode_is_a_mode_id_string() {
    let property::Data::CurrentMode(mode) =
        round_trips(Defined::CurrentMode, r#""multiChannelMode""#)
    else {
        panic!("not CurrentMode");
    };
    assert_eq!(mode.as_str(), "multiChannelMode");
    assert!(decode(Defined::CurrentMode, "3").is_err());
    assert!(decode(Defined::CurrentMode, r#""""#).is_err());
}
