//! Each way Property Data and an entry are refused names its own fault: the variant of
//! the error a caller matches, not only that the data failed.

use tutti_midi_ci_pe::header;
use tutti_midi_ci_pe::header::MediaType;
use tutti_midi_ci_pe::header::PropertyName;
use tutti_midi_ci_pe::inquiry;
use tutti_midi_ci_pe::resource;
use tutti_midi_ci_pe::resource::resource_list;

use tutti_midi_ci_pe::encoding::Mutual;
use tutti_midi_ci_pe::property;
use tutti_midi_ci_pe::property::Conflict;
use tutti_midi_ci_pe::property::ExpectedJson;
use tutti_midi_ci_pe::property::InvalidValueError;
use tutti_midi_ci_pe::property::ManufacturerSpecific;
use tutti_midi_ci_pe::property::ManufacturerSpecificError;
use tutti_midi_ci_pe::resource::Defined;
use tutti_midi_ci_pe::resource::channels::midi_mode;
use tutti_midi_ci_pe::resource::resource_list::CanSet;
use tutti_midi_ci_pe::resource::resource_list::EntryError;

fn json(text: &str) -> header::Json {
    header::Json::try_from(text.as_bytes()).unwrap()
}

fn fault(resource: Defined, text: &str) -> property::ValueError {
    match property::Data::decode(resource, &json(text)) {
        Err(property::Error { fault, .. }) => fault,
        Ok(data) => panic!("{text} was read as {data:?}"),
    }
}

fn invalid(resource: Defined, text: &str) -> InvalidValueError {
    match fault(resource, text) {
        property::ValueError::NotValid(invalid) => invalid,
        other => panic!("{text}: {other:?}"),
    }
}

