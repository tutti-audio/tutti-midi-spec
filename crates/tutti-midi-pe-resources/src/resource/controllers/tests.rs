//! Tests of the resource controllers.

use crate::testing::*;
use crate::*;
use tutti_ump::ControlValue;
use tutti_ump::ControllerNumber;
use tutti_ump::Field;
use tutti_ump::Nrpn;
use tutti_ump::RegisteredPerNoteController;
use tutti_ump::Rpn;
use tutti_ump::U7;
use tutti_units::OutOfRange;

const ALL_CTRL: &str = r#"[
    {"title":"Volume","ctrlType":"cc","channel":1,"default":4294967295,"paramPath":"/volume",
     "ctrlIndex":[7,39],"ctrlMapId":"volumeDb"},
    {"title":"Filter Cutoff","ctrlType":"nrpn","channel":2,"default":2147483648,
     "paramPath":"/filter/cutoff","ctrlIndex":[0,55],"recognize":"both","ctrlMapId":"freq"},
    {"title":"Hold Pedal","ctrlType":"cc","channel":1,"default":0,"ctrlIndex":[67],
     "typeHint":"momentary"},
    {"title":"LFO AudioBuf type","ctrlType":"cc","channel":2,"default":0,"paramPath":"/lfo/waveType",
     "ctrlIndex":[14],"ctrlMapId":"lfoWaveType","typeHint":"valueSelect"}]"#;

// M2-117 §2.1.2 Table 6: AllCtrlList.
#[test]
fn all_ctrl_list_reads_table_6() {
    let PeData::AllCtrlList(list) = round_trips(StandardResource::AllCtrlList, ALL_CTRL) else {
        panic!("not AllCtrlList");
    };
    let [volume, cutoff, hold, wave] = list.as_slice() else {
        panic!("four entries");
    };
    assert_eq!(volume.ctrl.default, Some(ControlValue::MAX));
    assert_eq!(
        volume.ctrl.controller,
        PeController::ControlChange(CcIndex::Pair {
            msb: ControllerNumber::new(7).unwrap(),
            lsb: ControllerNumber::new(39).unwrap()
        })
    );
    assert_eq!(cutoff.ctrl.recognize, CtrlValueKind::Both);
    assert_eq!(cutoff.ctrl.transmit, CtrlValueKind::Absolute);
    assert_eq!(
        hold.ctrl.control,
        CtrlControl::Free {
            hint: Some(TypeHint::Momentary),
            map: None
        }
    );
    assert_eq!(
        wave.ctrl.control,
        CtrlControl::ValueSelect {
            map: id("lfoWaveType")
        }
    );
    assert_eq!(
        wave.ctrl.param_path.as_ref().unwrap().as_str(),
        "/lfo/waveType"
    );
}

