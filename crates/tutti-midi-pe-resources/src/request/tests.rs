//! Tests of the request.

use crate::testing::*;
use crate::*;
use std::num::NonZeroU32;
use tutti_midi_ci::MediaType;
use tutti_midi_ci::Muid;
use tutti_midi_ci::PartialUpdate;
use tutti_midi_ci::PeEncoding;
use tutti_midi_ci::PeJson;
use tutti_midi_ci::PeObject;
use tutti_midi_ci::PePage;
use tutti_midi_ci::PeSetScope;
use tutti_midi_ci::testing::OURS;
use tutti_midi_ci::testing::PEER;
use tutti_midi_test_support::collected;
use web_time::Instant;

// M2-103 §13.1.1 Table 69: a ProgramList entry with `simpleAction` Links, each with
// its `propData`.
#[test]
fn a_simple_action_link_reads_table_69() {
    let text = r#"[{"bankPC":[0,1,1],"title":"Piano","links":[
        {"resource":"X-Copy","propData":"0_1_1","role":"simpleAction","title":"copy"},
        {"resource":"X-Paste","propData":"0_1_1","role":"simpleAction","title":"paste",
         "confirmMsg":"Paste over Piano?","confirmType":"yesno","confirmIcon":"warning"}]}]"#;
    let data = PeData::decode(StandardResource::ProgramList, &json(text)).unwrap();
    let PeData::ProgramList(list) = &data else {
        panic!("not ProgramList");
    };
    let links = &list.as_slice()[0].links;
    let Some(LinkRole::Simple(copy)) = &links[0].role else {
        panic!("not simple");
    };
    assert_eq!(copy.prop_data, PeJson::String("0_1_1".to_owned()));
    assert!(copy.confirmation.is_none());
    let Some(LinkRole::Simple(paste)) = &links[1].role else {
        panic!("not simple");
    };
    let confirmation = paste.confirmation.as_ref().unwrap();
    assert_eq!(confirmation.kind, Some(ConfirmType::YesNo));
    assert_eq!(confirmation.icon, Some(ConfirmIcon::Warning));
    assert_eq!(data.to_json(), Some(json(text)));
}

// M2-103 §13.1.1 Table 70: the button Sets the Resource of the Link with the `propData`.
/// Spec: m2-103/13.1.1#2
#[test]
fn a_simple_action_is_a_set_of_its_prop_data() {
    let link = PeLink {
        role: Some(LinkRole::Simple(SimpleAction {
            prop_data: PeJson::String("0_1_1".to_owned()),
            confirmation: None,
        })),
        ..PeLink::new(custom("X-Copy"))
    };
    let set = ResourceSet::try_from(&link).unwrap();
    assert_eq!(set.target().resource(), &custom("X-Copy"));
    let SetBody::Full(data) = set.body() else {
        panic!("not a full set");
    };
    assert_eq!(data.to_wire(), (None, br#""0_1_1""#.to_vec()));
}

// M2-103 §13.1.1 Table 68: `propData` is required of a `simpleAction`; the question
// of a confirmation needs its message.
#[test]
fn a_simple_action_requires_its_properties() {
    let entry = |link: &str| format!(r#"[{{"title":"T","channel":1,"links":[{link}]}}]"#);
    let good = r#"{"resource":"X-A","role":"simpleAction","propData":1}"#;
    assert!(PeData::decode(StandardResource::ChannelList, &json(&entry(good))).is_ok());
    for bad in [
        r#"{"resource":"X-A","role":"simpleAction"}"#,
        r#"{"resource":"X-A","role":"simpleAction","propData":1,"confirmType":"yesno"}"#,
        r#"{"resource":"X-A","role":"simpleAction","propData":1,"confirmMsg":"?","confirmType":"maybe"}"#,
        r#"{"resource":"X-A","role":"simpleAction","propData":1,"confirmMsg":"?","confirmIcon":"star"}"#,
    ] {
        assert!(
            PeData::decode(StandardResource::ChannelList, &json(&entry(bad))).is_err(),
            "{bad}"
        );
    }
}

fn selector_channels() -> &'static str {
    r#"[{"channel":1,"bankPC":[0,1,120],"title":"Piano","links":[
        {"resource":"X-AudioOutList","resId":"ch1","role":"selectorAction","title":"Stereo Main",
         "selectedProperty":"output","actionResource":"X-Output","actionResId":"ch1"}]}]"#
}

