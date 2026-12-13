use super::*;
use crate::{management, property_exchange};

fn pe_message(kind: PeMessageKind) -> Decoded {
    let chunk = PeChunk::new(
        PeRequestId::new(1).unwrap(),
        ChunkTotal::Known(ChunkNo::FIRST),
        ChunkPosition::Number(ChunkNo::FIRST),
        vec![],
        vec![],
    )
    .unwrap();
    Decoded::Message(message::Message::PropertyExchange(
        property_exchange::Message {
            header: header_from(PEER, DeviceId::FunctionBlock),
            destination: Muid::new(OURS).unwrap(),
            message: PeCiMessage::Chunk { kind, chunk },
        },
    ))
}

// A device that is no Property Exchange Responder refuses the inquiries of one
// with the NAK for a message it does not support (M2-101 §5.11, Table 16), as it
// did before the messages were read; a reply or a Subscription is the Initiator's.
#[test]
fn a_property_exchange_inquiry_is_nakked_and_the_rest_is_left_to_the_initiator() {
    let (mut device, _, now) = device([OURS]);
    let inquiry = Decoded::Message(message::Message::PropertyExchange(
        property_exchange::Message {
            header: header_from(PEER, DeviceId::FunctionBlock),
            destination: Muid::new(OURS).unwrap(),
            message: PeCiMessage::CapabilitiesInquiry(PeCapabilities::new(
                SimultaneousRequests::ONE,
            )),
        },
    ));
    for (message, sub_id2) in [
        (inquiry, 0x30),
        (pe_message(PeMessageKind::GET_INQUIRY), 0x34),
        (pe_message(PeMessageKind::SET_INQUIRY), 0x36),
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
        assert_eq!(nak.original_sub_id2.get(), sub_id2);
        assert_eq!(nak.status, NakStatus::MessageNotSupported);
    }
    for kind in [
        PeMessageKind::GET_REPLY,
        PeMessageKind::SET_REPLY,
        PeMessageKind::SUBSCRIPTION_INQUIRY,
        PeMessageKind::SUBSCRIPTION_REPLY,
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
    let now = Instant::now();
    let mut device = Device::builder(identity(), MaxSysexSize::new(512).unwrap())
        .categories(Categories::PROPERTY_EXCHANGE)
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
    for kind in [PeMessageKind::GET_INQUIRY, PeMessageKind::SET_INQUIRY] {
        assert!(collected(|out| device.on_message(&pe_message(kind), now, out)).is_empty());
    }
}

// A device that declares Property Exchange refuses, through its caller, what its
// Responder does not serve: a Get, a Set or a Subscription Start is a message not
// supported (M2-101 §5.11), and a reply is not an inquiry.
#[test]
fn an_inquiry_a_responder_did_not_accept_is_refused_with_a_nak() {
    let (device, _, _) = device([OURS]);
    for (kind, sub_id2) in [
        (PeMessageKind::GET_INQUIRY, 0x34),
        (PeMessageKind::SET_INQUIRY, 0x36),
        (PeMessageKind::SUBSCRIPTION_INQUIRY, 0x38),
    ] {
        let Some(message::Message::Management(management::Message::Nak(management::Nak {
            destination,
            nak,
            ..
        }))) = device.refuse_property_exchange(&pe_message(kind))
        else {
            panic!("{kind:?} is NAKed");
        };
        assert_eq!(destination, Muid::new(PEER).unwrap());
        assert_eq!(nak.original_sub_id2.get(), sub_id2);
        assert_eq!(nak.status, NakStatus::MessageNotSupported);
    }
    assert!(
        device
            .refuse_property_exchange(&pe_message(PeMessageKind::GET_REPLY))
            .is_none()
    );
}
