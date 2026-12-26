//! StateList and State (M2-111). Each test names the property of the spec it holds.

use crate::initiator::InquiryError;
use crate::initiator::InquiryId;
use crate::property::InvalidValueError;
use crate::resource::Defined;
use crate::resource::list::EntryList;
use crate::resource::resource_list;
use crate::resource::resource_list::CanSet;
use crate::resource::state::Arrival;
use crate::resource::state::CommonStateId;
use crate::resource::state::GetStateError;
use crate::resource::state::RefusedAt;
use crate::resource::state::RestoreError;
use crate::resource::state::SavedState;
use crate::resource::state::StateCheck;
use crate::resource::state::StateDevice;
use crate::resource::state::StateDeviceError;
use crate::resource::state::StateId;
use crate::resource::state::StateRev;
use crate::resource::state::StateSize;
use crate::resource::state::StateStamp;
use crate::resource::state::UnixSeconds;
use crate::testing::chunk_of;

use crate::resource::state::Body;
use crate::resource::state::Entry;
use crate::transaction::TransactionError;
use std::num::NonZeroU32;
use tutti_midi_ci::management;
use tutti_midi_testing::collected;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tutti_midi1::sysex::ManufacturerId;
use tutti_midi1::{U7, U14};

use tutti_midi1::{device_inquiry::IdentityReply, device_inquiry::SoftwareRevisionLevel};

use crate::encoding::BodyLimit;
use crate::encoding::Mutual;
use crate::header::Change;
use crate::header::Extra;
use crate::header::{self, MediaType, PropertyName};
use crate::status;
use crate::status::Signal;
use crate::testing::{Link, octets, target};
use crate::*;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::property_exchange::MessageKind;
use tutti_midi_ci::property_exchange::Role;

fn json(text: &str) -> header::Json {
    header::Json::try_from(text.as_bytes()).unwrap()
}

fn state_id(text: &str) -> StateId {
    StateId::new(text).unwrap()
}

fn text(t: &str) -> property::Text {
    property::Text::new(t).unwrap()
}

/// The device the states of these tests come from: manufacturer 7D, family 0,
/// model 48, version 1.0.
fn device() -> IdentityReply {
    IdentityReply {
        manufacturer: ManufacturerId::try_from([
            U7::new(0x7D).unwrap(),
            U7::new(0).unwrap(),
            U7::new(0).unwrap(),
        ])
        .unwrap(),
        family_code: U14::from_le_bytes([0, 0]).unwrap(),
        family_member_code: U14::from_le_bytes([48, 0]).unwrap(),
        software_revision_level: SoftwareRevisionLevel::from([
            U7::new(0).unwrap(),
            U7::new(0).unwrap(),
            U7::new(1).unwrap(),
            U7::new(0).unwrap(),
        ]),
    }
}

fn other_version() -> IdentityReply {
    IdentityReply {
        software_revision_level: SoftwareRevisionLevel::from([
            U7::new(0).unwrap(),
            U7::new(0).unwrap(),
            U7::new(2).unwrap(),
            U7::new(0).unwrap(),
        ]),
        ..device()
    }
}

/// `len` bytes, the top bit of some set.
fn bytes(len: usize) -> Vec<u8> {
    (0..len).map(|n| (n * 13 % 256) as u8).collect()
}

fn stored(len: usize) -> Body {
    Body::octet_stream(bytes(len))
        .with_state_rev(StateRev::from("buui890adj"))
        .with_timestamp(UnixSeconds::new(1_586_786_400).unwrap())
}

fn store_with(states: &[(&str, Body)]) -> store::Store {
    let mut store = crate::testing::empty_store();
    store.declare_states();
    for (id, state) in states {
        let entry = Entry::new(state_id(id), text(id));
        store.put_state(entry, state.clone()).unwrap();
    }
    store
}

/// Gets the state `id` the way an Initiator with no size in hand does.
fn fetch(link: &mut Link, id: &str, limit: usize) -> InquiryId {
    let entry = Entry::new(state_id(id), text(id));
    let (call, actions) = collected(|out| {
        link.init
            .get_state(&entry, BodyLimit::new(limit).unwrap(), link.now, out)
    })
    .unwrap();
    link.run(actions, Vec::new());
    call
}

fn page() -> NonZeroU32 {
    NonZeroU32::new(8).unwrap()
}

