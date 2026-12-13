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