// M2-103 §13.1.2 Table 73: a ChannelList with a `selectorAction` Link.
/// Spec: m2-103/13.1.2#2
#[test]
fn a_selector_action_link_reads_table_73() {
    let data = PeData::decode(StandardResource::ChannelList, &json(selector_channels())).unwrap();
    let PeData::ChannelList(list) = &data else {
        panic!("not ChannelList");
    };
    let link = &list.as_slice()[0].links[0];
    let Some(LinkRole::Selector(action)) = &link.role else {
        panic!("not a selector");
    };
    assert_eq!(link.resource, custom("X-AudioOutList"));
    assert_eq!(action.action_resource, custom("X-Output"));
    assert_eq!(action.action_res_id, Some(id("ch1")));
    assert_eq!(action.selected_property.as_str(), "output");
    assert_eq!(data.to_json(), Some(json(selector_channels())));
}

// M2-103 §13.1.2 Table 76: the chosen entry's `selectedProperty` is the Property
// Data of a Set of the action Resource.
/// Spec: m2-103/13.1.2#8
#[test]
fn a_selection_is_a_set_of_the_selected_property() {
    let data = PeData::decode(StandardResource::ChannelList, &json(selector_channels())).unwrap();
    let PeData::ChannelList(list) = data else {
        panic!("not ChannelList");
    };
    let link = &list.as_slice()[0].links[0];
    let chosen: PeObject = match json(r#"{"output":"LA","name":"Left Alt","selected":false}"#) {
        PeJson::Object(o) => o,
        _ => panic!("not an object"),
    };
    let set = ResourceSet::from_selection(link, &chosen).unwrap();
    assert_eq!(set.target().resource(), &custom("X-Output"));
    assert_eq!(set.target().res_id(), Some(&id("ch1")));
    let SetBody::Full(data) = set.body() else {
        panic!("not a full set");
    };
    assert_eq!(data.to_wire(), (None, br#""LA""#.to_vec()));
    let lacking: PeObject = match json(r#"{"name":"Left Alt"}"#) {
        PeJson::Object(o) => o,
        _ => panic!("not an object"),
    };
    assert!(matches!(
        ResourceSet::from_selection(link, &lacking),
        Err(ActionError::NoSelectedProperty(_))
    ));
}

// M2-103 Table 72: `actionResource` and `selectedProperty` are required of a
// `selectorAction`.
#[test]
fn a_selector_action_requires_its_properties() {
    let entry = |link: &str| format!(r#"[{{"title":"T","channel":1,"links":[{link}]}}]"#);
    for bad in [
        r#"{"resource":"X-L","role":"selectorAction","selectedProperty":"output"}"#,
        r#"{"resource":"X-L","role":"selectorAction","actionResource":"X-O"}"#,
        r#"{"resource":"X-L","role":"selectorAction","actionResource":"X-O","selectedProperty":"not a name"}"#,
    ] {
        assert!(
            PeData::decode(StandardResource::ChannelList, &json(&entry(bad))).is_err(),
            "{bad}"
        );
    }
}

// M2-103 §13 Table 64: any other role is kept by its name, of at most 32
// characters, the manufacturer's `x-` roles among them.
/// Spec: m2-103/13#4
#[test]
fn another_role_is_kept_by_name() {
    let entry = |role: &str| {
        format!(r#"[{{"title":"T","channel":1,"links":[{{"resource":"X-A","role":"{role}"}}]}}]"#)
    };
    let text = entry("x-vendorRole");
    let PeData::ChannelList(list) =
        PeData::decode(StandardResource::ChannelList, &json(&text)).unwrap()
    else {
        panic!("not ChannelList");
    };
    assert!(
        matches!(&list.as_slice()[0].links[0].role, Some(LinkRole::Other(n)) if n.as_str() == "x-vendorRole")
    );
    assert!(
        PeData::decode(
            StandardResource::ChannelList,
            &json(&entry(&"r".repeat(33)))
        )
        .is_err()
    );
}

// M2-103 §13.1: an Initiator makes an action only of a role the Link declares: a
// Link with no role, with another role or with the other action's cannot be made
// into the Set of either.
/// Spec: m2-103/13.1#5
#[test]
fn an_action_is_made_only_of_the_role_the_link_declares() {
    let simple = PeLink {
        role: Some(LinkRole::Simple(SimpleAction {
            prop_data: PeJson::Bool(true),
            confirmation: None,
        })),
        ..PeLink::new(StandardResource::LocalOn)
    };
    let PeData::ChannelList(list) =
        PeData::decode(StandardResource::ChannelList, &json(selector_channels())).unwrap()
    else {
        panic!("not ChannelList");
    };
    let selector = list.as_slice()[0].links[0].clone();
    let chosen = match json(r#"{"output":"LA"}"#) {
        PeJson::Object(o) => o,
        _ => panic!("not an object"),
    };
    assert!(ResourceSet::try_from(&simple).is_ok());
    assert!(ResourceSet::from_selection(&selector, &chosen).is_ok());
    let other = |role| PeLink {
        role,
        ..PeLink::new(custom("X-Copy"))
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
    let action = |res_id: Option<&str>| PeLink {
        res_id: res_id.map(id),
        role: Some(LinkRole::Simple(SimpleAction {
            prop_data: json("[]"),
            confirmation: None,
        })),
        ..PeLink::new(StandardResource::ProgramList)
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
    let selector = |action_res_id: Option<&str>| PeLink {
        role: Some(LinkRole::Selector(SelectorAction {
            action_resource: StandardResource::ProgramList.into(),
            action_res_id: action_res_id.map(id),
            selected_property: tutti_midi_ci::PropertyName::new("output").unwrap(),
        })),
        ..PeLink::new(custom("X-AudioOutList"))
    };
    let chosen = match json(r#"{"output":[]}"#) {
        PeJson::Object(o) => o,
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
    let PeData::ChannelList(list) =
        PeData::decode(StandardResource::ChannelList, &json(selector_channels())).unwrap()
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
    let data = PeData::decode(StandardResource::ProgramList, &json(text)).unwrap();
    let PeData::ProgramList(list) = &data else {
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
        Err(RequestRefusedError::ResIdRequired(PeResource::Standard(
            StandardResource::ProgramList
        )))
    ));
    assert!(ResourceTarget::entry(StandardResource::ProgramList, id("general")).is_ok());
    assert!(matches!(
        ResourceTarget::entry(StandardResource::LocalOn, id("x")),
        Err(RequestRefusedError::ResIdUnused(PeResource::Standard(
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
    let page = PePage {
        offset: 0,
        limit: NonZeroU32::new(5).unwrap(),
    };
    let target = ResourceTarget::try_from(StandardResource::LocalOn).unwrap();
    assert!(matches!(
        ResourceGet::new(target)
            .paged(page)
            .check_get(&entry_of(StandardResource::LocalOn)),
        Err(RequestRefusedError::NotPaginable(_))
    ));
    let list = ResourceTarget::entry(StandardResource::ProgramList, id("g")).unwrap();
    assert_eq!(
        ResourceGet::new(list)
            .paged(page)
            .check_get(&entry_of(StandardResource::ProgramList)),
        Ok(())
    );
}

// M2-103 §8.6.2: only a List Resource takes `offset` and `limit`, whether or not the
// peer's ResourceList is known yet.
/// Spec: m2-103/8.6.2#2
#[test]
fn a_page_of_a_non_list_resource_is_refused_before_the_resource_list_is_known() {
    let now = Instant::now();
    let mut init = ResourceInitiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        initiator_settings(512),
        now,
        &mut Vec::new(),
    );
    let paged = ResourceGet::new(ResourceTarget::try_from(StandardResource::LocalOn).unwrap())
        .paged(PePage {
            offset: 0,
            limit: NonZeroU32::new(5).unwrap(),
        });
    assert!(matches!(
        collected(|out| init.get(&paged, now, out)),
        Err(CallError::Refused(RequestRefusedError::NotPaginable(_)))
    ));
    assert!(matches!(
        collected(|out| init.subscribe(&paged, now, out)),
        Err(CallError::Refused(RequestRefusedError::NotPaginable(_)))
    ));
}

// M2-103 §14: ResourceList has no entry of its own, so it declares no pagination, no
// Flow Control, no Set and no Subscription, and an Initiator that does not know the
// peer's ResourceList yet refuses what the Responder refuses with 400, 406 and 405.
#[test]
fn the_initiator_refuses_resource_list_what_it_does_not_declare() {
    let now = Instant::now();
    let mut init = ResourceInitiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        initiator_settings(512),
        now,
        &mut Vec::new(),
    );
    let target = || ResourceTarget::try_from(StandardResource::ResourceList).unwrap();
    let page = PePage {
        offset: 0,
        limit: NonZeroU32::new(5).unwrap(),
    };
    assert!(matches!(
        collected(|out| init.get(&ResourceGet::new(target()).paged(page), now, out)),
        Err(CallError::Refused(
            RequestRefusedError::NotDeclaredPaginable(_)
        ))
    ));
    assert!(matches!(
        collected(|out| init.get(&ResourceGet::new(target()).flow_controlled(), now, out)),
        Err(CallError::Refused(
            RequestRefusedError::FlowControlNotDeclared(_)
        ))
    ));
    assert!(matches!(
        collected(|out| init.subscribe(&ResourceGet::new(target()), now, out)),
        Err(CallError::Refused(RequestRefusedError::CannotSubscribe(_)))
    ));
    let set = ResourceSet::full(target(), PeData::ResourceList(PeResourceList::new())).unwrap();
    assert!(matches!(
        collected(|out| init.set(&set, now, out)),
        Err(CallError::Refused(RequestRefusedError::CannotSet { .. }))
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
    assert!(ResourceSet::full(target.clone(), PeData::LocalOn(true)).is_ok());
    assert_eq!(
        ResourceSet::full(target, PeData::ExternalSync(true)).unwrap_err(),
        RequestRefusedError::DataOfAnotherResource {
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
    let page = PePage {
        offset: 0,
        limit: NonZeroU32::new(2).unwrap(),
    };
    let channels =
        ResourceGet::new(ResourceTarget::try_from(StandardResource::ChannelList).unwrap());
    let entry = entry_of(StandardResource::ChannelList);
    assert_eq!(channels.check_get(&entry), Ok(()));
    assert!(matches!(
        channels.clone().paged(page).check_get(&entry),
        Err(RequestRefusedError::NotDeclaredPaginable(_))
    ));
    assert!(matches!(
        channels
            .clone()
            .encoded(PeEncoding::Mcoded7)
            .check_get(&entry),
        Err(RequestRefusedError::EncodingNotDeclared { .. })
    ));
    assert!(matches!(
        channels.clone().flow_controlled().check_get(&entry),
        Err(RequestRefusedError::FlowControlNotDeclared(_))
    ));
    let rich = ResourceEntry::standard(StandardResource::ChannelList)
        .encodings(vec![PeEncoding::Ascii, PeEncoding::Mcoded7])
        .fc_on_get(true)
        .build()
        .unwrap();
    assert_eq!(
        channels
            .clone()
            .encoded(PeEncoding::Mcoded7)
            .check_get(&rich),
        Ok(())
    );
    assert_eq!(channels.flow_controlled().check_get(&rich), Ok(()));
    // ProgramList paginates by default, and wants its resId.
    let programs =
        ResourceGet::new(ResourceTarget::entry(StandardResource::ProgramList, id("g")).unwrap())
            .paged(page);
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
        Err(RequestRefusedError::ResIdDisagrees { .. })
    ));
}

// M2-103 §10: a Full Set needs `canSet` of `full` or `partial`, and a Partial Set
// needs `partial`.
/// Spec: m2-103/10#3, m2-103/10#9
#[test]
fn a_set_is_checked_against_its_entry() {
    let target = ResourceTarget::try_from(StandardResource::LocalOn).unwrap();
    let full = ResourceSet::full(target.clone(), PeData::LocalOn(true)).unwrap();
    let partial = ResourceSet::partial(target, PartialUpdate::new());
    let local_on = entry_of(StandardResource::LocalOn);
    assert_eq!(full.check(&local_on), Ok(()));
    assert!(matches!(
        partial.check(&local_on),
        Err(RequestRefusedError::CannotSet {
            scope: PeSetScope::Partial,
            ..
        })
    ));
    let read_only = ResourceSet::full(
        ResourceTarget::try_from(StandardResource::ChannelMode).unwrap(),
        PeData::ChannelMode(PeMidiMode::OmniOffPoly),
    )
    .unwrap();
    assert!(matches!(
        read_only.check(&entry_of(StandardResource::ChannelMode)),
        Err(RequestRefusedError::CannotSet {
            scope: PeSetScope::Whole,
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

// M2-103 §8.5: a Resource with entries has one entry for each `resId`: data put under
// a `resId` held already replaces it, and other `resId`s keep theirs.
/// Spec: m2-103/8.5#3
#[test]
fn a_store_keeps_one_entry_for_each_res_id() {
    let mut store = ResourceStore::new();
    store.declare(entry_of(StandardResource::ProgramList));
    let target =
        |name: &str| ResourceTarget::entry(StandardResource::ProgramList, id(name)).unwrap();
    store.put(Some(id("a")), programs(1)).unwrap();
    store.put(Some(id("b")), programs(2)).unwrap();
    store.put(Some(id("a")), programs(3)).unwrap();
    assert_eq!(store.get(&target("a")), Some(&programs(3)));
    assert_eq!(store.get(&target("b")), Some(&programs(2)));
    assert_eq!(store.get(&target("c")), None);
}
