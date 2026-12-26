use super::*;
use crate::Action;
use crate::device;
use crate::header::DeviceId;
use crate::header::Header;
use crate::header::Muid;
use crate::management;
use crate::management::StatusMessage;
use crate::management::endpoint;
use crate::message;
use crate::message::Decoded;
use crate::nak;

/// Spec: m2-101/5.7#1
#[test]
fn a_peer_with_a_function_block_is_asked_once_for_its_product_instance_id() {
    // §5.7: Inquiry: Endpoint, status 0x00, to a Function Block.
    let (mut device, _, now) = device([OURS]);
    let actions = collected(|out| device.on_message(&reply(PEER, OURS, Some(3)), now, out));
    assert_eq!(
        actions[0],
        Action::Event(device::Event::Discovered(Muid::new(PEER).unwrap()))
    );
    let [
        message::Message::Management(management::Message::EndpointInquiry(
            management::EndpointInquiry {
                header,
                destination,
                status,
            },
        )),
    ] = sent(&actions)[..]
    else {
        panic!("an inquiry, got {actions:?}");
    };
    assert_eq!(
        (header.source, *destination, *status),
        (
            Muid::new(OURS).unwrap(),
            Muid::new(PEER).unwrap(),
            endpoint::Status::ProductInstanceId
        )
    );
    // A peer with no Function Block has no Endpoint to ask about.
    let none = collected(|out| device.on_message(&reply(OTHER, OURS, None), now, out));
    assert!(sent(&none).is_empty());
}

fn id_reply(from: u32, destination: u32, text: &str) -> Decoded {
    Decoded::Message(message::Message::Management(
        management::Message::ReplyToEndpointInformation(management::ReplyToEndpointInformation {
            header: Header::new(Muid::new(from).unwrap()),
            destination: Muid::new(destination).unwrap(),
            information_data: endpoint::Information::ProductInstanceId(
                ProductInstanceId::new(text).unwrap(),
            ),
        }),
    ))
}

#[test]
fn the_endpoint_reply_sets_the_peers_product_instance_id() {
    let (mut device, _, now) = device([OURS]);
    collected(|out| device.on_message(&reply(PEER, OURS, Some(0)), now, out));
    let actions = collected(|out| device.on_message(&id_reply(PEER, OURS, "SN-0042"), now, out));
    assert_eq!(
        actions,
        vec![Action::Event(device::Event::EndpointInformation(
            Muid::new(PEER).unwrap()
        ))]
    );
    assert_eq!(
        device
            .peer(Muid::new(PEER).unwrap())
            .unwrap()
            .product_instance_id()
            .map(ProductInstanceId::as_str),
        Some("SN-0042")
    );
}

#[test]
fn an_endpoint_reply_nobody_asked_for_is_ignored() {
    let (mut device, _, now) = device([OURS]);
    // A peer with no Function Block was never asked.
    collected(|out| device.on_message(&reply(PEER, OURS, None), now, out));
    assert!(collected(|out| device.on_message(&id_reply(PEER, OURS, "x"), now, out)).is_empty());
    // A stranger.
    assert!(collected(|out| device.on_message(&id_reply(OTHER, OURS, "x"), now, out)).is_empty());
    assert_eq!(
        device
            .peer(Muid::new(PEER).unwrap())
            .unwrap()
            .product_instance_id(),
        None
    );
}

#[test]
fn a_nak_of_the_endpoint_inquiry_leaves_the_id_unknown() {
    let (mut device, _, now) = device([OURS]);
    collected(|out| device.on_message(&reply(PEER, OURS, Some(0)), now, out));
    let nak = Decoded::Message(message::Message::Management(management::Message::Nak(
        management::Nak {
            header: Header::new(Muid::new(PEER).unwrap()),
            destination: Muid::new(OURS).unwrap(),
            nak: StatusMessage::new(management::EndpointInquiry::SUB_ID_2, nak::Status::Nak),
        },
    )));
    assert!(
        collected(|out| device.on_message(&nak, now, out)).is_empty(),
        "never answered"
    );
    // The inquiry is over: a reply after the NAK is not the answer to one.
    assert!(collected(|out| device.on_message(&id_reply(PEER, OURS, "late"), now, out)).is_empty());
    assert_eq!(
        device
            .peer(Muid::new(PEER).unwrap())
            .unwrap()
            .product_instance_id(),
        None
    );
}

