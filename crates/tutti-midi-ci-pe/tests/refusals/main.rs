//! Each way Property Data and an entry are refused names its own fault: the variant of
//! the error a caller matches, not only that the data failed.

use tutti_midi_ci_pe::header::{self, MediaType, PropertyName};

use tutti_midi_ci_pe::encoding::Mutual;
use tutti_midi_ci_pe::{
    CanSet, Conflict, EntryError, ExpectedJson, InvalidValueError, ManufacturerSpecificError,
    RequestRefusedError, ResourceEntry, ResourceGet, ResourceTarget, StandardResource, data,
    fields::{self, ManufacturerSpecific},
    kind, midi_mode,
};

fn json(text: &str) -> header::Json {
    header::Json::try_from(text.as_bytes()).unwrap()
}

fn fault(resource: StandardResource, text: &str) -> fields::ValueError {
    match data::Property::decode(resource, &json(text)) {
        Err(fields::DataError { fault, .. }) => fault,
        Ok(data) => panic!("{text} was read as {data:?}"),
    }
}

fn invalid(resource: StandardResource, text: &str) -> InvalidValueError {
    match fault(resource, text) {
        fields::ValueError::NotValid(invalid) => invalid,
        other => panic!("{text}: {other:?}"),
    }
}

// M2-103 §8.7: a Simple Property Resource has the scalar of its type.
#[test]
fn a_scalar_of_another_type_is_wrong_type() {
    assert_eq!(
        fault(StandardResource::LocalOn, "1"),
        fields::ValueError::WrongType(ExpectedJson::Boolean)
    );
    assert_eq!(
        fault(StandardResource::ExternalSync, r#""on""#),
        fields::ValueError::WrongType(ExpectedJson::Boolean)
    );
    assert_eq!(
        fault(StandardResource::ChannelMode, "true"),
        fields::ValueError::WrongType(ExpectedJson::Integer)
    );
    assert_eq!(
        fault(StandardResource::CurrentMode, "3"),
        fields::ValueError::WrongType(ExpectedJson::String)
    );
    assert_eq!(
        fault(StandardResource::ChannelList, "{}"),
        fields::ValueError::WrongType(ExpectedJson::Array)
    );
}

// M2-105 §5.1: JSONSchema is a JSON Schema, an object.
#[test]
fn a_json_schema_that_is_no_object_is_refused() {
    assert_eq!(
        fault(StandardResource::JsonSchema, "[]"),
        fields::ValueError::NotAnObject
    );
}

// M2-103 §14: each Resource has one entry in the ResourceList.
#[test]
fn a_resource_list_entry_twice_conflicts() {
    assert_eq!(
        fault(
            StandardResource::ResourceList,
            r#"[{"resource":"LocalOn"},{"resource":"LocalOn"}]"#
        ),
        fields::ValueError::Conflicts(Conflict::DuplicateEntry)
    );
}

// M2-108 §3.2, §4.2: a Basic Channel is written 1 to 16, and ChannelMode is 1 to 4.
#[test]
fn a_number_outside_a_midi_range_names_its_type() {
    assert!(matches!(
        invalid(StandardResource::BasicChannelRx, "17"),
        InvalidValueError::MidiChannel(_)
    ));
    assert!(matches!(
        invalid(StandardResource::BasicChannelTx, "17"),
        InvalidValueError::MidiChannel(_)
    ));
    // Written 1 to 16, so 0 is below the unsigned number the Channel is read from.
    assert!(matches!(
        invalid(StandardResource::BasicChannelRx, "0"),
        InvalidValueError::Width { value: -1, .. }
    ));
    assert_eq!(
        invalid(StandardResource::ChannelMode, "5"),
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
        invalid(StandardResource::AllCtrlList, &entry(r#""numSigBits":33"#)),
        InvalidValueError::NumSigBits(_)
    ));
    assert!(matches!(
        invalid(StandardResource::AllCtrlList, &entry(r#""stepCount":0"#)),
        InvalidValueError::StepCount(_)
    ));
}

// M2-117 Table 11: `defaultCCMap` is for a Control Change only.
#[test]
fn default_cc_map_of_another_type_is_not_a_control_change() {
    assert_eq!(
        invalid(
            StandardResource::ChCtrlList,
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
        invalid(StandardResource::AllCtrlList, &format!("[{one},{one}]")),
        InvalidValueError::ControllerList(_)
    ));
}

// M2-103 §6.1: Property Data is JSON unless a media type says otherwise.
#[test]
fn bytes_that_are_no_json_are_a_json_fault_and_a_typed_resource_takes_no_binary() {
    let fault = |media: Option<&MediaType>, bytes: &[u8]| match data::Property::decode_bytes(
        StandardResource::LocalOn,
        media,
        bytes,
    ) {
        Err(fields::DataError { fault, .. }) => fault,
        Ok(data) => panic!("{data:?}"),
    };
    assert!(matches!(
        fault(None, b"{"),
        fields::ValueError::NotValid(InvalidValueError::Json(_))
    ));
    assert_eq!(
        fault(Some(&MediaType::OCTET_STREAM), &[1]),
        fields::ValueError::NotValid(InvalidValueError::ResourceIsTyped)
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
        tutti_midi_ci_pe::ResourceEntryBuilder<tutti_midi_ci_pe::UntypedResource>,
    ) -> tutti_midi_ci_pe::ResourceEntryBuilder<tutti_midi_ci_pe::UntypedResource>,
) -> Result<ResourceEntry, EntryError> {
    let name = tutti_midi_ci_pe::CustomResource::new("X-A").unwrap();
    can(ResourceEntry::custom(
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
    let target = ResourceTarget::try_from(kind::Resource::from(
        tutti_midi_ci_pe::CustomResource::new("X-A").unwrap(),
    ))
    .unwrap();
    assert!(matches!(
        ResourceGet::new(target).check_get(&entry),
        Err(RequestRefusedError::CannotGet(_))
    ));
}
