//! Tests of ProgramList.

use crate::resource::Defined;
use crate::resource::program_list::ProgramCategory;
use crate::testing::*;
use crate::*;

// M2-107 §2.2: ProgramList entries have a title, the Bank Select and Program Change
// that recall the Program, its category and its tags.
/// Spec: m2-103/8.6.1#1, m2-107/2.2#4
#[test]
fn program_list_reads_its_entries() {
    let text = r#"[{"title":"Acoustic Grand Piano","bankPC":[121,0,1],"category":["Piano","Keys"],
        "tags":["grand","acoustic"]},{"title":"60s Strings","bankPC":[121,2,49]}]"#;
    let property::Data::ProgramList(list) = round_trips(Defined::ProgramList, text) else {
        panic!("not ProgramList");
    };
    assert_eq!(list.as_slice()[0].category, ["Piano", "Keys"]);
    assert_eq!(list.as_slice()[1].bank_pc.program.get(), 49);
}

// M2-107 §2.2: `bankPC` is required, three integers 0 to 127.
#[test]
fn a_program_has_a_3_item_7_bit_bank_pc() {
    assert_eq!(
        fails(Defined::ProgramList, r#"[{"title":"A"}]"#).fault,
        property::ValueError::Missing
    );
    for bad in [
        "[0,0]",
        "[0,0,0,0]",
        "[0,0,128]",
        "[0,0,-1]",
        r#"["a",0,0]"#,
    ] {
        let text = format!(r#"[{{"title":"A","bankPC":{bad}}}]"#);
        assert!(decode(Defined::ProgramList, &text).is_err(), "{text}");
    }
}

// M2-107 Appendix A: the suggested category, in the table's order, each with its
// note; `Other` has none.
/// Spec: m2-107/2.2#3
#[test]
fn appendix_a_lists_the_suggested_categories() {
    let names = [
        "Piano",
        "Keys",
        "Organ",
        "Guitar",
        "Bass",
        "Drums",
        "Percussion",
        "Vocal",
        "Strings",
        "Brass",
        "Winds",
        "Ensemble",
        "SynBass",
        "SynLead",
        "SynComp",
        "SynPad",
        "MFX",
        "SFX",
        "Other",
    ];
    let listed: Vec<&str> = ProgramCategory::ALL.iter().map(|c| c.as_str()).collect();
    assert_eq!(listed, names);
    for name in names {
        assert_eq!(ProgramCategory::new(name).unwrap().as_str(), name);
    }
    assert_eq!(
        ProgramCategory::Winds.note(),
        Some("woodwinds including sax, clarinet, oboe, flute, duduk, shakuhachi, etc.")
    );
    assert_eq!(
        ProgramCategory::SynPad.note(),
        Some("typically has a slow attack")
    );
    assert_eq!(ProgramCategory::Other.note(), None);
    assert!(
        ProgramCategory::ALL[..18]
            .iter()
            .all(|c| c.note().is_some())
    );
}

// M2-107 §2.2: `category` is not limited to Appendix A; a device may define its own, and
// the entry keeps every string it was given.
/// Spec: m2-107/2.2#3
#[test]
fn a_device_defines_its_own_categories_beside_the_suggested() {
    let text = r#"[{"title":"Acoustic Grand Piano","bankPC":[121,0,1],
        "category":["Piano","Keys","Vintage"],"tags":["grand","acoustic"]}]"#;
    let property::Data::ProgramList(list) = round_trips(Defined::ProgramList, text) else {
        panic!("not ProgramList");
    };
    let entry = &list.as_slice()[0];
    assert_eq!(entry.category, ["Piano", "Keys", "Vintage"]);
    assert_eq!(
        entry.suggested_categories().collect::<Vec<_>>(),
        [ProgramCategory::Piano, ProgramCategory::Keys]
    );
}

// M2-107 §2.3: to select "60s Strings" (Table of §2.2, bankPC [121,2,49]) send Bank
// Select MSB #0 value 121, Bank Select LSB #32 value 2, then Program Change 49.
/// Spec: m2-107/2.3#1
#[test]
fn a_program_is_recalled_by_bank_select_and_program_change() {
    let text = r#"[{"title":"60s Strings","bankPC":[121,2,49],
        "category":["Ensemble","Strings"],"tags":["pad","bright"]}]"#;
    let property::Data::ProgramList(list) = round_trips(Defined::ProgramList, text) else {
        panic!("not ProgramList");
    };
    let u7 = |n| tutti_midi1::U7::new(n).unwrap();
    let control_change = |n, value| tutti_midi1::channel_voice::Message::ControlChange {
        controller: tutti_midi1::control_change::ControllerNumber::new(n).unwrap(),
        value: u7(value),
    };
    assert_eq!(
        list.as_slice()[0].bank_pc.recall(),
        [
            control_change(0, 121),
            control_change(32, 2),
            tutti_midi1::channel_voice::Message::ProgramChange(u7(49))
        ]
    );
}