// M2-103 §8.7: a Simple Property Resource has the scalar of its type.
#[test]
fn a_scalar_of_another_type_is_wrong_type() {
    assert_eq!(
        fault(Defined::LocalOn, "1"),
        property::ValueError::WrongType(ExpectedJson::Boolean)
    );
    assert_eq!(
        fault(Defined::ExternalSync, r#""on""#),
        property::ValueError::WrongType(ExpectedJson::Boolean)
    );
    assert_eq!(
        fault(Defined::ChannelMode, "true"),
        property::ValueError::WrongType(ExpectedJson::Integer)
    );
    assert_eq!(
        fault(Defined::CurrentMode, "3"),
        property::ValueError::WrongType(ExpectedJson::String)
    );
    assert_eq!(
        fault(Defined::ChannelList, "{}"),
        property::ValueError::WrongType(ExpectedJson::Array)
    );
}

// M2-105 §5.1: JSONSchema is a JSON Schema, an object.
#[test]
fn a_json_schema_that_is_no_object_is_refused() {
    assert_eq!(
        fault(Defined::JsonSchema, "[]"),
        property::ValueError::NotAnObject
    );
}

// M2-103 §14: each Resource has one entry in the ResourceList.
#[test]
fn a_resource_list_entry_twice_conflicts() {
    assert_eq!(
        fault(
            Defined::ResourceList,
            r#"[{"resource":"LocalOn"},{"resource":"LocalOn"}]"#
        ),
        property::ValueError::Conflicts(Conflict::DuplicateEntry)
    );
}

// M2-108 §3.2, §4.2: a Basic Channel is written 1 to 16, and ChannelMode is 1 to 4.
#[test]
fn a_number_outside_a_midi_range_names_its_type() {
    assert!(matches!(
        invalid(Defined::BasicChannelRx, "17"),
        InvalidValueError::MidiChannel(_)
    ));
    assert!(matches!(
        invalid(Defined::BasicChannelTx, "17"),
        InvalidValueError::MidiChannel(_)
    ));
    // Written 1 to 16, so 0 is below the unsigned number the Channel is read from.
    assert!(matches!(
        invalid(Defined::BasicChannelRx, "0"),
        InvalidValueError::Width { value: -1, .. }
    ));
    assert_eq!(
        invalid(Defined::ChannelMode, "5"),
        InvalidValueError::MidiMode(midi_mode(5_i64).unwrap_err())
    );
}

// M2-117 Table 5: `numSigBits` is at most 32, a step count is at least 1.
#[test]
fn a_controller_number_outside_its_range_names_its_type() {
    let entry = |extra: &str| {
        format!(r#"[{{"title":"T","ctrlType":"cc","channel":1,"ctrlIndex":[1],{extra}}}]"#)
    };
    assert!(matches!(
        invalid(Defined::AllCtrlList, &entry(r#""numSigBits":33"#)),
        InvalidValueError::NumSigBits(_)
    ));
    assert!(matches!(
        invalid(Defined::AllCtrlList, &entry(r#""stepCount":0"#)),
        InvalidValueError::StepCount(_)
    ));
}

// M2-117 Table 11: `defaultCCMap` is for a Control Change only.
#[test]
fn default_cc_map_of_another_type_is_not_a_control_change() {
    assert_eq!(
        invalid(
            Defined::ChCtrlList,
            r#"[{"title":"A","ctrlType":"chPress","defaultCCMap":true}]"#
        ),
        InvalidValueError::NotControlChange
    );
}

// M2-117 §2.1.3 Table 7: a controller is listed twice only for transmit and recognize.
#[test]
fn a_controller_listed_twice_is_a_list_fault() {
    let one = r#"{"title":"A","ctrlType":"cc","channel":1,"ctrlIndex":[1]}"#;
    assert!(matches!(
        invalid(Defined::AllCtrlList, &format!("[{one},{one}]")),
        InvalidValueError::ControllerList(_)
    ));
}

// M2-103 §6.1: Property Data is JSON unless a media type says otherwise.
#[test]
fn bytes_that_are_no_json_are_a_json_fault_and_a_typed_resource_takes_no_binary() {
    let fault = |media: Option<&MediaType>, bytes: &[u8]| match property::Data::decode_bytes(
        Defined::LocalOn,
        media,
        bytes,
    ) {
        Err(property::Error { fault, .. }) => fault,
        Ok(data) => panic!("{data:?}"),
    };
    assert!(matches!(
        fault(None, b"{"),
        property::ValueError::NotValid(InvalidValueError::Json(_))
    ));
    assert_eq!(
        fault(Some(&MediaType::OCTET_STREAM), &[1]),
        property::ValueError::NotValid(InvalidValueError::ResourceIsTyped)
    );
}

// M2-103 §6.1.4: an extension is a property named `x-`.
#[test]
fn a_property_that_is_no_extension_name_is_refused() {
    let mut manufacturer_specific = ManufacturerSpecific::default();
    let name = PropertyName::new("vendor").unwrap();
    assert!(matches!(
        manufacturer_specific.insert(name, header::Json::Null),
        Err(ManufacturerSpecificError::NotVendorName(_))
    ));
}

fn custom(
    can: impl FnOnce(
        tutti_midi_ci_pe::resource::resource_list::EntryBuilder<tutti_midi_ci_pe::resource::Other>,
    ) -> tutti_midi_ci_pe::resource::resource_list::EntryBuilder<
        tutti_midi_ci_pe::resource::Other,
    >,
) -> Result<resource_list::Entry, EntryError> {
    let name = tutti_midi_ci_pe::resource::Custom::new("X-A").unwrap();
    can(resource_list::Entry::custom(
        name,
        json(r#"{"title":"A","type":"string"}"#),
    ))
    .build()
}

// M2-103 §14.2: Flow Control needs the transaction it is for, and the lists of an entry
// are not empty and name nothing twice.
#[test]
fn an_entry_that_breaks_a_rule_of_its_properties_names_it() {
    assert!(matches!(
        custom(|e| e.can_get(false).fc_on_get(true)),
        Err(EntryError::FlowControlWithoutTransaction(_))
    ));
    assert!(matches!(
        custom(|e| e.fc_on_set(true)),
        Err(EntryError::FlowControlWithoutTransaction(_))
    ));
    assert!(matches!(
        custom(|e| e.encodings(Vec::new())),
        Err(EntryError::Empty("encodings"))
    ));
    assert!(matches!(
        custom(|e| e.media_types(Vec::new())),
        Err(EntryError::Empty("media types"))
    ));
    assert!(matches!(
        custom(|e| e.encodings(vec![Mutual::Ascii, Mutual::Ascii])),
        Err(EntryError::Duplicate(_))
    ));
}

// M2-103 §14.2, Table 79: a Get needs `canGet`.
#[test]
fn a_get_of_a_resource_that_cannot_be_got_is_refused() {
    let entry = custom(|e| e.can_get(false).can_set(CanSet::Full)).unwrap();
    let target = inquiry::Target::try_from(resource::Resource::from(
        tutti_midi_ci_pe::resource::Custom::new("X-A").unwrap(),
    ))
    .unwrap();
    assert!(matches!(
        inquiry::Get::new(target).check_get(&entry),
        Err(inquiry::RefusedError::CannotGet(_))
    ));
}