// M2-111 §2.3 and its example: the list's properties read, and written back
// as they came.
#[test]
fn a_state_list_entry_has_the_properties_of_table_3() {
    let text = r#"[{"title":"User Programs","stateId":"userPrograms","stateRev":"ahd822nkdla","timestamp":1583330400,"description":"all","size":300}]"#;
    let lower = text.to_owned();
    let property::Data::StateList(list) =
        property::Data::decode(Defined::StateList, &json(&lower)).unwrap()
    else {
        panic!("not a StateList");
    };
    let entry = &list.as_slice()[0];
    assert_eq!(entry.title.as_str(), "User Programs");
    assert_eq!(entry.state_id.as_str(), "userPrograms");
    assert_eq!(entry.state_rev.as_ref().unwrap().as_str(), "ahd822nkdla");
    assert_eq!(entry.timestamp.unwrap().get(), 1_583_330_400);
    assert_eq!(entry.size.unwrap().get(), 300);
    assert_eq!(property::Data::StateList(list).to_json(), Ok(json(&lower)));
}

// M2-111 §2.3: the reply the spec gives, with three States, is read and written back
// as it came.
#[test]
fn the_state_list_of_the_spec_example_round_trips() {
    let text = r#"[
        {"title":"User Programs","stateId":"userPrograms","stateRev":"ahd822nkdla","timestamp":1583330400,"description":"This is all of the User Programs","size":300},
        {"title":"Samples","stateId":"samples","stateRev":"dj8293n3289","timestamp":1579701600,"description":"A complete snapshot of all the Samples","size":2056789},
        {"title":"Buffer","stateId":"buffer","stateRev":"adoi234dvd","timestamp":1580652000,"description":"This is the current buffer RAM Memory","size":4456953}]"#;
    let data = property::Data::decode(Defined::StateList, &json(text)).unwrap();
    let property::Data::StateList(list) = &data else {
        panic!("not a StateList");
    };
    assert_eq!(list.as_slice().len(), 3);
    assert_eq!(list.as_slice()[1].size.unwrap().get(), 2_056_789);
    assert_eq!(data.to_json(), Ok(json(text)));
}

