//! Tests of the resource controllers.

use crate::property::InvalidValueError;
use crate::property::Path;
use crate::resource::Defined;
use crate::resource::channels;
use crate::resource::controllers::ActiveControllerMessage;
use crate::resource::controllers::AllCtrlEntry;
use crate::resource::controllers::CcIndex;
use crate::resource::controllers::ChCtrlEntry;
use crate::resource::controllers::Control;
use crate::resource::controllers::ControlError;
use crate::resource::controllers::Controller;
use crate::resource::controllers::ControllerIndexError;
use crate::resource::controllers::ControllerListError;
use crate::resource::controllers::CtrlMapEntry;
use crate::resource::controllers::CtrlRange;
use crate::resource::controllers::CtrlType;
use crate::resource::controllers::CtrlValueKind;
use crate::resource::controllers::ParamPathError;
use crate::resource::controllers::Priority;
use crate::resource::controllers::StepCount;
use crate::resource::controllers::TypeHint;
use crate::resource::list::EntryList;
use crate::testing::*;
use crate::*;
use tutti_midi1::U7;
use tutti_midi1::control_change::ControllerNumber;
use tutti_midi1::parameter_number::Nrpn;
use tutti_midi1::parameter_number::Rpn;
use tutti_ump::midi2;
use tutti_ump::midi2::ControlValue;
use tutti_ump::midi2::RegisteredPerNoteController;
use tutti_ump::reserved::MaybeReserved;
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
    let property::Data::AllCtrlList(list) = round_trips(Defined::AllCtrlList, ALL_CTRL) else {
        panic!("not AllCtrlList");
    };
    let [volume, cutoff, hold, wave] = list.as_slice() else {
        panic!("four entries");
    };
    assert_eq!(volume.ctrl.default, Some(ControlValue::MAX));
    assert_eq!(
        volume.ctrl.controller,
        Controller::ControlChange(CcIndex::Pair {
            msb: ControllerNumber::new(7).unwrap(),
            lsb: ControllerNumber::new(39).unwrap()
        })
    );
    assert_eq!(cutoff.ctrl.recognize, CtrlValueKind::Both);
    assert_eq!(cutoff.ctrl.transmit, CtrlValueKind::Absolute);
    assert_eq!(hold.ctrl.type_hint, Some(TypeHint::Momentary));
    assert_eq!(hold.ctrl.ctrl_map_id, None);
    assert_eq!(wave.ctrl.type_hint, Some(TypeHint::ValueSelect));
    assert_eq!(wave.ctrl.ctrl_map_id, Some(resource_id("lfoWaveType")));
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
    let error = fails(Defined::AllCtrlList, &entry(r#""typeHint":"valueSelect""#));
    assert_eq!(error.fault, property::ValueError::Missing);
    assert!(
        decode(
            Defined::AllCtrlList,
            &entry(r#""typeHint":"valueSelect","ctrlMapId":"m""#)
        )
        .is_ok()
    );
    assert!(decode(Defined::AllCtrlList, &entry(r#""typeHint":"slider""#)).is_err());
}

// M2-117 §2.1.1.3: `minMax` and `stepCount` shall not be on the same entry.
/// Spec: m2-117/2.1.1#11, m2-117/2.1.1.3#2
#[test]
fn step_count_and_min_max_exclude_each_other() {
    let entry = |extra: &str| {
        format!(r#"[{{"title":"T","ctrlType":"cc","channel":1,"ctrlIndex":[1],{extra}}}]"#)
    };
    assert!(decode(Defined::AllCtrlList, &entry(r#""stepCount":5"#)).is_ok());
    assert!(decode(Defined::AllCtrlList, &entry(r#""minMax":[10,200]"#)).is_ok());
    assert!(
        decode(
            Defined::AllCtrlList,
            &entry(r#""stepCount":5,"minMax":[10,200]"#)
        )
        .is_err()
    );
    assert!(decode(Defined::AllCtrlList, &entry(r#""minMax":[200,10]"#)).is_err());
    assert!(decode(Defined::AllCtrlList, &entry(r#""minMax":[1,4294967296]"#)).is_err());
    assert!(decode(Defined::AllCtrlList, &entry(r#""stepCount":0"#)).is_err());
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
            Defined::AllCtrlList,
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
        assert!(decode(Defined::AllCtrlList, &entry(bad)).is_err(), "{bad}");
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
            decode(Defined::AllCtrlList, &entry(kind, "")).is_ok(),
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
            decode(Defined::AllCtrlList, &entry(kind, good)).is_ok(),
            "{kind}{good}"
        );
        assert!(
            decode(Defined::AllCtrlList, &entry(kind, bad)).is_err(),
            "{kind}{bad}"
        );
    }
    assert!(decode(Defined::AllCtrlList, &entry("sysex", "")).is_err());
}

// M2-117 §2.1.3 Table 7: one controller may be listed twice, once for what it
// sends and once for what it recognizes, and in no other case.
/// Spec: m2-117/2.1.1#3, m2-117/2.1.3#1, m2-117/2.1.3#2, m2-117/3.1.1#3
#[test]
fn a_controller_is_listed_twice_only_for_transmit_and_recognize() {
    let pair = r#"[{"title":"Vibrato","ctrlType":"cc","channel":1,"default":0,"ctrlIndex":[2],"transmit":"none"},
        {"title":"Modulation Wheel","ctrlType":"cc","channel":1,"default":0,"ctrlIndex":[2],"recognize":"none"}]"#;
    assert!(decode(Defined::AllCtrlList, pair).is_ok());
    let twice = r#"[{"title":"A","ctrlType":"cc","channel":1,"ctrlIndex":[2]},
        {"title":"B","ctrlType":"cc","channel":1,"ctrlIndex":[2]}]"#;
    assert!(decode(Defined::AllCtrlList, twice).is_err());
    // The fault is the list's, and the repeat names its controller and Channel.
    let error = fails(Defined::AllCtrlList, twice);
    assert_eq!(error.place, Path::new("AllCtrlList"));
    assert_eq!(error.place.at_property(), None);
    let property::Data::AllCtrlList(pair_list) = round_trips(Defined::AllCtrlList, pair) else {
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
        assert!(decode(Defined::AllCtrlList, &both).is_err(), "{both}");
    }
    // A third entry of the pair's controller is a repeat.
    let third = format!(
        r#"[{},{},{}]"#,
        entry(r#""transmit":"none""#),
        entry(r#""recognize":"none""#),
        entry(r#""transmit":"none""#)
    );
    assert!(decode(Defined::AllCtrlList, &third).is_err(), "{third}");
    // The same controller on another Channel is another entry.
    let other = twice.replace(
        r#""title":"B","ctrlType":"cc","channel":1"#,
        r#""title":"B","ctrlType":"cc","channel":2"#,
    );
    assert!(decode(Defined::AllCtrlList, &other).is_ok());
}

// M2-117 §3.1.2 Table 12: ChCtrlList has no `channel`, and `defaultCCMap` is for a
// Control Change only (Table 11).
#[test]
fn ch_ctrl_list_reads_table_12() {
    let text = r#"[{"title":"Volume","ctrlType":"cc","default":4294967295,"paramPath":"/volume",
        "ctrlIndex":[7,39],"ctrlMapId":"volumeDb","defaultCCMap":true},
        {"title":"Aftertouch","ctrlType":"chPress","default":0,"transmit":"none"},
        {"title":"Vibrato","ctrlType":"pnac","default":2147483648,"ctrlIndex":[74]}]"#;
    let property::Data::ChCtrlList(list) = round_trips(Defined::ChCtrlList, text) else {
        panic!("not ChCtrlList");
    };
    assert!(list.as_slice()[0].default_cc_map());
    assert!(!list.as_slice()[1].default_cc_map());
    assert_eq!(list.as_slice()[1].ctrl().transmit, CtrlValueKind::None);
    let bad = r#"[{"title":"A","ctrlType":"chPress","defaultCCMap":true}]"#;
    assert!(decode(Defined::ChCtrlList, bad).is_err());
    let twice = r#"[{"title":"A","ctrlType":"chPress"},{"title":"B","ctrlType":"chPress"}]"#;
    assert!(decode(Defined::ChCtrlList, twice).is_err());
}

/// Spec: m2-117/4#1, m2-117/4#2
// M2-117 §4.1.1 Table 20: CtrlMapList entries are an unsigned 32-bit value and the
// title of it.
#[test]
fn ctrl_map_list_reads_table_20() {
    let text = r#"[{"value":0,"title":"-infinity dB"},{"value":167772160,"title":"-100dB"},
        {"value":4294967295,"title":"+10dB"}]"#;
    let property::Data::CtrlMapList(list) = round_trips(Defined::CtrlMapList, text) else {
        panic!("not CtrlMapList");
    };
    assert_eq!(list.as_slice()[2].value, ControlValue::MAX);
    assert!(
        decode(
            Defined::CtrlMapList,
            r#"[{"value":4294967296,"title":"x"}]"#
        )
        .is_err()
    );
    assert!(decode(Defined::CtrlMapList, r#"[{"value":1}]"#).is_err());
}

#[test]
fn a_priority_fault_carries_the_range_error() {
    let entry = |extra: &str| {
        format!(r#"[{{"title":"T","ctrlType":"cc","channel":1,"ctrlIndex":[1],{extra}}}]"#)
    };
    let error = fails(Defined::AllCtrlList, &entry(r#""priority":9"#));
    assert_eq!(
        error.fault,
        property::ValueError::NotValid(InvalidValueError::Priority(OutOfRange::<Priority>(9)))
    );
    let error = fails(Defined::AllCtrlList, &entry(r#""priority":300"#));
    assert!(matches!(
        error.fault,
        property::ValueError::NotValid(InvalidValueError::Width {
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
        fails(Defined::AllCtrlList, &entry(r#""minMax":[200,10]"#)).fault,
        property::ValueError::NotValid(InvalidValueError::MinAboveMax)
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
    let property::Data::AllCtrlList(list) = round_trips(Defined::AllCtrlList, list) else {
        panic!("not AllCtrlList");
    };
    let controllers: Vec<Controller> = list.into_iter().map(|e| e.ctrl.controller).collect();
    let u7 = |n| U7::new(n).unwrap();
    assert_eq!(controllers[0], Controller::Rpn(Rpn::new(u7(0), u7(2))));
    assert_eq!(controllers[1], Controller::Nrpn(Nrpn::new(u7(3), u7(55))));
    assert_eq!(
        controllers[2],
        Controller::PerNoteRegistered(MaybeReserved::Value(RegisteredPerNoteController::Volume))
    );
    assert!(matches!(
        controllers[3],
        Controller::PerNoteRegistered(MaybeReserved::Reserved(raw)) if raw.get() == 200
    ));
    assert_eq!(controllers[4], Controller::PerNoteAssignable(74));
}

#[test]
fn a_controller_entry_fault_names_the_index_and_the_path_that_failed() {
    let entry = |extra: &str| format!(r#"[{{"title":"T","channel":1,{extra}}}]"#);
    let fault = |extra: &str| fails(Defined::AllCtrlList, &entry(extra)).fault;
    // `rpn` takes a bank and an index: one integer is the wrong shape.
    assert_eq!(
        fault(r#""ctrlType":"rpn","ctrlIndex":[0]"#),
        property::ValueError::NotValid(InvalidValueError::ControllerIndex(
            ControllerIndexError::Shape {
                kind: CtrlType::Rpn,
                integers: 1
            }
        ))
    );
    assert_eq!(
        ControllerIndexError::Shape {
            kind: CtrlType::Rpn,
            integers: 1
        }
        .to_string(),
        "a `rpn` controller takes no ctrlIndex of length 1"
    );
    assert_eq!(
        fault(r#""ctrlType":"cc""#),
        property::ValueError::NotValid(InvalidValueError::ControllerIndex(
            ControllerIndexError::Missing {
                kind: CtrlType::ControlChange
            }
        ))
    );
    assert_eq!(
        ControllerIndexError::Missing {
            kind: CtrlType::ControlChange
        }
        .to_string(),
        "a `cc` controller needs a ctrlIndex"
    );
    assert_eq!(
        fault(r#""ctrlType":"nrpn","ctrlIndex":[128,0]"#),
        property::ValueError::NotValid(InvalidValueError::ControllerIndex(
            ControllerIndexError::NotSevenBit(128)
        ))
    );
    assert_eq!(
        fault(r#""ctrlType":"pnrc","ctrlIndex":[256]"#),
        property::ValueError::NotValid(InvalidValueError::ControllerIndex(
            ControllerIndexError::NotAByte(256)
        ))
    );
    let path = |text: &str| fault(&format!(r#""ctrlType":"pBend","paramPath":"{text}""#));
    assert_eq!(
        path("no-slash"),
        property::ValueError::NotValid(InvalidValueError::ParamPath(
            ParamPathError::NotJsonPointer
        ))
    );
    assert_eq!(
        path(&format!("/{}", "a".repeat(256))),
        property::ValueError::NotValid(InvalidValueError::ParamPath(ParamPathError::TooLong {
            len: 257
        }))
    );
    assert_eq!(
        ParamPathError::TooLong { len: 257 }.to_string(),
        "the path is 257 bytes, and at most 256 fit"
    );
}

fn midi2(group: u8, channel: u8, voice: midi2::ChannelVoice) -> tutti_ump::Message {
    tutti_ump::Message::Midi2ChannelVoice(
        tutti_ump::Address {
            group: tutti_ump::Group::new(group).unwrap(),
            channel: tutti_midi1::MidiChannel::new(channel).unwrap(),
        },
        voice,
    )
}

fn full_control_change(number: u8) -> midi2::ChannelVoice {
    midi2::ChannelVoice::control_change(ControllerNumber::new(number).unwrap(), ControlValue::MAX)
}

fn titles<'a>(entries: impl Iterator<Item = &'a AllCtrlEntry>) -> Vec<&'a str> {
    entries.map(|e| e.ctrl.title.as_str()).collect()
}

// M2-117 §2.3: an Initiator matches a message of a MIDI Message Report to the entries
// of AllCtrlList (Table 6) by `ctrlType`, `ctrlIndex` and `channel`: a Control Change
// of the MSB or of the LSB number of the 14-bit Volume is Volume, on its Channel only.
/// Spec: m2-117/2.3#1
#[test]
fn a_report_message_matches_all_ctrl_list_by_type_index_and_channel() {
    let property::Data::AllCtrlList(list) = round_trips(Defined::AllCtrlList, ALL_CTRL) else {
        panic!("not AllCtrlList");
    };
    let first = tutti_ump::Group::new(0).unwrap();
    // Channel 1 is group 0, channel 0.
    assert_eq!(
        titles(list.matching(first, &midi2(0, 0, full_control_change(7)))),
        ["Volume"]
    );
    assert_eq!(
        titles(list.matching(first, &midi2(0, 0, full_control_change(39)))),
        ["Volume"]
    );
    assert_eq!(
        titles(list.matching(first, &midi2(0, 0, full_control_change(67)))),
        ["Hold Pedal"]
    );
    // The same number on Channel 2 is no entry of Channel 1, and Channel 2's is LFO's.
    assert!(
        list.matching(first, &midi2(0, 1, full_control_change(7)))
            .next()
            .is_none()
    );
    assert_eq!(
        titles(list.matching(first, &midi2(0, 1, full_control_change(14)))),
        ["LFO AudioBuf type"]
    );
    // Another type of the same numbers: Filter Cutoff is the NRPN of bank 0, index 55
    // of Channel 2, which a Control Change of that number is not.
    let nrpn = |bank, index| midi2::ChannelVoice::AssignableController {
        controller: Nrpn::new(U7::new(bank).unwrap(), U7::new(index).unwrap()),
        value: ControlValue::MAX,
    };
    assert_eq!(
        titles(list.matching(first, &midi2(0, 1, nrpn(0, 55)))),
        ["Filter Cutoff"]
    );
    assert!(
        list.matching(first, &midi2(0, 1, nrpn(0, 56)))
            .next()
            .is_none()
    );
    assert!(
        list.matching(first, &midi2(0, 1, full_control_change(55)))
            .next()
            .is_none()
    );
}

// M2-105 Table 10: the Channels of a Function Block count on across its Groups, so a
// message on the second Group is Channel 17 on.
/// Spec: m2-117/2.3#1
#[test]
fn a_report_message_channel_counts_across_the_groups_of_the_block() {
    let json = r#"[{"title":"Far","ctrlType":"cc","channel":17,"ctrlIndex":[1]}]"#;
    let property::Data::AllCtrlList(list) = round_trips(Defined::AllCtrlList, json) else {
        panic!("not AllCtrlList");
    };
    let group = |n| tutti_ump::Group::new(n).unwrap();
    // The block starts on Group 3, so its second Group is Group 4.
    assert_eq!(
        titles(list.matching(group(2), &midi2(3, 0, full_control_change(1)))),
        ["Far"]
    );
    assert!(
        list.matching(group(2), &midi2(2, 0, full_control_change(1)))
            .next()
            .is_none()
    );
    // A message of a Group before the block's is no Channel of it.
    assert!(
        list.matching(group(2), &midi2(1, 0, full_control_change(1)))
            .next()
            .is_none()
    );
    assert_eq!(
        channels::Channel::from_address(
            group(2),
            tutti_ump::Address {
                group: group(3),
                channel: tutti_midi1::MidiChannel::new(0).unwrap()
            }
        ),
        channels::Channel::new(17)
    );
}

// M2-117 §3.3: an Initiator matches a message to the entries of ChCtrlList (Table 12)
// by `ctrlType` and `ctrlIndex`: the Channel is the list's.
/// Spec: m2-117/3.3#1
#[test]
fn a_report_message_matches_ch_ctrl_list_by_type_and_index() {
    let text = r#"[{"title":"Volume","ctrlType":"cc","default":4294967295,"paramPath":"/volume",
        "ctrlIndex":[7,39],"ctrlMapId":"volumeDb","defaultCCMap":true},
        {"title":"Aftertouch","ctrlType":"chPress","default":0,"transmit":"none"},
        {"title":"Vibrato","ctrlType":"pnac","default":2147483648,"ctrlIndex":[74]}]"#;
    let property::Data::ChCtrlList(list) = round_trips(Defined::ChCtrlList, text) else {
        panic!("not ChCtrlList");
    };
    let titles = |message: &tutti_ump::Message| {
        list.matching(message)
            .map(|e| e.ctrl().title.as_str().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(titles(&midi2(0, 5, full_control_change(39))), ["Volume"]);
    assert_eq!(
        titles(&midi2(
            0,
            5,
            midi2::ChannelVoice::ChannelPressure(ControlValue::MAX)
        )),
        ["Aftertouch"]
    );
    let note = tutti_midi1::channel_voice::NoteNumber::new(60).unwrap();
    assert_eq!(
        titles(&midi2(
            0,
            5,
            midi2::ChannelVoice::AssignablePerNoteController {
                note,
                controller: 74,
                value: ControlValue::MAX
            }
        )),
        ["Vibrato"]
    );
    assert!(
        titles(&midi2(
            0,
            5,
            midi2::ChannelVoice::AssignablePerNoteController {
                note,
                controller: 75,
                value: ControlValue::MAX
            }
        ))
        .is_empty()
    );
    // A MIDI 1.0 Control Change and Channel Pressure match the same entries, and a note
    // matches none.
    let midi1 = |voice| tutti_ump::Message::midi1(tutti_midi1::MidiChannel::new(5).unwrap(), voice);
    assert_eq!(
        titles(&midi1(tutti_midi1::channel_voice::Message::ControlChange {
            controller: ControllerNumber::new(7).unwrap(),
            value: U7::new(1).unwrap()
        })),
        ["Volume"]
    );
    assert_eq!(
        titles(&midi1(
            tutti_midi1::channel_voice::Message::ChannelPressure(U7::new(1).unwrap())
        )),
        ["Aftertouch"]
    );
    assert!(
        titles(&midi1(tutti_midi1::channel_voice::Message::note_on(
            note,
            U7::new(1).unwrap()
        )))
        .is_empty()
    );
}

// M2-117 Table 5 `typeHint`: the enum has five values, "continuous", "momentary", "toggle",
// "relative", "valueSelect".
#[test]
fn type_hint_has_the_five_values_of_the_table() {
    let table = [
        ("continuous", TypeHint::Continuous),
        ("momentary", TypeHint::Momentary),
        ("toggle", TypeHint::Toggle),
        ("relative", TypeHint::Relative),
        ("valueSelect", TypeHint::ValueSelect),
    ];
    for (text, hint) in table {
        assert_eq!(TypeHint::try_from(text), Ok(hint));
        assert_eq!(hint.as_str(), text);
    }
}

// M2-117 §2.1.1: an entry's `description` is for showing to the user.
/// Spec: m2-117/2.1.1#5
#[test]
fn a_controller_entry_carries_its_description() {
    let data = r#"[{"title":"T","ctrlType":"cc","channel":1,"ctrlIndex":[1],
        "description":"Opens the filter"}]"#;
    let Ok(property::Data::AllCtrlList(list)) = decode(Defined::AllCtrlList, data) else {
        panic!("an AllCtrlList");
    };
    assert_eq!(
        list.as_slice()[0].ctrl.description.as_deref(),
        Some("Opens the filter")
    );
}

// M2-117 §2.1.1 Table 5: `title` is a required string, the name an app shows the user.
/// Spec: m2-117/2.1.1#4
#[test]
fn a_controller_entry_carries_its_title() {
    let data = r#"[{"title":"Filter Cutoff","ctrlType":"cc","channel":1,"ctrlIndex":[1]},
        {"title":"R\u00e9sonance","ctrlType":"cc","channel":1,"ctrlIndex":[2]}]"#;
    let Ok(property::Data::AllCtrlList(list)) = decode(Defined::AllCtrlList, data) else {
        panic!("an AllCtrlList");
    };
    let titles: Vec<&str> = list
        .as_slice()
        .iter()
        .map(|e| e.ctrl.title.as_str())
        .collect();
    assert_eq!(titles, ["Filter Cutoff", "Résonance"]);
    let untitled = r#"[{"ctrlType":"cc","channel":1,"ctrlIndex":[1]}]"#;
    assert!(decode(Defined::AllCtrlList, untitled).is_err());
}

// M2-117 §3.1.1 Table 11: a ChCtrlList entry's `title` and `description` are for showing to
// the user.
/// Spec: m2-117/3.1.1#4, m2-117/3.1.1#5
#[test]
fn a_ch_ctrl_list_entry_carries_its_title_and_description() {
    let data = r#"[{"title":"Filter Cutoff","ctrlType":"cc","ctrlIndex":[1],
        "description":"Opens the *filter*"}]"#;
    let Ok(property::Data::ChCtrlList(list)) = decode(Defined::ChCtrlList, data) else {
        panic!("a ChCtrlList");
    };
    let ctrl = list.as_slice()[0].ctrl();
    assert_eq!(ctrl.title.as_str(), "Filter Cutoff");
    assert_eq!(ctrl.description.as_deref(), Some("Opens the *filter*"));
    let untitled = r#"[{"ctrlType":"cc","ctrlIndex":[1]}]"#;
    assert!(decode(Defined::ChCtrlList, untitled).is_err());
}

fn titled(title: &str, controller: Controller, priority: Option<u8>) -> ActiveControllerMessage {
    let mut message = ActiveControllerMessage::new(text(title), controller);
    message.priority = priority.map(|p| Priority::new(p).unwrap());
    message
}

/// M2-117 §2.1.1, §3.1.1: a list is written in the order of priority; what a peer sends keeps its
/// order.
///
/// Spec: m2-117/2.1.1#2, m2-117/3.1.1#2
#[test]
fn a_built_controller_list_is_in_the_order_of_priority() {
    let given = [
        ("none", Controller::PitchBend, None),
        ("low", Controller::ChannelPressure, Some(4)),
        ("high", Controller::PolyPressure, Some(1)),
        ("also high", Controller::PerNotePitchBend, Some(1)),
    ];
    let wanted = ["high", "also high", "low", "none"];
    let all = EntryList::try_from(
        given
            .map(|(t, c, p)| AllCtrlEntry {
                channel: channels::Channel::new(1).unwrap(),
                ctrl: titled(t, c, p),
            })
            .to_vec(),
    )
    .unwrap();
    let titles: Vec<_> = all
        .as_slice()
        .iter()
        .map(|e| e.ctrl.title.as_str())
        .collect();
    assert_eq!(titles, wanted);
    let channel = EntryList::try_from(
        given
            .map(|(t, c, p)| ChCtrlEntry::new(titled(t, c, p)))
            .to_vec(),
    )
    .unwrap();
    let titles: Vec<_> = channel
        .as_slice()
        .iter()
        .map(|e| e.ctrl().title.as_str())
        .collect();
    assert_eq!(titles, wanted);
}

fn hinted(hint: Option<TypeHint>, range: CtrlRange) -> ActiveControllerMessage {
    let mut message = titled("t", Controller::PitchBend, None);
    message.type_hint = hint;
    message.range = range;
    message
}

fn value(raw: u32) -> ControlValue {
    ControlValue::new(raw)
}

/// M2-117 §2.1.1.2: a switch sends two values, the ends of what is recognized.
///
/// Spec: m2-117/2.1.1.2#1
#[test]
fn a_momentary_or_toggle_controller_has_two_values() {
    let narrow = CtrlRange::MinMax {
        min: value(5),
        max: value(9),
    };
    for (hint, toggle) in [(TypeHint::Momentary, false), (TypeHint::Toggle, true)] {
        for (range, off, on) in [(CtrlRange::Full, 0, u32::MAX), (narrow, 5, 9)] {
            let Ok(Control::Switch(switch)) = hinted(Some(hint), range).control(None) else {
                panic!("a switch");
            };
            assert_eq!(switch.value(false), value(off));
            assert_eq!(switch.value(true), value(on));
            assert_eq!(switch.is_toggle(), toggle);
        }
    }
}

/// M2-117 §2.1.1.2: a choice sends only the values its CtrlMapList declares.
///
/// Spec: m2-117/2.1.1.2#3
#[test]
fn a_value_select_controller_sends_only_the_values_of_its_map() {
    let entry = |raw, title: &str| CtrlMapEntry {
        value: value(raw),
        title: text(title),
    };
    let map = EntryList::from(vec![entry(3, "a"), entry(70, "b")]);
    let message = hinted(Some(TypeHint::ValueSelect), CtrlRange::Full);
    let Ok(Control::Select(select)) = message.control(Some(&map)) else {
        panic!("a choice");
    };
    let all: Vec<_> = (0..3).map(|i| select.value(i)).collect();
    assert_eq!(all, [Some(value(3)), Some(value(70)), None]);
    let empty = EntryList::from(Vec::new());
    for none in [None, Some(&empty)] {
        assert_eq!(message.control(none), Err(ControlError::NoCtrlMap));
    }
}

/// M2-117 §2.1.1.2, §2.1.1.3 and M2-115 §5.1: a continuous controller stays between its bounds, a
/// stepped one sends the middle of each step.
///
/// Spec: m2-117/2.1.1.2#4
#[test]
fn a_continuous_controller_stays_within_min_max() {
    let range = CtrlRange::MinMax {
        min: value(100),
        max: value(200),
    };
    let Ok(Control::Range(bounds)) = hinted(Some(TypeHint::Continuous), range).control(None) else {
        panic!("a range");
    };
    assert_eq!(bounds.value(value(100)), Some(value(100)));
    assert_eq!(bounds.value(value(200)), Some(value(200)));
    assert_eq!(bounds.value(value(99)), None);
    assert_eq!(bounds.value(value(201)), None);

    let steps = |n| {
        let range = CtrlRange::Steps(StepCount::new(n).unwrap());
        let Ok(Control::Stepped(stepped)) = hinted(None, range).control(None) else {
            panic!("steps");
        };
        (0..=n).map(|i| stepped.value(i)).collect::<Vec<_>>()
    };
    // One step is all of the range.
    assert_eq!(steps(1), [Some(value(0x8000_0000)), None]);
    assert_eq!(steps(2), [Some(value(0)), Some(value(u32::MAX)), None]);
    // Thirds of 2^32, rounded up, plus half a third rounded down.
    assert_eq!(
        steps(3),
        [
            Some(value(715_827_882)),
            Some(value(2_147_483_648)),
            Some(value(3_579_139_413)),
            None
        ]
    );
}

/// M2-117 §2.1.1.2: a relative controller sends changes only.
///
/// Spec: m2-117/2.1.1.2#5
#[test]
fn a_relative_controller_has_no_absolute_value() {
    let hint = hinted(Some(TypeHint::Relative), CtrlRange::Full);
    assert_eq!(hint.control(None), Ok(Control::Relative));
    let mut only = hinted(None, CtrlRange::Full);
    only.recognize = CtrlValueKind::Relative;
    assert_eq!(only.control(None), Ok(Control::Relative));
    only.recognize = CtrlValueKind::None;
    assert_eq!(only.control(None), Err(ControlError::NotRecognized));
}

// M2-117 §2.1.1, §3.1.1: within one priority the order of the list is the finer
// order, so what is read keeps the order it was sent in.
/// Spec: m2-117/2.1.1#7, m2-117/3.1.1#7
#[test]
fn a_list_is_read_in_the_order_it_was_sent() {
    let all = r#"[{"title":"Second","ctrlType":"cc","channel":1,"ctrlIndex":[9],"priority":1},
        {"title":"Third","ctrlType":"cc","channel":1,"ctrlIndex":[2],"priority":1},
        {"title":"Fourth","ctrlType":"cc","channel":1,"ctrlIndex":[3],"priority":2}]"#;
    let property::Data::AllCtrlList(list) = ok(Defined::AllCtrlList, all) else {
        panic!("not AllCtrlList");
    };
    let titles: Vec<_> = list
        .as_slice()
        .iter()
        .map(|e| e.ctrl.title.as_str())
        .collect();
    assert_eq!(titles, ["Second", "Third", "Fourth"]);
    let of_channel = all.replace(r#""channel":1,"#, "");
    let property::Data::ChCtrlList(list) = ok(Defined::ChCtrlList, &of_channel) else {
        panic!("not ChCtrlList");
    };
    let titles: Vec<_> = list
        .as_slice()
        .iter()
        .map(|e| e.ctrl().title.as_str())
        .collect();
    assert_eq!(titles, ["Second", "Third", "Fourth"]);
}

// M2-117 §2.1.1, §3.1.1: an entry's `ctrlMapId` is the `resId` its CtrlMapList is got
// by.
/// Spec: m2-117/2.1.1#10, m2-117/3.1.1#10
#[test]
fn a_ctrl_map_id_is_the_res_id_of_its_map() {
    let entry = r#"[{"title":"Wave","ctrlType":"cc","ctrlIndex":[74],"ctrlMapId":"waves"}]"#;
    let property::Data::ChCtrlList(list) = ok(Defined::ChCtrlList, entry) else {
        panic!("not ChCtrlList");
    };
    let id = list.as_slice()[0]
        .ctrl()
        .ctrl_map_id
        .clone()
        .expect("a map");
    let target = inquiry::Target::entry(Defined::CtrlMapList, id).unwrap();
    let get = inquiry::Get::new(target);
    assert_eq!(
        get.target().res_id().map(|id| id.as_str()),
        Some("waves"),
        "{get:?}"
    );
}