#[test]
fn a_second_endpoint_reply_replaces_the_id_and_updates() {
    let (mut device, _, now) = device([OURS]);
    collected(|out| device.on_message(&reply(PEER, OURS, Some(0)), now, out));
    collected(|out| device.on_message(&id_reply(PEER, OURS, "first"), now, out));
    let actions = collected(|out| device.on_message(&id_reply(PEER, OURS, "second"), now, out));
    assert_eq!(
        actions,
        vec![Action::Event(device::Event::EndpointInformation(
            Muid::new(PEER).unwrap()
        ))]
    );
    let id = device
        .peer(Muid::new(PEER).unwrap())
        .unwrap()
        .product_instance_id();
    assert_eq!(id.map(ProductInstanceId::as_str), Some("second"));
}

/// Spec: m2-101/5.8#2
#[test]
fn an_endpoint_inquiry_to_us_is_nakked_for_we_have_no_id_to_give() {
    // §5.8: a device that cannot provide the requested information replies with a NAK.
    let (mut device, _, now) = device([OURS]);
    let inquiry = |destination| {
        Decoded::Message(message::Message::Management(
            management::Message::EndpointInquiry(management::EndpointInquiry {
                header: Header::new(Muid::new(PEER).unwrap()),
                destination: Muid::new(destination).unwrap(),
                status: endpoint::Status::ProductInstanceId,
            }),
        ))
    };
    let actions = collected(|out| device.on_message(&inquiry(OURS), now, out));
    let [
        message::Message::Management(management::Message::Nak(management::Nak {
            destination,
            nak,
            ..
        })),
    ] = sent(&actions)[..]
    else {
        panic!("a NAK, got {actions:?}");
    };
    assert_eq!(*destination, Muid::new(PEER).unwrap());
    assert_eq!(nak.original_transaction_sub_id2, U7::new(0x72).unwrap());
    assert_eq!(nak.status, nak::Status::Nak);
    assert!(collected(|out| device.on_message(&inquiry(OTHER), now, out)).is_empty());
}

/// Spec: m2-101/5.8#1, m2-101/5.8.3.1#1
#[test]
fn an_endpoint_inquiry_to_us_is_answered_with_the_id_the_device_was_given() {
    let (mut device, _, now) = device_with([OURS], MAX_PEERS, |builder| {
        builder.product_instance_id(ProductInstanceId::new("rack-7").unwrap())
    });
    let inquiry = |destination| {
        Decoded::Message(message::Message::Management(
            management::Message::EndpointInquiry(management::EndpointInquiry {
                header: Header::new(Muid::new(PEER).unwrap()),
                destination: Muid::new(destination).unwrap(),
                status: endpoint::Status::ProductInstanceId,
            }),
        ))
    };
    let actions = collected(|out| device.on_message(&inquiry(OURS), now, out));
    let [
        message::Message::Management(management::Message::ReplyToEndpointInformation(
            management::ReplyToEndpointInformation {
                header,
                destination,
                information_data: info,
            },
        )),
    ] = sent(&actions)[..]
    else {
        panic!("a Reply to Endpoint, got {actions:?}");
    };
    assert_eq!(header.source, Muid::new(OURS).unwrap());
    assert_eq!(header.device_id, DeviceId::FunctionBlock);
    assert_eq!(*destination, Muid::new(PEER).unwrap());
    assert_eq!(
        *info,
        endpoint::Information::ProductInstanceId(ProductInstanceId::new("rack-7").unwrap())
    );
    // Information Data is the id's ASCII bytes after a 2-byte length (Table 11).
    let bytes = sent(&actions)[0].encode();
    assert_eq!(bytes.as_bytes()[3], 0x73);
    assert_eq!(
        &bytes.as_bytes()[13..],
        [0x00, 0x06, 0x00, b'r', b'a', b'c', b'k', b'-', b'7']
    );
    assert!(collected(|out| device.on_message(&inquiry(OTHER), now, out)).is_empty());
}
