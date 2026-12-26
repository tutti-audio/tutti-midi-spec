//! What every reply of a Responder carries.

use crate::header;
use crate::testing::*;
use crate::*;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::property_exchange;
use tutti_midi_ci::property_exchange::{MessageKind, RequestId};

/// M2-101 §8.6: the Capabilities inquiry is answered with what this Responder can do.
///
/// Spec: m2-101/8.6#1
#[test]
fn the_capabilities_inquiry_is_answered() {
    let link = Link::new(store(), 256);
    let replies: Vec<_> = link
        .wire
        .iter()
        .filter_map(|(to_responder, message)| match message {
            ci_message::Message::PropertyExchange(
                property_exchange::Message::CapabilitiesReply(reply),
            ) if !to_responder => Some(reply.capabilities),
            _ => None,
        })
        .collect();
    assert_eq!(replies, [responder_settings().capabilities]);
}

/// M2-101 §8.4, M2-103 §5.3: every chunk of a reply carries the Request ID of its inquiry.
///
/// Spec: m2-101/8.4#3, m2-103/5.3#2
#[test]
fn a_reply_carries_the_request_id_of_its_inquiry() {
    let mut link = Link::new(store(), 128);
    let asked = header::Data::try_from(br#"{"resource":"DeviceInfo"}"#.as_slice()).unwrap();
    let actions = inquire(&mut link, MessageKind::GET_INQUIRY, 57, asked, b"");
    let chunks = chunks_of(&actions);
    assert!(chunks.len() > 1, "{chunks:?}");
    assert!(
        chunks
            .iter()
            .all(|(_, chunk)| chunk.request_id() == RequestId::new(57).unwrap())
    );
}

/// M2-103 §7.4: the message of a refusal says what about this inquiry was wrong, so two
/// inquiries refused with one status are told apart.
///
/// Spec: m2-103/7.4#3
#[test]
fn a_refusal_says_why() {
    let mut link = Link::new(store(), 512);
    let mut refused = |id, text: &str, body: &[u8]| {
        let asked = header::Data::try_from(text.as_bytes()).unwrap();
        let kind = if body.is_empty() {
            MessageKind::GET_INQUIRY
        } else {
            MessageKind::SET_INQUIRY
        };
        let actions = inquire(&mut link, kind, id, asked, body);
        match header_of(&chunks_of(&actions)[0].1) {
            header::Data::Reply(reply) => (
                reply.status,
                reply.message.expect("a refusal has a message"),
            ),
            other => panic!("a Reply Header, got {other:?}"),
        }
    };
    let paged = refused(1, r#"{"resource":"DeviceInfo","offset":0,"limit":1}"#, b"");
    let unreadable = refused(2, r#"{"resource":"LocalOn"}"#, b"{");
    assert_eq!(paged.0, unreadable.0);
    assert_ne!(paged.1, unreadable.1);
}
