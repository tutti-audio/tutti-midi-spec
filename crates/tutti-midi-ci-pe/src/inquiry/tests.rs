//! Tests of the request.

use crate::chunk::FlowControl;
use crate::encoding::Mutual;
use crate::header;
use crate::header::Change;
use crate::header::MediaType;
use crate::header::PartialUpdate;
use crate::initiator::InquiryError;
use crate::inquiry::ActionError;
use crate::inquiry::Get;
use crate::inquiry::RefusedError;
use crate::inquiry::Set;
use crate::inquiry::SetBody;
use crate::inquiry::Target;
use crate::property::NonJson;
use crate::property::OtherData;
use crate::resource::Defined;
use crate::resource::links;
use crate::resource::links::CustomRole;
use crate::resource::links::LinkRole;
use crate::resource::links::SelectorAction;
use crate::resource::links::SimpleAction;
use crate::resource::resource_list;
use crate::resource::resource_list::CanSet;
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
    let set = Set::try_from(&link).unwrap();
    assert_eq!(set.target().resource(), &custom("X-Copy"));
    let SetBody::Full(data) = set.body() else {
        panic!("not a full set");
    };
    assert_eq!(data.to_wire(), (None, br#""0_1_1""#.to_vec()));
}

// M2-103 §13.1.2 Table 76: the chosen entry's `selectedProperty` is the Property
// Data of a Set of the action Resource.
/// Spec: m2-103/13.1.2#8, m2-103/13.1.2#4
#[test]
fn a_selection_is_a_set_of_the_selected_property() {
    let data = property::Data::decode(Defined::ChannelList, &json(selector_channels())).unwrap();
    let property::Data::ChannelList(list) = data else {
        panic!("not ChannelList");
    };
    let link = &list.as_slice()[0].links[0];
    let chosen: header::Object = match json(r#"{"output":"LA","name":"Left Alt","selected":false}"#)
    {
        header::Json::Object(o) => o,
        _ => panic!("not an object"),
    };
    let set = Set::from_selection(link, &chosen).unwrap();
    assert_eq!(set.target().resource(), &custom("X-Output"));
    assert_eq!(set.target().res_id(), Some(&resource_id("ch1")));
    let SetBody::Full(data) = set.body() else {
        panic!("not a full set");
    };
    assert_eq!(data.to_wire(), (None, br#""LA""#.to_vec()));
    let lacking: header::Object = match json(r#"{"name":"Left Alt"}"#) {
        header::Json::Object(o) => o,
        _ => panic!("not an object"),
    };
    assert!(matches!(
        Set::from_selection(link, &lacking),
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
        ..links::Link::new(Defined::LocalOn)
    };
    let property::Data::ChannelList(list) =
        property::Data::decode(Defined::ChannelList, &json(selector_channels())).unwrap()
    else {
        panic!("not ChannelList");
    };
    let selector = list.as_slice()[0].links[0].clone();
    let chosen = match json(r#"{"output":"LA"}"#) {
        header::Json::Object(o) => o,
        _ => panic!("not an object"),
    };
    assert!(Set::try_from(&simple).is_ok());
    assert!(Set::from_selection(&selector, &chosen).is_ok());
    let other = |role| links::Link {
        role,
        ..links::Link::new(custom("X-Copy"))
    };
    let undeclared = [
        other(None),
        other(Some(LinkRole::Cluster)),
        other(Some(LinkRole::Custom(
            CustomRole::try_from("x-vendorRole").unwrap(),
        ))),
    ];
    for link in undeclared.iter().chain([&selector]) {
        assert_eq!(
            Set::try_from(link),
            Err(ActionError::NotThatAction("simpleAction")),
            "{link:?}"
        );
    }
    for link in undeclared.iter().chain([&simple]) {
        assert_eq!(
            Set::from_selection(link, &chosen),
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
        res_id: res_id.map(resource_id),
        role: Some(LinkRole::SimpleAction(SimpleAction {
            prop_data: json("[]"),
            confirmation: None,
        })),
        ..links::Link::new(Defined::ProgramList)
    };
    // ProgramList has entries, so its Set names one.
    let set = Set::try_from(&action(Some("general"))).unwrap();
    assert_eq!(set.target().res_id(), Some(&resource_id("general")));
    assert_eq!(
        Set::try_from(&action(None)),
        Err(ActionError::Refused(RefusedError::ResIdRequired(
            Defined::ProgramList.into()
        )))
    );
    // The selector's action Resource is filled the same way.
    let selector = |action_res_id: Option<&str>| links::Link {
        role: Some(LinkRole::SelectorAction(SelectorAction {
            action_resource: Defined::ProgramList.into(),
            action_res_id: action_res_id.map(resource_id),
            selected_property: crate::header::PropertyName::new("output").unwrap(),
        })),
        ..links::Link::new(custom("X-AudioOutList"))
    };
    let chosen = match json(r#"{"output":[]}"#) {
        header::Json::Object(o) => o,
        _ => panic!("not an object"),
    };
    let set = Set::from_selection(&selector(Some("ch1")), &chosen).unwrap();
    assert_eq!(set.target().res_id(), Some(&resource_id("ch1")));
    assert_eq!(
        Set::from_selection(&selector(None), &chosen),
        Err(ActionError::Refused(RefusedError::ResIdRequired(
            Defined::ProgramList.into()
        )))
    );
    // The list Resource's own `resId` is read from the Link as the Link has it.
    let property::Data::ChannelList(list) =
        property::Data::decode(Defined::ChannelList, &json(selector_channels())).unwrap()
    else {
        panic!("not ChannelList");
    };
    assert_eq!(list.as_slice()[0].links[0].res_id, Some(resource_id("ch1")));
}

// M2-103 §13.1.1: a simple action's `propData` is the data of its Resource.
#[test]
fn a_simple_action_with_data_of_another_type_is_a_data_fault() {
    let text = r#"[{"bankPC":[0,1,1],"title":"Piano","links":[
        {"resource":"LocalOn","propData":7,"role":"simpleAction","title":"on"}]}]"#;
    let data = property::Data::decode(Defined::ProgramList, &json(text)).unwrap();
    let property::Data::ProgramList(list) = &data else {
        panic!("not ProgramList");
    };
    assert!(matches!(
        Set::try_from(&list.as_slice()[0].links[0]),
        Err(ActionError::Data(_))
    ));
}

// M2-103 §8.5, §14.2: an entry that needs a `resId`, and a Resource that does not
// have entries, as targets of an inquiry.
/// Spec: m2-103/8.5#4
#[test]
fn a_target_has_a_res_id_when_the_resource_has_entries() {
    assert!(matches!(
        Target::try_from(Defined::ProgramList),
        Err(RefusedError::ResIdRequired(resource::Resource::Defined(
            Defined::ProgramList
        )))
    ));
    assert!(Target::entry(Defined::ProgramList, resource_id("general")).is_ok());
    assert!(matches!(
        Target::entry(Defined::LocalOn, resource_id("x")),
        Err(RefusedError::ResIdUnused(resource::Resource::Defined(
            Defined::LocalOn
        )))
    ));
    assert!(Target::try_from(Defined::LocalOn).is_ok());
    // A manufacturer Resource is either, as its entry says.
    assert!(Target::try_from(custom("X-A")).is_ok());
    assert!(Target::entry(custom("X-A"), resource_id("one")).is_ok());
}

// M2-103 §8.6.2: only a List Resource takes `offset` and `limit`.
/// Spec: m2-103/8.6.2#2
#[test]
fn only_a_list_resource_is_asked_for_a_page() {
    let page = header::Page {
        offset: 0,
        limit: NonZeroU32::new(5).unwrap(),
    };
    let target = Target::try_from(Defined::LocalOn).unwrap();
    assert!(matches!(
        Get::new(target)
            .with_page(page)
            .check_get(&entry_of(Defined::LocalOn)),
        Err(RefusedError::NotPaginable(_))
    ));
    let list = Target::entry(Defined::ProgramList, resource_id("g")).unwrap();
    assert_eq!(
        Get::new(list)
            .with_page(page)
            .check_get(&entry_of(Defined::ProgramList)),
        Ok(())
    );
}

// M2-103 §8.6.2: only a List Resource takes `offset` and `limit`, whether or not the
// peer's ResourceList is known yet.
/// Spec: m2-103/8.6.2#2
#[test]
fn a_page_of_a_non_list_resource_is_refused_before_the_resource_list_is_known() {
    let now = Instant::from_micros(0);
    let mut init = initiator::Initiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        initiator_settings(512),
        now,
        &mut Vec::new(),
    );
    let paged = Get::new(Target::try_from(Defined::LocalOn).unwrap()).with_page(header::Page {
        offset: 0,
        limit: NonZeroU32::new(5).unwrap(),
    });
    assert!(matches!(
        collected(|out| init.get(&paged, now, out)),
        Err(InquiryError::Refused(RefusedError::NotPaginable(_)))
    ));
    assert!(matches!(
        collected(|out| init.subscribe(&paged, now, out)),
        Err(InquiryError::Refused(RefusedError::NotPaginable(_)))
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
    let set = Set::partial(
        Target::try_from(custom("X-Part")).unwrap(),
        PartialUpdate::new(),
    );
    assert!(matches!(
        set.check(&entry),
        Err(RefusedError::MediaTypeNotDeclared { .. })
    ));
}

// M2-103 §10: a Set carries the data of the Resource it is for.
#[test]
fn a_set_carries_data_of_its_resource() {
    let target = Target::try_from(Defined::LocalOn).unwrap();
    assert!(Set::full(target.clone(), property::Data::LocalOn(true)).is_ok());
    assert_eq!(
        Set::full(target, property::Data::ExternalSync(true)).unwrap_err(),
        RefusedError::WrongResource {
            data: Defined::ExternalSync.into(),
            target: Defined::LocalOn.into(),
        }
    );
}

/// Spec: m2-103/7.2#2
// M2-103 §14.2, Table 79: a Get needs `canGet`, a `resId` where `requireResId` says,
// a page where `canPaginate` says, an encoding the entry lists, and Flow Control
// where `fcOnGet` says.
#[test]
fn a_get_is_checked_against_its_entry() {
    let page = header::Page {
        offset: 0,
        limit: NonZeroU32::new(2).unwrap(),
    };
    let channels = Get::new(Target::try_from(Defined::ChannelList).unwrap());
    let entry = entry_of(Defined::ChannelList);
    assert_eq!(channels.check_get(&entry), Ok(()));
    assert!(matches!(
        channels.clone().with_page(page).check_get(&entry),
        Err(RefusedError::CannotPaginate(_))
    ));
    assert!(matches!(
        channels
            .clone()
            .with_mutual_encoding(Mutual::Mcoded7)
            .check_get(&entry),
        Err(RefusedError::EncodingNotDeclared { .. })
    ));
    assert!(matches!(
        channels
            .clone()
            .with_flow_control(FlowControl::On)
            .check_get(&entry),
        Err(RefusedError::FlowControlNotDeclared(_))
    ));
    let rich = resource_list::Entry::standard(Defined::ChannelList)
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
        Get::new(Target::entry(Defined::ProgramList, resource_id("g")).unwrap()).with_page(page);
    assert_eq!(programs.check_get(&entry_of(Defined::ProgramList)), Ok(()));
    assert!(matches!(
        Get::new(Target::try_from(custom("X-A")).unwrap()).check_get(
            &custom_entry("X-A", r#"{"title":"A","type":"string"}"#)
                .require_res_id(true)
                .build()
                .unwrap()
        ),
        Err(RefusedError::ResIdRequired(_))
    ));
    // An entry that does not require a resId refuses an inquiry that names one.
    assert!(matches!(
        Get::new(Target::entry(custom("X-A"), resource_id("a")).unwrap()).check_get(
            &custom_entry("X-A", r#"{"title":"A","type":"string"}"#)
                .build()
                .unwrap()
        ),
        Err(RefusedError::ResIdUnused(_))
    ));
}

// M2-103 §10: a Full Set needs `canSet` of `full` or `partial`, and a Partial Set
// needs `partial`.
/// Spec: m2-103/10#3, m2-103/10#9
#[test]
fn a_set_is_checked_against_its_entry() {
    let target = Target::try_from(Defined::LocalOn).unwrap();
    let full = Set::full(target.clone(), property::Data::LocalOn(true)).unwrap();
    let partial = Set::partial(target, PartialUpdate::new());
    let local_on = entry_of(Defined::LocalOn);
    assert_eq!(full.check(&local_on), Ok(()));
    assert!(matches!(
        partial.check(&local_on),
        Err(RefusedError::CannotSet {
            scope: Change::Partial(()),
            ..
        })
    ));
    let read_only = Set::full(
        Target::try_from(Defined::ChannelMode).unwrap(),
        property::Data::ChannelMode(channel_mode::Mode::OmniOffPoly),
    )
    .unwrap();
    assert!(matches!(
        read_only.check(&entry_of(Defined::ChannelMode)),
        Err(RefusedError::CannotSet {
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
        Set::partial(Target::try_from(x).unwrap(), PartialUpdate::new()).check(&editable),
        Ok(())
    );
}

// M2-103 §11, §14.2: a Subscription needs `canSubscribe`.
#[test]
fn a_subscription_needs_can_subscribe() {
    let get = Get::new(Target::try_from(Defined::ChannelList).unwrap());
    let entry = entry_of(Defined::ChannelList);
    assert!(matches!(
        get.check_subscribe(&entry),
        Err(RefusedError::CannotSubscribe(_))
    ));
    let subscribable = resource_list::Entry::standard(Defined::ChannelList)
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
        let binary = NonJson::new(MediaType::new(text).unwrap(), vec![1]).unwrap();
        let data = property::Data::Other(OtherData::binary(custom_name("X-Blob"), binary));
        Set::full(crate::testing::target(custom("X-Blob")), data).unwrap()
    };
    assert_eq!(
        set_of("Application/Octet-Stream; x=1").check(&entry),
        Ok(())
    );
    assert!(matches!(
        set_of("application/x-other; application/octet-stream").check(&entry),
        Err(RefusedError::MediaTypeNotDeclared { .. })
    ));
    // What is written is the type as it was made.
    let (written, _) = blob_data("X-Blob", &[1]).to_wire();
    assert_eq!(written, Some(octets()));
    assert_eq!(property::Data::LocalOn(true).to_wire().0, None);
}
