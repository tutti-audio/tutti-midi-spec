//! Tests of the request.

use crate::chunk::FlowControl;
use crate::data::Binary;
use crate::data::UntypedData;
use crate::encoding::Mutual;
use crate::header;
use crate::header::Change;
use crate::header::MediaType;
use crate::header::PartialUpdate;
use crate::resource::links;
use crate::testing::*;
use crate::*;
use std::num::NonZeroU32;
use tutti_midi_ci::Muid;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_testing::collected;
use tutti_midi1::channel_mode;
use tutti_ump::Instant;

// M2-103 §13.1.1 Table 70: the button Sets the Resource of the Link with the `propData`.
/// Spec: m2-103/13.1.1#2
#[test]
fn a_simple_action_is_a_set_of_its_prop_data() {
    let link = links::Link {
        role: Some(LinkRole::SimpleAction(SimpleAction {
            prop_data: header::Json::String("0_1_1".to_owned()),
            confirmation: None,
        })),
        ..links::Link::new(custom("X-Copy"))
    };
    let set = ResourceSet::try_from(&link).unwrap();
    assert_eq!(set.target().resource(), &custom("X-Copy"));
    let SetBody::Full(data) = set.body() else {
        panic!("not a full set");
    };
    assert_eq!(data.to_wire(), (None, br#""0_1_1""#.to_vec()));
}

// M2-103 §13.1.2 Table 76: the chosen entry's `selectedProperty` is the Property
// Data of a Set of the action Resource.
/// Spec: m2-103/13.1.2#8
#[test]
fn a_selection_is_a_set_of_the_selected_property() {
    let data =
        data::Property::decode(StandardResource::ChannelList, &json(selector_channels())).unwrap();
    let data::Property::ChannelList(list) = data else {
        panic!("not ChannelList");
    };
    let link = &list.as_slice()[0].links[0];
    let chosen: header::Object = match json(r#"{"output":"LA","name":"Left Alt","selected":false}"#)
    {
        header::Json::Object(o) => o,
        _ => panic!("not an object"),
    };
    let set = ResourceSet::from_selection(link, &chosen).unwrap();
    assert_eq!(set.target().resource(), &custom("X-Output"));
    assert_eq!(set.target().res_id(), Some(&id("ch1")));
    let SetBody::Full(data) = set.body() else {
        panic!("not a full set");
    };
    assert_eq!(data.to_wire(), (None, br#""LA""#.to_vec()));
    let lacking: header::Object = match json(r#"{"name":"Left Alt"}"#) {
        header::Json::Object(o) => o,
        _ => panic!("not an object"),
    };
    assert!(matches!(
        ResourceSet::from_selection(link, &lacking),
        Err(ActionError::NoSelectedProperty(_))
    ));
}

// M2-103 §13.1: an Initiator makes an action only of a role the Link declares: a
// Link with no role, with another role or with the other action's cannot be made
// into the Set of either.
/// Spec: m2-103/13.1#5
#[test]
fn an_action_is_made_only_of_the_role_the_link_declares() {
    let simple = links::Link {
        role: Some(LinkRole::SimpleAction(SimpleAction {
            prop_data: header::Json::Bool(true),
            confirmation: None,
        })),
        ..links::Link::new(StandardResource::LocalOn)
    };
    let data::Property::ChannelList(list) =
        data::Property::decode(StandardResource::ChannelList, &json(selector_channels())).unwrap()
    else {
        panic!("not ChannelList");
    };
    let selector = list.as_slice()[0].links[0].clone();
    let chosen = match json(r#"{"output":"LA"}"#) {
        header::Json::Object(o) => o,
        _ => panic!("not an object"),
    };
    assert!(ResourceSet::try_from(&simple).is_ok());
    assert!(ResourceSet::from_selection(&selector, &chosen).is_ok());
    let other = |role| links::Link {
        role,
        ..links::Link::new(custom("X-Copy"))
    };
    let undeclared = [
        other(None),
        other(Some(LinkRole::Cluster)),
        other(Some(LinkRole::Other(
            RoleName::try_from("x-vendorRole").unwrap(),
        ))),
    ];
    for link in undeclared.iter().chain([&selector]) {
        assert_eq!(
            ResourceSet::try_from(link),
            Err(ActionError::NotThatAction("simpleAction")),
            "{link:?}"
        );
    }
    for link in undeclared.iter().chain([&simple]) {
        assert_eq!(
            ResourceSet::from_selection(link, &chosen),
            Err(ActionError::NotThatAction("selectorAction")),
            "{link:?}"
        );
    }
}

// M2-103 §13.1.1, §13.1.2: an Initiator fills the `resId` the Link has, for the
// Resource it Sets, and a Resource that needs one is refused without it.
/// Spec: m2-103/13.1.1#5, m2-103/13.1.2#6
#[test]
fn an_action_sets_the_entry_its_link_names() {
    let action = |res_id: Option<&str>| links::Link {
        res_id: res_id.map(id),
        role: Some(LinkRole::SimpleAction(SimpleAction {
            prop_data: json("[]"),
            confirmation: None,
        })),
        ..links::Link::new(StandardResource::ProgramList)
    };
    // ProgramList has entries, so its Set names one.
    let set = ResourceSet::try_from(&action(Some("general"))).unwrap();
    assert_eq!(set.target().res_id(), Some(&id("general")));
    assert_eq!(
        ResourceSet::try_from(&action(None)),
        Err(ActionError::Refused(RequestRefusedError::ResIdRequired(
            StandardResource::ProgramList.into()
        )))
    );
    // The selector's action Resource is filled the same way.
    let selector = |action_res_id: Option<&str>| links::Link {
        role: Some(LinkRole::SelectorAction(SelectorAction {
            action_resource: StandardResource::ProgramList.into(),
            action_res_id: action_res_id.map(id),
            selected_property: crate::header::PropertyName::new("output").unwrap(),
        })),
        ..links::Link::new(custom("X-AudioOutList"))
    };
    let chosen = match json(r#"{"output":[]}"#) {
        header::Json::Object(o) => o,
        _ => panic!("not an object"),
    };
    let set = ResourceSet::from_selection(&selector(Some("ch1")), &chosen).unwrap();
    assert_eq!(set.target().res_id(), Some(&id("ch1")));
    assert_eq!(
        ResourceSet::from_selection(&selector(None), &chosen),
        Err(ActionError::Refused(RequestRefusedError::ResIdRequired(
            StandardResource::ProgramList.into()
        )))
    );
    // The list Resource's own `resId` is read from the Link as the Link has it.
    let data::Property::ChannelList(list) =
        data::Property::decode(StandardResource::ChannelList, &json(selector_channels())).unwrap()
    else {
        panic!("not ChannelList");
    };
    assert_eq!(list.as_slice()[0].links[0].res_id, Some(id("ch1")));
}

// M2-103 §13.1.1: a simple action's `propData` is the data of its Resource.
#[test]
fn a_simple_action_with_data_of_another_type_is_a_data_fault() {
    let text = r#"[{"bankPC":[0,1,1],"title":"Piano","links":[
        {"resource":"LocalOn","propData":7,"role":"simpleAction","title":"on"}]}]"#;
    let data = data::Property::decode(StandardResource::ProgramList, &json(text)).unwrap();
    let data::Property::ProgramList(list) = &data else {
        panic!("not ProgramList");
    };
    assert!(matches!(
        ResourceSet::try_from(&list.as_slice()[0].links[0]),
        Err(ActionError::Data(_))
    ));
}

// M2-103 §8.5, §14.2: an entry that needs a `resId`, and a Resource that does not
// have entries, as targets of an inquiry.
/// Spec: m2-103/8.5#4
#[test]
fn a_target_has_a_res_id_when_the_resource_has_entries() {
    assert!(matches!(
        ResourceTarget::try_from(StandardResource::ProgramList),
        Err(RequestRefusedError::ResIdRequired(
            kind::Resource::Standard(StandardResource::ProgramList)
        ))
    ));
    assert!(ResourceTarget::entry(StandardResource::ProgramList, id("general")).is_ok());
    assert!(matches!(
        ResourceTarget::entry(StandardResource::LocalOn, id("x")),
        Err(RequestRefusedError::ResIdUnused(kind::Resource::Standard(
            StandardResource::LocalOn
        )))
    ));
    assert!(ResourceTarget::try_from(StandardResource::LocalOn).is_ok());
    // A manufacturer Resource is either, as its entry says.
    assert!(ResourceTarget::try_from(custom("X-A")).is_ok());
    assert!(ResourceTarget::entry(custom("X-A"), id("one")).is_ok());
}

// M2-103 §8.6.2: only a List Resource takes `offset` and `limit`.
/// Spec: m2-103/8.6.2#2
#[test]
fn only_a_list_resource_is_asked_for_a_page() {
    let page = header::Page {
        offset: 0,
        limit: NonZeroU32::new(5).unwrap(),
    };
    let target = ResourceTarget::try_from(StandardResource::LocalOn).unwrap();
    assert!(matches!(
        ResourceGet::new(target)
            .with_page(page)
            .check_get(&entry_of(StandardResource::LocalOn)),
        Err(RequestRefusedError::NotPaginable(_))
    ));
    let list = ResourceTarget::entry(StandardResource::ProgramList, id("g")).unwrap();
    assert_eq!(
        ResourceGet::new(list)
            .with_page(page)
            .check_get(&entry_of(StandardResource::ProgramList)),
        Ok(())
    );
}

// M2-103 §8.6.2: only a List Resource takes `offset` and `limit`, whether or not the
// peer's ResourceList is known yet.
/// Spec: m2-103/8.6.2#2
#[test]
fn a_page_of_a_non_list_resource_is_refused_before_the_resource_list_is_known() {
    let now = Instant::from_micros(0);
    let mut init = ResourceInitiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        initiator_settings(512),
        now,
        &mut Vec::new(),
    );
    let paged = ResourceGet::new(ResourceTarget::try_from(StandardResource::LocalOn).unwrap())
        .with_page(header::Page {
            offset: 0,
            limit: NonZeroU32::new(5).unwrap(),
        });
    assert!(matches!(
        collected(|out| init.get(&paged, now, out)),
        Err(InquiryError::Refused(RequestRefusedError::NotPaginable(_)))
    ));
    assert!(matches!(
        collected(|out| init.subscribe(&paged, now, out)),
        Err(InquiryError::Refused(RequestRefusedError::NotPaginable(_)))
    ));
}

// M2-103 §10: the changes of a Partial Set are JSON, so an entry that lists no
// `application/json` is not partially set.
#[test]
fn a_partial_set_needs_json_among_the_media_types_of_the_entry() {
    let entry = custom_entry("X-Part", r#"{"title":"Part"}"#)
        .can_set(CanSet::Partial)
        .media_types(vec![MediaType::OCTET_STREAM])
        .build()
        .unwrap();
    let set = ResourceSet::partial(
        ResourceTarget::try_from(custom("X-Part")).unwrap(),
        PartialUpdate::new(),
    );
    assert!(matches!(
        set.check(&entry),
        Err(RequestRefusedError::MediaTypeNotDeclared { .. })
    ));
}

// M2-103 §10: a Set carries the data of the Resource it is for.
#[test]
fn a_set_carries_data_of_its_resource() {
    let target = ResourceTarget::try_from(StandardResource::LocalOn).unwrap();
    assert!(ResourceSet::full(target.clone(), data::Property::LocalOn(true)).is_ok());
    assert_eq!(
        ResourceSet::full(target, data::Property::ExternalSync(true)).unwrap_err(),
        RequestRefusedError::WrongResource {
            data: StandardResource::ExternalSync.into(),
            target: StandardResource::LocalOn.into(),
        }
    );
}

// M2-103 §14.2, Table 79: a Get needs `canGet`, a `resId` where `requireResId` says,
// a page where `canPaginate` says, an encoding the entry lists, and Flow Control
// where `fcOnGet` says.
#[test]
fn a_get_is_checked_against_its_entry() {
    let page = header::Page {
        offset: 0,
        limit: NonZeroU32::new(2).unwrap(),
    };
    let channels =
        ResourceGet::new(ResourceTarget::try_from(StandardResource::ChannelList).unwrap());
    let entry = entry_of(StandardResource::ChannelList);
    assert_eq!(channels.check_get(&entry), Ok(()));
    assert!(matches!(
        channels.clone().with_page(page).check_get(&entry),
        Err(RequestRefusedError::CannotPaginate(_))
    ));
    assert!(matches!(
        channels
            .clone()
            .with_mutual_encoding(Mutual::Mcoded7)
            .check_get(&entry),
        Err(RequestRefusedError::EncodingNotDeclared { .. })
    ));
    assert!(matches!(
        channels
            .clone()
            .with_flow_control(FlowControl::On)
            .check_get(&entry),
        Err(RequestRefusedError::FlowControlNotDeclared(_))
    ));
    let rich = ResourceEntry::standard(StandardResource::ChannelList)
        .encodings(vec![Mutual::Ascii, Mutual::Mcoded7])
        .fc_on_get(true)
        .build()
        .unwrap();
    assert_eq!(
        channels
            .clone()
            .with_mutual_encoding(Mutual::Mcoded7)
            .check_get(&rich),
        Ok(())
    );
    assert_eq!(
        channels.with_flow_control(FlowControl::On).check_get(&rich),
        Ok(())
    );
    // ProgramList paginates by default, and wants its resId.
    let programs =
        ResourceGet::new(ResourceTarget::entry(StandardResource::ProgramList, id("g")).unwrap())
            .with_page(page);
    assert_eq!(
        programs.check_get(&entry_of(StandardResource::ProgramList)),
        Ok(())
    );
    assert!(matches!(
        ResourceGet::new(ResourceTarget::try_from(custom("X-A")).unwrap()).check_get(
            &custom_entry("X-A", r#"{"title":"A","type":"string"}"#)
                .require_res_id(true)
                .build()
                .unwrap()
        ),
        Err(RequestRefusedError::ResIdRequired(_))
    ));
    // An entry that does not require a resId refuses an inquiry that names one.
    assert!(matches!(
        ResourceGet::new(ResourceTarget::entry(custom("X-A"), id("a")).unwrap()).check_get(
            &custom_entry("X-A", r#"{"title":"A","type":"string"}"#)
                .build()
                .unwrap()
        ),
        Err(RequestRefusedError::ResIdUnused(_))
    ));
}

// M2-103 §10: a Full Set needs `canSet` of `full` or `partial`, and a Partial Set
// needs `partial`.
/// Spec: m2-103/10#3, m2-103/10#9
#[test]
fn a_set_is_checked_against_its_entry() {
    let target = ResourceTarget::try_from(StandardResource::LocalOn).unwrap();
    let full = ResourceSet::full(target.clone(), data::Property::LocalOn(true)).unwrap();
    let partial = ResourceSet::partial(target, PartialUpdate::new());
    let local_on = entry_of(StandardResource::LocalOn);
    assert_eq!(full.check(&local_on), Ok(()));
    assert!(matches!(
        partial.check(&local_on),
        Err(RequestRefusedError::CannotSet {
            scope: Change::Partial(()),
            ..
        })
    ));
    let read_only = ResourceSet::full(
        ResourceTarget::try_from(StandardResource::ChannelMode).unwrap(),
        data::Property::ChannelMode(channel_mode::Mode::OmniOffPoly),
    )
    .unwrap();
    assert!(matches!(
        read_only.check(&entry_of(StandardResource::ChannelMode)),
        Err(RequestRefusedError::CannotSet {
            scope: Change::Full(()),
            ..
        })
    ));
    let x = custom("X-Edit");
    let editable = custom_entry("X-Edit", r#"{"title":"Edit","type":"string"}"#)
        .can_set(CanSet::Partial)
        .build()
        .unwrap();
    assert_eq!(
        ResourceSet::partial(ResourceTarget::try_from(x).unwrap(), PartialUpdate::new())
            .check(&editable),
        Ok(())
    );
}

// M2-103 §11, §14.2: a Subscription needs `canSubscribe`.
#[test]
fn a_subscription_needs_can_subscribe() {
    let get = ResourceGet::new(ResourceTarget::try_from(StandardResource::ChannelList).unwrap());
    let entry = entry_of(StandardResource::ChannelList);
    assert!(matches!(
        get.check_subscribe(&entry),
        Err(RequestRefusedError::CannotSubscribe(_))
    ));
    let subscribable = ResourceEntry::standard(StandardResource::ChannelList)
        .can_subscribe(true)
        .build()
        .unwrap();
    assert_eq!(get.check_subscribe(&subscribable), Ok(()));
}

// M2-103 §8.3: a media type is declared by type and subtype; the parameters and the
// case of a request's media type do not make it another type.
/// Spec: m2-103/8.1#2
#[test]
fn a_media_type_is_matched_by_type_and_subtype() {
    let entry = custom_entry("X-Blob", r#"{"title":"Blob"}"#)
        .can_set(CanSet::Full)
        .media_types(vec![MediaType::OCTET_STREAM])
        .build()
        .unwrap();
    let set_of = |text: &str| {
        let binary = Binary::new(MediaType::new(text).unwrap(), vec![1]).unwrap();
        let data = data::Property::Untyped(UntypedData::binary(custom_name("X-Blob"), binary));
        ResourceSet::full(crate::testing::target(custom("X-Blob")), data).unwrap()
    };
    assert_eq!(
        set_of("Application/Octet-Stream; x=1").check(&entry),
        Ok(())
    );
    assert!(matches!(
        set_of("application/x-other; application/octet-stream").check(&entry),
        Err(RequestRefusedError::MediaTypeNotDeclared { .. })
    ));
    // What is written is the type as it was made.
    let (written, _) = blob_data("X-Blob", &[1]).to_wire();
    assert_eq!(written, Some(octets()));
    assert_eq!(data::Property::LocalOn(true).to_wire().0, None);
}
