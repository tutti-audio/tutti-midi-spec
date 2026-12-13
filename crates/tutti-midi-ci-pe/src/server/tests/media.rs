//! Tests of the server media.

use crate::encoding::Mutual;
use crate::exchange;
use crate::header;
use crate::header::MediaType;
use crate::header::PartialUpdate;
use crate::header::PartialValue;
use crate::header::ResourceName;
use crate::header::SetScope;
use crate::status;
use crate::testing::*;
use crate::*;
use tutti_midi_ci::PeCiMessage;
use tutti_midi_ci::PeMessageKind;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::property_exchange;
use tutti_midi_testing::collected;

// M2-103 §6.1.6, Table 12: the data comes back in the encoding the Get named, ASCII,
// Mcoded7 or zlib and Mcoded7, and the reply names it (§7.3).
#[test]
fn get_returns_the_data_in_each_encoding_the_entry_lists() {
    let mut link = Link::new(store(), 128);
    for encoding in [Mutual::Ascii, Mutual::Mcoded7, Mutual::ZlibMcoded7] {
        let made = collected(|out| {
            link.init.get(
                &get(StandardResource::ChannelList).encoded(encoding),
                link.now,
                out,
            )
        });
        let call = link.call(made);
        let Ok(data::Property::ChannelList(list)) = link.got(call) else {
            panic!("{encoding:?}: {:?}", link.events);
        };
        assert_eq!(list.as_slice().len(), 2, "{encoding:?}");
        assert_eq!(list.as_slice()[1].channel.get(), 10);
    }
}

// M2-103 Table 15: 415 is an encoding the Resource does not support.
#[test]
fn the_responder_answers_415_for_an_encoding_the_entry_does_not_list() {
    let mut raw = Raw::new();
    let mut get = pe_get("DeviceInfo");
    get.encoding = Mutual::Mcoded7;
    assert_eq!(
        raw.status(exchange::Call::Get(get)),
        status::Code::UnsupportedMedia
    );
}

// M2-103 §7.3: a reply carries Property Data in the mutualEncoding the Get asked
// for, and names it in its header.
/// Spec: m2-103/7.3#3
#[test]
fn the_reply_is_in_the_mutual_encoding_the_get_asked_for() {
    use crate::encoding::decode_body;
    use crate::encoding::mcoded7;
    let mut link = Link::new(store(), 4096);
    let expected = data::Property::ChannelList(EntryList::new(vec![
        channel(1, "Lead"),
        channel(10, "Drums"),
    ]))
    .to_json()
    .unwrap()
    .encode();
    let limit = crate::encoding::BodyLimit::new(1 << 16).unwrap();
    for encoding in [Mutual::Mcoded7, Mutual::ZlibMcoded7, Mutual::Ascii] {
        let mark = link.wire.len();
        let made = collected(|out| {
            link.init.get(
                &get(StandardResource::ChannelList).encoded(encoding),
                link.now,
                out,
            )
        });
        let call = link.call(made);
        assert!(link.got(call).is_ok(), "{encoding:?}");
        // What the Responder put on the wire: the header's reply and the data of its
        // chunks, as sent.
        let mut header = None;
        let mut wire = Vec::new();
        for (to_resp, message) in &link.wire[mark..] {
            if let ci_message::Message::PropertyExchange(property_exchange::Message {
                message: PeCiMessage::Chunk { kind, chunk },
                ..
            }) = message
                && !to_resp
                && *kind == PeMessageKind::GET_REPLY
            {
                if !chunk.header().is_empty() {
                    header = header::Data::try_from(chunk.header()).ok();
                }
                wire.extend_from_slice(chunk.data());
            }
        }
        let Some(header::Data::Reply(reply)) = header else {
            panic!("{encoding:?}: no reply header");
        };
        assert_eq!(reply.mutual_encoding.unwrap_or(Mutual::Ascii), encoding);
        assert_eq!(
            decode_body(encoding, &wire, limit).as_deref(),
            Ok(&expected[..]),
            "{encoding:?}"
        );
        match encoding {
            Mutual::Ascii => assert_eq!(wire, expected),
            _ => {
                assert!(wire.iter().all(|b| *b < 0x80), "{encoding:?} is 7-bit");
                assert_ne!(wire, expected, "{encoding:?} is not plain JSON");
            }
        }
        if encoding == Mutual::Mcoded7 {
            assert_eq!(mcoded7::decode_vec(&wire).as_deref(), Ok(&expected[..]));
        }
    }
}

