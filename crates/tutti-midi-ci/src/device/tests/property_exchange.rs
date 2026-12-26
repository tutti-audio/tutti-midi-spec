use super::*;
use crate::device::Device;
use crate::discovery::Categories;
use crate::discovery::ReceivableMaximumSysExMessageSize;
use crate::header::DeviceId;
use crate::header::Muid;
use crate::message;
use crate::message::Decoded;
use crate::nak;
use crate::property_exchange::ChunkNumber;
use crate::property_exchange::NumberOfThisChunk;
use crate::property_exchange::SimultaneousRequests;
use crate::property_exchange::{Capabilities, Chunk, MessageKind, RequestId};
use crate::{management, property_exchange};
use tutti_ump::Instant;

fn pe_message(kind: MessageKind) -> Decoded {
    let chunk = Chunk::new(
        RequestId::new(1).unwrap(),
        Some(ChunkNumber::FIRST),
        NumberOfThisChunk::Number(ChunkNumber::FIRST),
        vec![],
        vec![],
    )
    .unwrap();
    Decoded::Message(message::Message::PropertyExchange(
        property_exchange::Message::from_kind(
            kind,
            header_from(PEER, DeviceId::FunctionBlock),
            Muid::new(OURS).unwrap(),
            chunk,
        ),
    ))
}

// A device that is no Property Exchange Responder refuses the inquiries of one
// with the NAK for a message it does not support (M2-101 §5.11, Table 16), as it
// did before the messages were read; a reply or a Subscription is the Initiator's.
#[test]
fn a_property_exchange_inquiry_is_nakked_and_the_rest_is_left_to_the_initiator() {
    let (mut device, _, now) = device([OURS]);
    let inquiry = Decoded::Message(message::Message::PropertyExchange(
        property_exchange::Message::CapabilitiesInquiry(property_exchange::CapabilitiesInquiry {
            header: header_from(PEER, DeviceId::FunctionBlock),
            destination: Muid::new(OURS).unwrap(),
            capabilities: Capabilities::new(SimultaneousRequests::ONE),
        }),
    ));
    for (message, sub_id2) in [
        (inquiry, 0x30),
        (pe_message(MessageKind::GET_INQUIRY), 0x34),
        (pe_message(MessageKind::SET_INQUIRY), 0x36),
    ] {
        let actions = collected(|out| device.on_message(&message, now, out));
        let [
            message::Message::Management(management::Message::Nak(management::Nak {
                destination,
                nak,
                ..
            })),
        ] = sent(&actions)[..]
        else {
            panic!("one NAK, got {actions:?}");
        };
        assert_eq!(*destination, Muid::new(PEER).unwrap());
        assert_eq!(nak.original_transaction_sub_id2.get(), sub_id2);
        assert_eq!(nak.status, nak::Status::MessageNotSupported);
    }
    for kind in [
        MessageKind::GET_REPLY,
        MessageKind::SET_REPLY,
        MessageKind::SUBSCRIPTION_INQUIRY,
        MessageKind::SUBSCRIPTION_REPLY,
    ] {
        assert!(
            collected(|out| device.on_message(&pe_message(kind), now, out)).is_empty(),
            "{kind:?}"
        );
    }
}

// A device that declares Property Exchange leaves the inquiries to its Responder:
// the Management core sends no NAK for them (M2-101 Table 7, bit D3).
#[test]
fn a_device_that_declares_property_exchange_does_not_nak_its_inquiries() {
    let now = Instant::from_micros(0);
    let mut device = Device::builder(
        identity(),
        ReceivableMaximumSysExMessageSize::new(512).unwrap(),
        MAX_PEERS,
    )
    .categories(Categories::PROPERTY_EXCHANGE)
    .unwrap()
    .start(
        {
            let mut n = 0x0400_0000u32;
            move || {
                n += 1;
                n
            }
        },
        now,
        &mut Vec::new(),
    );
    for kind in [MessageKind::GET_INQUIRY, MessageKind::SET_INQUIRY] {
        assert!(collected(|out| device.on_message(&pe_message(kind), now, out)).is_empty());
    }
}

/// Spec: m2-103/7.4.2#1
// A device that declares Property Exchange refuses, through its caller, what its
// Responder does not serve: a Get, a Set or a Subscription Start is a message not
// supported (M2-101 §5.11), and a reply is not an inquiry.
#[test]
fn an_inquiry_a_responder_did_not_accept_is_refused_with_a_nak() {
    let (device, _, _) = device([OURS]);
    for (kind, sub_id2) in [
        (MessageKind::GET_INQUIRY, 0x34),
        (MessageKind::SET_INQUIRY, 0x36),
        (MessageKind::SUBSCRIPTION_INQUIRY, 0x38),
    ] {
        let Some(message::Message::Management(management::Message::Nak(management::Nak {
            destination,
            nak,
            ..
        }))) = device.nak_property_exchange_inquiry(&pe_message(kind))
        else {
            panic!("{kind:?} is NAKed");
        };
        assert_eq!(destination, Muid::new(PEER).unwrap());
        assert_eq!(nak.original_transaction_sub_id2.get(), sub_id2);
        assert_eq!(nak.status, nak::Status::MessageNotSupported);
    }
    assert!(
        device
            .nak_property_exchange_inquiry(&pe_message(MessageKind::GET_REPLY))
            .is_none()
    );
}