// M2-117 §2.1.1.2: a `valueSelect` control sends the values of a CtrlMapList, so
// `ctrlMapId` shall be set.
/// Spec: m2-117/2.1.1.2#2
#[test]
fn value_select_needs_a_map() {
    let entry = |extra: &str| {
        format!(r#"[{{"title":"T","ctrlType":"cc","channel":1,"ctrlIndex":[1],{extra}}}]"#)
    };
    let error = fails(
        StandardResource::AllCtrlList,
        &entry(r#""typeHint":"valueSelect""#),
    );
    assert_eq!(error.fault, PeDataValueError::Missing);
    assert!(
        decode(
            StandardResource::AllCtrlList,
            &entry(r#""typeHint":"valueSelect","ctrlMapId":"m""#)
        )
        .is_ok()
    );
    assert!(
        decode(
            StandardResource::AllCtrlList,
            &entry(r#""typeHint":"slider""#)
        )
        .is_err()
    );
}

// M2-117 §2.1.1.3: `minMax` and `stepCount` shall not be on the same entry.
/// Spec: m2-117/2.1.1#11, m2-117/2.1.1.3#2
#[test]
fn step_count_and_min_max_exclude_each_other() {
    let entry = |extra: &str| {
        format!(r#"[{{"title":"T","ctrlType":"cc","channel":1,"ctrlIndex":[1],{extra}}}]"#)
    };
    assert!(decode(StandardResource::AllCtrlList, &entry(r#""stepCount":5"#)).is_ok());
    assert!(
        decode(
            StandardResource::AllCtrlList,
            &entry(r#""minMax":[10,200]"#)
        )
        .is_ok()
    );
    assert!(
        decode(
            StandardResource::AllCtrlList,
            &entry(r#""stepCount":5,"minMax":[10,200]"#)
        )
        .is_err()
    );
    assert!(
        decode(
            StandardResource::AllCtrlList,
            &entry(r#""minMax":[200,10]"#)
        )
        .is_err()
    );
    assert!(
        decode(
            StandardResource::AllCtrlList,
            &entry(r#""minMax":[1,4294967296]"#)
        )
        .is_err()
    );
    assert!(decode(StandardResource::AllCtrlList, &entry(r#""stepCount":0"#)).is_err());
}

// M2-117 Table 5: `priority` is 1 to 5, `default` is an unsigned 32-bit value, and
// `numSigBits` is the bits of one.
/// Spec: m2-117/2.1.1#1
#[test]
fn controller_numbers_have_the_ranges_of_table_5() {
    let entry = |extra: &str| {
        format!(r#"[{{"title":"T","ctrlType":"cc","channel":1,"ctrlIndex":[1],{extra}}}]"#)
    };
    assert!(
        decode(
            StandardResource::AllCtrlList,
            &entry(r#""priority":1,"default":4294967295,"numSigBits":32"#)
        )
        .is_ok()
    );
    for bad in [
        r#""priority":0"#,
        r#""priority":6"#,
        r#""default":4294967296"#,
        r#""default":-1"#,
        r#""numSigBits":0"#,
        r#""numSigBits":33"#,
        r#""transmit":"sometimes""#,
    ] {
        assert!(
            decode(StandardResource::AllCtrlList, &entry(bad)).is_err(),
            "{bad}"
        );
    }
}

// M2-117 Table 5: `ctrlIndex` is required except for `chPress`, `pPress`, `pBend`
// and `pnp`, and the indexes of the others are what each needs.
#[test]
fn a_controller_has_the_index_its_type_needs() {
    let entry = |kind: &str, index: &str| {
        format!(r#"[{{"title":"T","ctrlType":"{kind}","channel":1{index}}}]"#)
    };
    for kind in ["chPress", "pPress", "pBend", "pnp"] {
        assert!(
            decode(StandardResource::AllCtrlList, &entry(kind, "")).is_ok(),
            "{kind}"
        );
    }
    for (kind, good, bad) in [
        ("cc", r#","ctrlIndex":[7]"#, ""),
        ("cc", r#","ctrlIndex":[7,39]"#, r#","ctrlIndex":[1,2,3]"#),
        ("rpn", r#","ctrlIndex":[0,2]"#, r#","ctrlIndex":[0]"#),
        ("nrpn", r#","ctrlIndex":[0,55]"#, r#","ctrlIndex":[128,0]"#),
        ("pnrc", r#","ctrlIndex":[74]"#, r#","ctrlIndex":[256]"#),
        ("pnac", r#","ctrlIndex":[200]"#, r#","ctrlIndex":[1,2]"#),
    ] {
        assert!(
            decode(StandardResource::AllCtrlList, &entry(kind, good)).is_ok(),
            "{kind}{good}"
        );
        assert!(
            decode(StandardResource::AllCtrlList, &entry(kind, bad)).is_err(),
            "{kind}{bad}"
        );
    }
    assert!(decode(StandardResource::AllCtrlList, &entry("sysex", "")).is_err());
}

// M2-117 §2.1.3 Table 7: one controller may be listed twice, once for what it
// sends and once for what it recognizes, and in no other case.
/// Spec: m2-117/2.1.1#3, m2-117/2.1.3#1, m2-117/2.1.3#2
#[test]
fn a_controller_is_listed_twice_only_for_transmit_and_recognize() {
    let pair = r#"[{"title":"Vibrato","ctrlType":"cc","channel":1,"default":0,"ctrlIndex":[2],"transmit":"none"},
        {"title":"Modulation Wheel","ctrlType":"cc","channel":1,"default":0,"ctrlIndex":[2],"recognize":"none"}]"#;
    assert!(decode(StandardResource::AllCtrlList, pair).is_ok());
    let twice = r#"[{"title":"A","ctrlType":"cc","channel":1,"ctrlIndex":[2]},
        {"title":"B","ctrlType":"cc","channel":1,"ctrlIndex":[2]}]"#;
    assert!(decode(StandardResource::AllCtrlList, twice).is_err());
    // The fault is the list's, and the repeat names its controller and Channel.
    let error = fails(StandardResource::AllCtrlList, twice);
    assert_eq!(error.place, Place::of("AllCtrlList"));
    assert_eq!(error.place.at_property(), None);
    let PeData::AllCtrlList(pair_list) = round_trips(StandardResource::AllCtrlList, pair) else {
        panic!("not AllCtrlList");
    };
    let first = pair_list.as_slice()[0].clone();
    let repeated = EntryList::try_from(vec![first.clone(), first.clone()]).unwrap_err();
    assert_eq!(
        repeated,
        ControllerListError {
            controller: first.ctrl.controller,
            channel: Some(first.channel),
        }
    );
    assert!(
        repeated
            .to_string()
            .contains("of Channel 1 is listed twice")
    );
    // Two entries that both describe what is sent, or both what is recognized.
    let entry = |extra: &str| {
        format!(r#"{{"title":"T","ctrlType":"cc","channel":1,"ctrlIndex":[2],{extra}}}"#)
    };
    for (a, b) in [
        (r#""transmit":"none""#, r#""transmit":"none""#),
        (r#""recognize":"none""#, r#""recognize":"none""#),
    ] {
        let both = format!("[{},{}]", entry(a), entry(b));
        assert!(
            decode(StandardResource::AllCtrlList, &both).is_err(),
            "{both}"
        );
    }
    // A third entry of the pair's controller is a repeat.
    let third = format!(
        r#"[{},{},{}]"#,
        entry(r#""transmit":"none""#),
        entry(r#""recognize":"none""#),
        entry(r#""transmit":"none""#)
    );
    assert!(
        decode(StandardResource::AllCtrlList, &third).is_err(),
        "{third}"
    );
    // The same controller on another Channel is another entry.
    let other = twice.replace(
        r#""title":"B","ctrlType":"cc","channel":1"#,
        r#""title":"B","ctrlType":"cc","channel":2"#,
    );
    assert!(decode(StandardResource::AllCtrlList, &other).is_ok());
}

// M2-117 §3.1.2 Table 12: ChCtrlList has no `channel`, and `defaultCCMap` is for a
// Control Change only (Table 11).
#[test]
fn ch_ctrl_list_reads_table_12() {
    let text = r#"[{"title":"Volume","ctrlType":"cc","default":4294967295,"paramPath":"/volume",
        "ctrlIndex":[7,39],"ctrlMapId":"volumeDb","defaultCCMap":true},
        {"title":"Aftertouch","ctrlType":"chPress","default":0,"transmit":"none"},
        {"title":"Vibrato","ctrlType":"pnac","default":2147483648,"ctrlIndex":[74]}]"#;
    let PeData::ChCtrlList(list) = round_trips(StandardResource::ChCtrlList, text) else {
        panic!("not ChCtrlList");
    };
    assert!(list.as_slice()[0].default_cc_map());
    assert!(!list.as_slice()[1].default_cc_map());
    assert_eq!(list.as_slice()[1].ctrl().transmit, CtrlValueKind::None);
    let bad = r#"[{"title":"A","ctrlType":"chPress","defaultCCMap":true}]"#;
    assert!(decode(StandardResource::ChCtrlList, bad).is_err());
}

// M2-117 §4.1.1 Table 20: CtrlMapList entries are an unsigned 32-bit value and the
// title of it.
#[test]
fn ctrl_map_list_reads_table_20() {
    let text = r#"[{"value":0,"title":"-infinity dB"},{"value":167772160,"title":"-100dB"},
        {"value":4294967295,"title":"+10dB"}]"#;
    let PeData::CtrlMapList(list) = round_trips(StandardResource::CtrlMapList, text) else {
        panic!("not CtrlMapList");
    };
    assert_eq!(list.as_slice()[2].value, ControlValue::MAX);
    assert!(
        decode(
            StandardResource::CtrlMapList,
            r#"[{"value":4294967296,"title":"x"}]"#
        )
        .is_err()
    );
    assert!(decode(StandardResource::CtrlMapList, r#"[{"value":1}]"#).is_err());
}

/// Spec: m2-117/2.1.1#5
#[test]
fn a_priority_fault_carries_the_range_error() {
    let entry = |extra: &str| {
        format!(r#"[{{"title":"T","ctrlType":"cc","channel":1,"ctrlIndex":[1],{extra}}}]"#)
    };
    let error = fails(StandardResource::AllCtrlList, &entry(r#""priority":9"#));
    assert_eq!(
        error.fault,
        PeDataValueError::NotValid(InvalidValueError::Priority(OutOfRange::<Priority>(9)))
    );
    let error = fails(StandardResource::AllCtrlList, &entry(r#""priority":300"#));
    assert!(matches!(
        error.fault,
        PeDataValueError::NotValid(InvalidValueError::Width {
            value: 300,
            bits: 8,
            ..
        })
    ));
    assert_eq!(
        error.fault.to_string(),
        "not valid: 300 does not fit an unsigned 8-bit value"
    );
    assert_eq!(
        fails(
            StandardResource::AllCtrlList,
            &entry(r#""minMax":[200,10]"#)
        )
        .fault,
        PeDataValueError::NotValid(InvalidValueError::MinAboveMax)
    );
}

// M2-117 Table 5: an RPN or NRPN index is the Bank and the Index, a per-note
// registered controller is one number of M2-104 Appendix A Table 22, and a number the
// table does not define reads as reserved and writes back unchanged.
#[test]
fn a_controller_index_is_the_type_the_lower_crate_holds() {
    let list = r#"[
        {"title":"A","ctrlType":"rpn","channel":1,"ctrlIndex":[0,2]},
        {"title":"B","ctrlType":"nrpn","channel":1,"ctrlIndex":[3,55]},
        {"title":"C","ctrlType":"pnrc","channel":1,"ctrlIndex":[7]},
        {"title":"D","ctrlType":"pnrc","channel":1,"ctrlIndex":[200]},
        {"title":"E","ctrlType":"pnac","channel":1,"ctrlIndex":[74]}]"#;
    let PeData::AllCtrlList(list) = round_trips(StandardResource::AllCtrlList, list) else {
        panic!("not AllCtrlList");
    };
    let controllers: Vec<PeController> = list.into_iter().map(|e| e.ctrl.controller).collect();
    let u7 = |n| U7::new(n).unwrap();
    assert_eq!(controllers[0], PeController::Rpn(Rpn::new(u7(0), u7(2))));
    assert_eq!(controllers[1], PeController::Nrpn(Nrpn::new(u7(3), u7(55))));
    assert_eq!(
        controllers[2],
        PeController::PerNoteRegistered(Field::Value(RegisteredPerNoteController::Volume))
    );
    assert!(matches!(
        controllers[3],
        PeController::PerNoteRegistered(Field::Reserved(raw)) if raw.get() == 200
    ));
    assert_eq!(controllers[4], PeController::PerNoteAssignable(74));
}

/// Spec: m2-117/2.1.1#5
#[test]
fn a_controller_entry_fault_names_the_index_and_the_path_that_failed() {
    let entry = |extra: &str| format!(r#"[{{"title":"T","channel":1,{extra}}}]"#);
    let fault = |extra: &str| fails(StandardResource::AllCtrlList, &entry(extra)).fault;
    // `rpn` takes a bank and an index: one integer is the wrong shape.
    assert_eq!(
        fault(r#""ctrlType":"rpn","ctrlIndex":[0]"#),
        PeDataValueError::NotValid(InvalidValueError::ControllerIndex(
            ControllerIndexError::Shape {
                kind: CtrlKind::Rpn,
                integers: 1
            }
        ))
    );
    assert_eq!(
        ControllerIndexError::Shape {
            kind: CtrlKind::Rpn,
            integers: 1
        }
        .to_string(),
        "a `rpn` controller takes no ctrlIndex of length 1"
    );
    assert_eq!(
        fault(r#""ctrlType":"cc""#),
        PeDataValueError::NotValid(InvalidValueError::ControllerIndex(
            ControllerIndexError::Missing {
                kind: CtrlKind::ControlChange
            }
        ))
    );
    assert_eq!(
        ControllerIndexError::Missing {
            kind: CtrlKind::ControlChange
        }
        .to_string(),
        "a `cc` controller needs a ctrlIndex"
    );
    assert_eq!(
        fault(r#""ctrlType":"nrpn","ctrlIndex":[128,0]"#),
        PeDataValueError::NotValid(InvalidValueError::ControllerIndex(
            ControllerIndexError::NotSevenBit(128)
        ))
    );
    assert_eq!(
        fault(r#""ctrlType":"pnrc","ctrlIndex":[256]"#),
        PeDataValueError::NotValid(InvalidValueError::ControllerIndex(
            ControllerIndexError::NotAByte(256)
        ))
    );
    let path = |text: &str| fault(&format!(r#""ctrlType":"pBend","paramPath":"{text}""#));
    assert_eq!(
        path("no-slash"),
        PeDataValueError::NotValid(InvalidValueError::ParamPath(ParamPathError::NotJsonPointer))
    );
    assert_eq!(
        path(&format!("/{}", "a".repeat(256))),
        PeDataValueError::NotValid(InvalidValueError::ParamPath(ParamPathError::TooLong {
            len: 257
        }))
    );
    assert_eq!(
        ParamPathError::TooLong { len: 257 }.to_string(),
        "the path is 257 bytes, and at most 256 fit"
    );
}