fn reply_header(link: &Link, to_initiator: bool) -> Vec<crate::header::Reply> {
    link.wire
        .iter()
        .filter(|(destination, _)| *destination != to_initiator)
        .filter_map(|(_, m)| match m {
            ci_message::Message::PropertyExchange(property_exchange::Message {
                message: PeCiMessage::Chunk { chunk, .. },
                ..
            }) => match header::Data::try_from(chunk.header()) {
                Ok(header::Data::Reply(r)) => Some(r),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

// M2-103 §6.1.5, §7.5: Property Data that is not JSON comes with its `mediaType` and
// reaches the caller as bytes with that type.
/// Spec: m2-103/6.1.5#1, m2-103/7.1#3, m2-103/7.5#1, m2-103/14.6#2
#[test]
fn binary_property_data_reaches_the_caller_with_its_media_type() {
    let mut link = Link::new(store(), 256);
    let blob = crate::testing::target(custom("X-Blob"));
    let made = collected(|out| {
        link.init.get(
            &ResourceGet::new(blob).encoded(Mutual::Mcoded7),
            link.now,
            out,
        )
    });
    let call = link.call(made);
    let Ok(data::Property::Opaque(opaque)) = link.got(call) else {
        panic!("{:?}", link.events);
    };
    let OpaqueBody::Binary(binary) = opaque.body() else {
        panic!("not binary");
    };
    assert_eq!(*binary.media_type(), octets());
    assert_eq!(binary.as_bytes(), blob_bytes(300));
    let replies = reply_header(&link, true);
    assert!(replies.iter().any(|r| r.media_type == Some(octets())));
}

// M2-103 §7.5: a Set of binary data names its media type in the Header Data.
#[test]
fn a_set_of_binary_data_carries_its_media_type() {
    let mut link = Link::new(store(), 256);
    let blob = crate::testing::target(custom("X-Blob"));
    let new = blob_bytes(90);
    let set = ResourceSet::full(blob.clone(), blob_data("X-Blob", &new))
        .unwrap()
        .encoded(Mutual::Mcoded7);
    let made = collected(|out| link.init.set(&set, link.now, out));
    let call = link.call(made);
    assert_eq!(link.set_result(call), Ok(status::Code::Ok));
    assert_eq!(link.store.get(&blob), Some(&blob_data("X-Blob", &new)));
    let sets: Vec<_> = link
        .wire
        .iter()
        .filter(|(destination, _)| *destination)
        .filter_map(|(_, m)| match m {
            ci_message::Message::PropertyExchange(property_exchange::Message {
                message: PeCiMessage::Chunk { kind, chunk },
                ..
            }) if *kind == PeMessageKind::SET_INQUIRY && !chunk.header().is_empty() => {
                Some(header_of(chunk))
            }
            _ => None,
        })
        .collect();
    let [header::Data::Request(request)] = sets.as_slice() else {
        panic!("{sets:?}");
    };
    assert_eq!(request.media_type, Some(octets()));
    assert_eq!(request.set_scope, SetScope::Full);
}

// M2-103 §14.2: a media type the entry does not list is refused, by the Initiator
// before it is sent and by the Responder with 415.
#[test]
fn a_media_type_the_entry_does_not_list_is_refused() {
    let mut link = Link::new(store(), 256);
    // JSON data for a Resource whose entry lists only octet-stream.
    let blob = crate::testing::target(custom("X-Blob"));
    let json_data = data::Property::decode(custom("X-Blob"), &json(r#"{"a":1}"#)).unwrap();
    let set = ResourceSet::full(blob, json_data)
        .unwrap()
        .encoded(Mutual::Mcoded7);
    assert!(matches!(
        collected(|out| link.init.set(&set, link.now, out)),
        Err(CallError::Refused(
            RequestRefusedError::MediaTypeNotDeclared { .. }
        ))
    ));
    // The Responder: text/plain, and JSON by omission.
    let mut raw = Raw::new();
    let mut plain = exchange::Set::new(ResourceName::new("X-Blob").unwrap(), b"hello".to_vec());
    plain.media_type = MediaType::new("text/plain");
    plain.encoding = Mutual::Mcoded7;
    assert_eq!(
        raw.status(exchange::Call::Set(plain)),
        status::Code::UnsupportedMedia
    );
    let mut jsonish = exchange::Set::new(ResourceName::new("X-Blob").unwrap(), b"{}".to_vec());
    jsonish.encoding = Mutual::Mcoded7;
    assert_eq!(
        raw.status(exchange::Call::Set(jsonish)),
        status::Code::UnsupportedMedia
    );
}

// M2-103 §10: a Partial Set is for JSON; binary data has no pointers.
#[test]
fn a_partial_change_does_not_apply_to_binary_data() {
    let mut link = Link::new(store(), 256);
    let blob = crate::testing::target(custom("X-Blob"));
    let update = PartialUpdate::new().with(pointer("/a"), PartialValue::Integer(1));
    assert!(matches!(
        collected(|out| link
            .resp
            .change(&mut link.store, &blob, update, link.now, out))
        .map(|((), v)| v),
        Err(PublishError::Data(_))
    ));
}

// M2-103 §7.5: a `full` update of binary data carries the media type, and the
// Initiator holds the bytes.
#[test]
fn a_full_update_of_binary_data_carries_its_media_type() {
    let (mut link, target) = subscribed_link(4, custom("X-Blob"), None);
    let new = blob_bytes(40);
    let actions = collected(|out| {
        link.resp.publish(
            &mut link.store,
            &target,
            blob_data("X-Blob", &new),
            link.now,
            out,
        )
    })
    .map(|((), v)| v)
    .unwrap();
    let updates = updates_of(&actions);
    let [(header::Subscription::Update { media_type, .. }, _)] = updates.as_slice() else {
        panic!("{updates:?}");
    };
    assert_eq!(*media_type, Some(octets()));
    link.publish(actions);
    let (_, held, how) = link.updates().pop().unwrap();
    assert_eq!(how, UpdateKind::Full);
    assert_eq!(held, blob_data("X-Blob", &new));
}