// M2-111 §2.3: `title` and `stateId` are required, the rest optional.
#[test]
fn a_state_list_entry_requires_title_and_state_id() {
    let decode = |t: &str| property::Data::decode(Defined::StateList, &json(t));
    assert!(decode(r#"[{"title":"A","stateId":"a"}]"#).is_ok());
    for bad in [r#"[{"stateId":"a"}]"#, r#"[{"title":"A"}]"#] {
        let error = decode(bad).unwrap_err();
        assert_eq!(error.fault, property::ValueError::Missing, "{bad}");
    }
}

// M2-111 §2.3 and Appendix A: a stateId is 1 to 36 letters, digits and `_`; the
// spec's own ids have capitals.
#[test]
fn a_state_id_is_36_of_letters_digits_and_underscore() {
    assert!(StateId::new("full_state_2").is_some());
    assert!(StateId::new("fullState").is_some());
    assert!(StateId::new(&"a".repeat(36)).is_some());
    for bad in ["", "a-b", "a b", "é", &"a".repeat(37)] {
        assert!(StateId::new(bad).is_none(), "{bad:?}");
    }
    let error = property::Data::decode(
        Defined::StateList,
        &json(r#"[{"title":"A","stateId":"B-d"}]"#),
    )
    .unwrap_err();
    assert!(matches!(
        error.fault,
        property::ValueError::NotValid(InvalidValueError::Text(
            header::TextError::Character { .. }
        ))
    ));
}

// M2-111 §2.3: `timestamp` and `size` are integers, never below zero.
#[test]
fn a_state_list_entry_refuses_a_negative_time_and_size() {
    for bad in [
        r#"[{"title":"A","stateId":"a","timestamp":-1}]"#,
        r#"[{"title":"A","stateId":"a","size":-5}]"#,
        r#"[{"title":"A","stateId":"a","size":"big"}]"#,
    ] {
        assert!(
            property::Data::decode(Defined::StateList, &json(bad)).is_err(),
            "{bad}"
        );
    }
}

// M2-111 Appendix A: the suggested ids are valid state ids, and each is found again.
#[test]
fn the_suggested_state_ids_are_state_ids() {
    for state in [
        CommonStateId::FullState,
        CommonStateId::AllNonSystem,
        CommonStateId::Buffer,
        CommonStateId::System,
        CommonStateId::Programs,
        CommonStateId::Sequences,
        CommonStateId::Arpeggios,
        CommonStateId::Samples,
        CommonStateId::Effects,
    ] {
        assert!(StateId::new(state.as_str()).is_some());
        let named = CommonStateId::new(state.as_str());
        assert_eq!(named, Some(state));
    }
    assert_eq!(CommonStateId::Buffer.as_str(), "buffer");
    assert_eq!(CommonStateId::new("elsewhere"), None);
}

// M2-111 §2.4, §3.4: StateList is a List Resource that is read only, does not
// paginate and takes no resId; State is got and set whole, with a resId, and is
// not subscribed to.
#[test]
fn the_resources_have_the_defaults_of_the_entries() {
    let list = Defined::StateList.defaults();
    assert!(list.can_get && !list.can_subscribe && !list.can_paginate && !list.require_res_id);
    assert_eq!(list.can_set, CanSet::None);
    assert!(Defined::StateList.is_list());
    assert!(!Defined::StateList.requires_res_id());

    let state = Defined::State.defaults();
    assert!(state.can_get && !state.can_subscribe && state.require_res_id);
    assert_eq!(state.can_set, CanSet::Full);
    assert!(!Defined::State.is_list());
    assert!(Defined::State.requires_res_id());
}

// M2-111 §3.4: the entry of State lists Mcoded7 and `application/octet-stream`.
#[test]
fn the_state_entry_lists_mcoded7_and_octet_stream() {
    let entry = resource_list::Entry::device_state();
    assert_eq!(entry.encodings(), &[Mutual::Mcoded7]);
    assert_eq!(entry.media_types(), vec![octets()]);
    assert_eq!(entry.can_set(), CanSet::Full);
    assert!(entry.require_res_id() && entry.can_get() && !entry.can_subscribe());
    // The spec's fixed properties stay fixed.
    assert!(
        resource_list::Entry::from_json(&json(r#"{"resource":"State","canSet":"partial"}"#))
            .is_err()
    );
    assert!(
        resource_list::Entry::from_json(&json(r#"{"resource":"State","requireResId":false}"#))
            .is_err()
    );
}

// M2-111 §2.2, §3.2, §3.3: list the states, get one, and set it back; the body is
// 3000 bytes under Flow Control so it takes many chunks each way.
/// Spec: m2-111/2.1#1, m2-111/2.2#1, m2-111/2.3#1, m2-111/3.1#1, m2-111/3.2#1, m2-111/1.1.1#1,
/// m2-111/1.3#2
#[test]
fn a_state_is_listed_fetched_and_restored_over_many_chunks() {
    let original = stored(3000);
    let mut store = store_with(&[("buffer", original.clone()), ("system", stored(40))]);
    store
        .declare(
            resource_list::Entry::device_state_builder()
                .fc_on_get(true)
                .fc_on_set(true)
                .build()
                .unwrap(),
        )
        .unwrap();
    let mut link = Link::new(store, 256);

    let made = collected(|out| link.init.list_states(page(), link.now, out));
    let call = link.inquiry(made);
    let Ok(property::Data::StateList(list)) = link.got(call) else {
        panic!("{:?}", link.events);
    };
    assert_eq!(list.as_slice().len(), 2);
    let buffer = list.entry(&state_id("buffer")).unwrap();
    assert_eq!(buffer.size.unwrap().get(), 3000);
    assert_eq!(buffer.state_rev.as_ref().unwrap().as_str(), "buui890adj");

    let call = fetch(&mut link, "buffer", 1 << 20);
    let Ok(property::Data::State(got)) = link.got(call) else {
        panic!("{:?}", link.events);
    };
    assert_eq!(got, original);
    let chunks_to_initiator = chunks(&link, false, MessageKind::GET_REPLY);
    assert!(chunks_to_initiator > 10, "{chunks_to_initiator} chunks");

    // The responder's copy is changed, then the Initiator restores what it saved.
    let saved = SavedState::new(device(), state_id("buffer"), got);
    let changed = Body::octet_stream(bytes(50));
    collected(|out| {
        link.responder.full(
            &mut link.store,
            &inquiry::Target::entry(Defined::State, state_id("buffer").resource_id()).unwrap(),
            property::Data::State(changed.clone()),
            link.now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    let (call, actions) =
        collected(|out| link.init.restore_state(&saved, &device(), link.now, out)).unwrap();
    link.run(actions, Vec::new());
    assert_eq!(link.set_result(call), Ok(status::Code::Ok));
    let chunks_to_responder = chunks(&link, true, MessageKind::SET_INQUIRY);
    assert!(chunks_to_responder > 10, "{chunks_to_responder} chunks");
    let kept = link
        .store
        .get(&inquiry::Target::entry(Defined::State, state_id("buffer").resource_id()).unwrap())
        .unwrap()
        .clone();
    let property::Data::State(kept) = kept else {
        panic!("not a State");
    };
    assert_eq!(kept.to_wire(), original.to_wire());
    assert!(matches!(
        link.answered.last(),
        Some(responder::Event::Set {
            how: Change::Full(()),
            ..
        })
    ));
}

fn chunks(link: &Link, to_responder: bool, kind: MessageKind) -> usize {
    link.wire
        .iter()
        .filter(|(destination, message)| {
            *destination == to_responder
                && matches!(
                    chunk_of(message),
                    Some((k, _))if k == kind
                )
        })
        .count()
}

// M2-111 §3.2: the reply to a Get of State names the media type and carries the
// state's revision and time in its header.
/// Spec: m2-111/3.1.1#1, m2-111/3.1.1#2
#[test]
fn the_reply_header_carries_the_media_type_state_rev_and_timestamp() {
    let mut link = Link::new(store_with(&[("buffer", stored(10))]), 4096);
    fetch(&mut link, "buffer", 1 << 20);
    let reply = link
        .wire
        .iter()
        .find_map(|(destination, message)| match chunk_of(message) {
            Some((kind, chunk))
                if !*destination
                    && kind == MessageKind::GET_REPLY
                    && !chunk.header_data().is_empty() =>
            {
                match header::Data::try_from(chunk.header_data()) {
                    Ok(header::Data::Reply(reply)) if reply.media_type.is_some() => Some(reply),
                    _ => None,
                }
            }
            _ => None,
        })
        .expect("a State reply");
    assert_eq!(reply.media_type, Some(octets()));
    assert_eq!(
        reply.extra.get("stateRev"),
        Some(&header::Json::from("buui890adj"))
    );
    assert_eq!(
        reply.extra.get("timestamp"),
        Some(&header::Json::Integer(1_586_786_400))
    );
}

// M2-111 §3.1.1: a reply whose `timestamp` is no time is not a state.
#[test]
fn a_reply_header_with_a_bad_timestamp_is_refused() {
    let mut extra = Extra::default();
    extra
        .insert(
            PropertyName::new("timestamp").unwrap(),
            header::Json::from("noon"),
        )
        .unwrap();
    let error = Body::octet_stream(vec![1]).read_header(&extra).unwrap_err();
    assert_eq!(error.place.what(), "State");
    assert_eq!(error.place.at_property(), Some("timestamp"));
    assert_eq!(error.place.to_string(), "State.timestamp");
    let mut extra = Extra::default();
    extra
        .insert(
            PropertyName::new("timestamp").unwrap(),
            header::Json::Integer(-3),
        )
        .unwrap();
    assert!(Body::octet_stream(vec![1]).read_header(&extra).is_err());
}

// M2-103 Table 15 as M2-111 uses it: a state id the device does not have is 404.
#[test]
fn a_state_the_device_does_not_have_is_answered_404() {
    let mut link = Link::new(store_with(&[("buffer", stored(10))]), 256);
    let call = fetch(&mut link, "samples", 1 << 20);
    let Err(initiator::Error::Peer(result)) = link.got(call) else {
        panic!("{:?}", link.events);
    };
    let TransactionError::Failed(response) = *result else {
        panic!("not a failure");
    };
    assert_eq!(response.status(), status::Code::ResourceNotFound);
}

// M2-111 §3.4: State lists `application/octet-stream`, so a state of another media
// type is refused before it is sent.
#[test]
fn a_state_of_an_unlisted_media_type_is_refused_before_it_is_sent() {
    let mut link = Link::new(store_with(&[("buffer", stored(10))]), 256);
    let wav = MediaType::new("audio/wav").unwrap();
    let state = Body::binary(wav, bytes(4)).unwrap();
    let saved = SavedState::new(device(), state_id("buffer"), state);
    let sent = link.wire.len();
    let error =
        collected(|out| link.init.restore_state(&saved, &device(), link.now, out)).unwrap_err();
    assert!(
        matches!(
            error,
            RestoreError::Inquiry(InquiryError::Refused(
                inquiry::RefusedError::MediaTypeNotDeclared { .. }
            ))
        ),
        "{error:?}"
    );
    assert_eq!(link.wire.len(), sent);
}

// M2-111 §2.4: StateList is `canSet: none`, so a Set of it is refused.
#[test]
fn a_set_of_the_state_list_is_refused() {
    let mut link = Link::new(store_with(&[("buffer", stored(10))]), 256);
    let set = inquiry::Set::full(
        target(Defined::StateList),
        property::Data::StateList(EntryList::default()),
    )
    .unwrap();
    let error = collected(|out| link.init.set(&set, link.now, out)).unwrap_err();
    assert!(matches!(
        error,
        InquiryError::Refused(inquiry::RefusedError::CannotSet { .. })
    ));
}

// M2-111 §1.5: a device that does not declare State has no entry for it, so a restore
// is refused as not listed.
#[test]
fn a_restore_to_a_device_without_state_is_refused_as_not_listed() {
    let mut link = Link::new(crate::testing::empty_store(), 256);
    let saved = SavedState::new(device(), state_id("buffer"), stored(10));
    let error =
        collected(|out| link.init.restore_state(&saved, &device(), link.now, out)).unwrap_err();
    assert!(matches!(
        error,
        RestoreError::Inquiry(InquiryError::Refused(inquiry::RefusedError::NotListed(_)))
    ));
}

/// Spec: m2-111/3.3#1
// M2-111 §3.1.1, §3.3: a state is for the device it came from, and one of another
// version is not sent.
#[test]
fn a_restore_to_another_device_is_refused_and_sends_nothing() {
    let mut link = Link::new(store_with(&[("buffer", stored(10))]), 256);
    let saved = SavedState::new(device(), state_id("buffer"), stored(10));
    let sent = link.wire.len();
    let error = collected(|out| {
        link.init
            .restore_state(&saved, &other_version(), link.now, out)
    })
    .unwrap_err();
    assert_eq!(
        error,
        RestoreError::WrongDevice(StateDeviceError {
            saved: device(),
            peer: other_version(),
        })
    );
    assert_eq!(link.wire.len(), sent);
    assert!(saved.restore(&device()).is_ok());
    assert!(saved.restore(&other_version()).is_err());
}

// M2-111 §3.1.1: when the Responder gives no time, the Initiator tags the state with
// its own; a time the Responder gave stays.
#[test]
fn the_initiator_tags_a_state_without_a_time_and_keeps_the_devices() {
    let bare = SavedState::new(device(), state_id("buffer"), Body::octet_stream(vec![1]));
    let tagged = bare
        .clone()
        .with_timestamp_if_none(UnixSeconds::new(5).unwrap());
    assert_eq!(
        tagged.state().timestamp(),
        Some(UnixSeconds::new(5).unwrap())
    );
    let given = SavedState::new(device(), state_id("buffer"), stored(1));
    let kept = given
        .clone()
        .with_timestamp_if_none(UnixSeconds::new(5).unwrap());
    assert_eq!(
        kept.state().timestamp(),
        Some(UnixSeconds::new(1_586_786_400).unwrap())
    );
}

// M2-111 §2.3: the list the store serves follows what is put: an entry is replaced by
// the same id, the size is the body's, and the revision and time are the state's.
#[test]
fn the_store_lists_each_state_it_holds_with_its_size() {
    let mut store = store_with(&[("buffer", stored(10)), ("system", stored(20))]);
    store
        .put_state(Entry::new(state_id("buffer"), text("Buffer")), stored(99))
        .unwrap();
    let Some(property::Data::StateList(list)) = store.get(&target(Defined::StateList)) else {
        panic!("no list");
    };
    assert_eq!(list.as_slice().len(), 2);
    let buffer = list.entry(&state_id("buffer")).unwrap();
    assert_eq!(buffer.size.unwrap().get(), 99);
    assert_eq!(buffer.title.as_str(), "Buffer");
    assert_eq!(buffer.timestamp.unwrap().get(), 1_586_786_400);
    assert_eq!(
        list.entry(&state_id("system")).unwrap().size.unwrap().get(),
        20
    );
}

// M2-111 §3.4: a store that did not declare the states refuses them.
#[test]
fn a_store_without_the_states_declared_refuses_one() {
    let mut store = crate::testing::empty_store();
    let error = store
        .put_state(Entry::new(state_id("buffer"), text("B")), stored(1))
        .unwrap_err();
    assert!(matches!(error, store::Error::NotDeclared(_)));
}

// M2-111 §3.2.1: a State body that is JSON is JSON, and is not the bytes of a media
// type.
#[test]
fn a_json_state_is_json_and_an_unnamed_media_type_is_refused() {
    let state = Body::json(json(r#"{"a":1}"#));
    let (media, wire) = state.to_wire();
    assert_eq!(media, None);
    assert_eq!(Body::from_wire(None, &wire), Ok(state));
    assert!(Body::binary(MediaType::new("application/json").unwrap(), vec![]).is_none());
    assert!(Body::from_wire(None, b"{").is_err());
}

// M2-103 §8.5 as State has it: an inquiry for State names a state with `resId`.
#[test]
fn an_inquiry_for_state_without_a_res_id_is_refused_by_the_type() {
    assert!(matches!(
        inquiry::Target::try_from(Defined::State),
        Err(inquiry::RefusedError::ResIdRequired(_))
    ));
    assert!(inquiry::Target::entry(Defined::State, state_id("buffer").resource_id()).is_ok());
    assert!(matches!(
        inquiry::Target::entry(Defined::StateList, state_id("buffer").resource_id()),
        Err(inquiry::RefusedError::ResIdUnused(_))
    ));
}

/// The guard of a lock, recovering one a panic poisoned.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a device was checks: each prefix length judged, and whether it was the whole.
type Checks = Arc<Mutex<Vec<(usize, bool)>>>;

/// A device that logs what it is checks and answers as told.
#[derive(Debug)]
struct Device {
    /// Each prefix length judged, and `usize::MAX` for the whole body.
    checks: Checks,
    /// The prefixes judged, kept for comparison.
    seen: Arc<Mutex<Vec<u8>>>,
    refuse_prefix_from: Option<usize>,
    refuse_whole: bool,
}

impl Device {
    fn new() -> (Self, Checks, Arc<Mutex<Vec<u8>>>) {
        let checks = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let device = Self {
            checks: Arc::clone(&checks),
            seen: Arc::clone(&seen),
            refuse_prefix_from: None,
            refuse_whole: false,
        };
        (device, checks, seen)
    }
}

impl StateDevice for Device {
    fn check(&mut self, _: &StateId, arrival: Arrival<'_>) -> StateCheck {
        match arrival {
            Arrival::Prefix(prefix) => {
                locked(&self.checks).push((prefix.len(), false));
                *locked(&self.seen) = prefix.to_vec();
                match self.refuse_prefix_from {
                    Some(at) if prefix.len() >= at => StateCheck::Invalid,
                    _ => StateCheck::Undecided,
                }
            }
            Arrival::Whole(state) => {
                locked(&self.checks).push((state.to_wire().1.len(), true));
                if self.refuse_whole {
                    StateCheck::Invalid
                } else {
                    StateCheck::Valid
                }
            }
        }
    }

    fn stamp(&mut self, _: &StateId, _: &Body) -> StateStamp {
        StateStamp {
            state_rev: Some(StateRev::from("fejwiofij2w")),
            timestamp: Some(UnixSeconds::new(1_586_786_400).unwrap()),
        }
    }
}

fn big_link(device: Option<Box<dyn StateDevice>>) -> Link {
    let mut store = store_with(&[("buffer", stored(3000))]);
    store
        .declare(
            resource_list::Entry::device_state_builder()
                .fc_on_get(true)
                .fc_on_set(true)
                .build()
                .unwrap(),
        )
        .unwrap();
    Link::with_state_device(store, 256, device)
}

fn restore(link: &mut Link, state: Body) -> InquiryId {
    let saved = SavedState::new(device(), state_id("buffer"), state);
    let (call, actions) =
        collected(|out| link.init.restore_state(&saved, &device(), link.now, out)).unwrap();
    link.run(actions, Vec::new());
    call
}

fn terminates(link: &Link, to_responder: bool) -> bool {
    link.wire.iter().any(|(destination, message)| {
        *destination == to_responder
            && match message {
                ci_message::Message::Management(management::Message::Nak(management::Nak {
                    nak,
                    ..
                })) => Signal::from_nak(nak),
                ci_message::Message::Management(management::Message::Ack(management::Ack {
                    ack,
                    ..
                })) => Signal::from_ack(ack),
                _ => None,
            }
            .is_some_and(|(_, signal)| matches!(signal, Signal::Terminate { .. }))
    })
}

fn stored_state(link: &Link, id: &str) -> Body {
    let target = inquiry::Target::entry(Defined::State, state_id(id).resource_id()).unwrap();
    let store = &link.store;
    let Some(property::Data::State(state)) = store.get(&target) else {
        panic!("no state");
    };
    state.clone()
}

fn listed(link: &Link, id: &str) -> Entry {
    let store = &link.store;
    let Some(property::Data::StateList(list)) = store.get(&target(Defined::StateList)) else {
        panic!("no list");
    };
    list.entry(&state_id(id)).unwrap().clone()
}

// M2-111 §3.3: the reply to a Set of State carries the state's `stateRev` and
// `timestamp`; the device gives them, and the Initiator reads them typed.
#[test]
fn the_set_reply_carries_the_state_rev_and_timestamp_the_device_gave() {
    let (device, ..) = Device::new();
    let mut link = big_link(Some(Box::new(device)));
    let call = restore(&mut link, Body::octet_stream(bytes(500)));
    assert_eq!(link.set_result(call), Ok(status::Code::Ok));
    let stamp = link
        .events
        .iter()
        .find_map(|e| match e {
            initiator::Event::Set { stamp, .. } => Some(stamp.clone()),
            _ => None,
        })
        .unwrap();
    let expected = StateStamp {
        state_rev: Some(StateRev::from("fejwiofij2w")),
        timestamp: Some(UnixSeconds::new(1_586_786_400).unwrap()),
    };
    assert_eq!(stamp, Some(expected.clone()));
    let kept = stored_state(&link, "buffer");
    assert_eq!(
        (kept.state_rev().cloned(), kept.timestamp()),
        (expected.state_rev, expected.timestamp)
    );
}

// M2-111 §2.3: StateList describes the states as they are, so a state a wire Set
// changed is listed with its new size, revision and time, and its title stays.
#[test]
fn an_accepted_set_refreshes_the_state_list_entry() {
    let (device, ..) = Device::new();
    let mut link = big_link(Some(Box::new(device)));
    assert_eq!(listed(&link, "buffer").size.unwrap().get(), 3000);
    restore(&mut link, Body::octet_stream(bytes(500)));
    let entry = listed(&link, "buffer");
    assert_eq!(entry.size.unwrap().get(), 500);
    assert_eq!(entry.state_rev.unwrap().as_str(), "fejwiofij2w");
    assert_eq!(entry.timestamp.unwrap().get(), 1_586_786_400);
    assert_eq!(entry.title.as_str(), "buffer");
}

// M2-111 §2.3: with no device to stamp, the old revision no longer names the
// content, so the entry drops it; a state the list lacked is listed.
#[test]
fn a_set_without_a_device_clears_the_stale_revision_and_lists_a_new_state() {
    let mut link = big_link(None);
    restore(&mut link, Body::octet_stream(bytes(70)));
    let entry = listed(&link, "buffer");
    assert_eq!((entry.size.unwrap().get(), entry.state_rev), (70, None));
    let saved = SavedState::new(device(), state_id("fresh"), Body::octet_stream(bytes(9)));
    let (_, actions) =
        collected(|out| link.init.restore_state(&saved, &device(), link.now, out)).unwrap();
    link.run(actions, Vec::new());
    assert_eq!(listed(&link, "fresh").size.unwrap().get(), 9);
}

// M2-111 §3.3: a Responder that finds the body wrong while it comes ends the Set with
// a Terminate Transaction NAK (M2-103 §12.1.1); the Initiator's Set ends terminated, the body sent stops short, and the
// state it kept stays.
/// Spec: m2-111/3.3#4, m2-103/12.1.1#1
#[test]
fn a_refused_body_is_ended_midway_with_a_terminate_nak() {
    let (mut device, checks, _) = Device::new();
    device.refuse_prefix_from = Some(40);
    let mut link = big_link(Some(Box::new(device)));
    let before = stored_state(&link, "buffer");
    let sent = chunks(&link, true, MessageKind::SET_INQUIRY);
    let call = restore(&mut link, Body::octet_stream(bytes(3000)));
    let Err(initiator::Error::Peer(result)) = link.set_result(call) else {
        panic!("{:?}", link.events);
    };
    assert_eq!(*result, TransactionError::Terminated(Role::Responder));
    assert!(terminates(&link, false));
    let used = chunks(&link, true, MessageKind::SET_INQUIRY) - sent;
    assert!(used < 5, "{used} chunks of the body were sent");
    assert!(locked(&checks).iter().all(|(_, whole)| !whole));
    assert_eq!(stored_state(&link, "buffer"), before);
    assert!(matches!(
        link.answered.last(),
        Some(responder::Event::StateRefused {
            refused_at: RefusedAt::Midway,
            ..
        })
    ));
}

// M2-111 §3.3: the device judges what has come as it comes: each prefix is the start
// of the body, decoded, and longer than the last, and the whole body is judged once.
/// Spec: m2-111/3.3#2, m2-111/3.3#3
#[test]
fn the_device_is_asked_after_each_chunk_with_the_decoded_start_of_the_body() {
    let (device, checks, seen) = Device::new();
    let mut link = big_link(Some(Box::new(device)));
    let body = bytes(3000);
    let call = restore(&mut link, Body::octet_stream(body.clone()));
    assert_eq!(link.set_result(call), Ok(status::Code::Ok));
    let checks = locked(&checks);
    type Check<'a> = Vec<&'a (usize, bool)>;
    let (whole, prefixes): (Check, Check) = checks.iter().partition(|(_, w)| *w);
    assert_eq!(whole, [&(3000, true)]);
    assert!(prefixes.len() > 10);
    assert!(prefixes.windows(2).all(|w| w[0].0 < w[1].0));
    let last = locked(&seen);
    assert_eq!(&body[..last.len()], &last[..]);
}

// M2-111 §3.3: a body that is only found wrong with all of it in is answered 400, and
// the state the device kept stays.
#[test]
fn a_body_refused_at_the_end_is_answered_400() {
    let (mut device, ..) = Device::new();
    device.refuse_whole = true;
    let mut link = big_link(Some(Box::new(device)));
    let before = stored_state(&link, "buffer");
    let call = restore(&mut link, Body::octet_stream(bytes(400)));
    let Err(initiator::Error::Peer(result)) = link.set_result(call) else {
        panic!("{:?}", link.events);
    };
    let TransactionError::Failed(response) = *result else {
        panic!("not a failure");
    };
    assert_eq!(response.status(), status::Code::BadRequest);
    assert_eq!(stored_state(&link, "buffer"), before);
    assert!(matches!(
        link.answered.last(),
        Some(responder::Event::StateRefused {
            refused_at: RefusedAt::End,
            ..
        })
    ));
}

// M2-111 §3.2: a State with no declared size that grows past the Initiator's limit is
// ended with a Terminate Transaction NAK (M2-103 §12.1.2), and the call says it was
// too large.
/// Spec: m2-111/3.2#2
#[test]
fn a_state_that_outgrows_the_limit_is_ended_with_a_terminate_nak() {
    let mut link = big_link(None);
    let whole = {
        let mut other = big_link(None);
        let call = fetch(&mut other, "buffer", 1 << 20);
        assert!(other.got(call).is_ok());
        chunks(&other, false, MessageKind::GET_REPLY)
    };
    let call = fetch(&mut link, "buffer", 1000);
    let Err(initiator::Error::Peer(result)) = link.got(call) else {
        panic!("{:?}", link.events);
    };
    assert_eq!(
        *result,
        TransactionError::TooLarge(BodyLimit::new(1000).unwrap())
    );
    assert!(terminates(&link, true));
    let got = chunks(&link, false, MessageKind::GET_REPLY);
    assert!(got < whole / 2, "{got} of {whole} chunks came");
}

// M2-111 §3.2: a body that fits the limit is not cut.
#[test]
fn a_state_within_the_limit_is_fetched_whole() {
    let mut link = big_link(None);
    let call = fetch(&mut link, "buffer", 3000);
    assert!(matches!(link.got(call), Ok(property::Data::State(_))));
    assert!(!terminates(&link, true));
}

// M2-111 §2.3, §3.2: a StateList size past the caller's limit refuses the Get before
// anything is sent.
#[test]
fn a_listed_size_past_the_limit_refuses_the_get_before_it_is_sent() {
    let mut link = big_link(None);
    let mut entry = Entry::new(state_id("buffer"), text("Buffer"));
    entry.size = StateSize::new(5000);
    let sent = link.wire.len();
    let error = collected(|out| {
        link.init
            .get_state(&entry, BodyLimit::new(1000).unwrap(), link.now, out)
    })
    .unwrap_err();
    assert_eq!(
        error,
        GetStateError::TooLarge {
            size: StateSize::new(5000).unwrap(),
            limit: BodyLimit::new(1000).unwrap(),
        }
    );
    assert_eq!(link.wire.len(), sent);
    entry.size = StateSize::new(1000);
    assert!(
        collected(|out| link
            .init
            .get_state(&entry, BodyLimit::new(1000).unwrap(), link.now, out))
        .is_ok()
    );
}

/// M2-111 Appendix A: `fullState` is the id of the state of a device's whole
/// settings, and a state id of the type's own rules.
#[test]
fn the_full_state_id_is_a_state_id_and_a_resource_id() {
    assert_eq!(StateId::new("fullState"), Some(StateId::FULL_STATE));
    assert_eq!(StateId::FULL_STATE.resource_id().as_str(), "fullState");
}

// M2-111 §3.2.1: the Property Data is compressed and encoded as the reply's header
// says it is.
/// Spec: m2-111/3.2.1#1
#[test]
fn the_data_of_a_state_is_encoded_as_its_header_says() {
    let original = stored(300);
    let mut link = Link::new(store_with(&[("buffer", original.clone())]), 4096);
    fetch(&mut link, "buffer", 1 << 20);
    let mut header = None;
    let mut wire = Vec::new();
    for (to_responder, message) in &link.wire {
        if let Some((kind, chunk)) = chunk_of(message)
            && !*to_responder
            && kind == MessageKind::GET_REPLY
        {
            if !chunk.header_data().is_empty()
                && let Ok(header::Data::Reply(reply)) = header::Data::try_from(chunk.header_data())
            {
                // The last reply read is the State's: the ResourceList may precede it.
                header = Some(reply);
                wire.clear();
            }
            wire.extend_from_slice(chunk.property_data());
        }
    }
    let encoding = header
        .expect("a reply")
        .mutual_encoding
        .unwrap_or(Mutual::Ascii);
    let limit = BodyLimit::new(1 << 16).unwrap();
    let data = crate::encoding::decode_body(encoding, &wire, limit).unwrap();
    assert_eq!(data, original.to_wire().1);
}

// M2-111 §1.5: a Responder with States lists both StateList and State in its
// ResourceList.
/// Spec: m2-111/1.5#2
#[test]
fn the_resource_list_of_a_device_with_states_names_both() {
    let mut link = Link::new(store_with(&[("buffer", stored(4))]), 4096);
    let actions = collected(|out| {
        link.init
            .get(&crate::testing::get(Defined::ResourceList), link.now, out)
    });
    let call = link.inquiry(actions);
    let Ok(property::Data::ResourceList(list)) = link.got(call) else {
        panic!("{:?}", link.events);
    };
    for resource in [Defined::StateList, Defined::State] {
        assert!(
            list.entry(&resource::Resource::from(resource)).is_some(),
            "{resource:?}"
        );
    }
}
