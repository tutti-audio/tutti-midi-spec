use super::*;
use crate::header::Destination;
use crate::header::Header;
use crate::header::Muid;
use crate::message;
use crate::message::Decoded;
use crate::message::NotUnderstood;
use crate::nak;
use crate::property_exchange::ChunkNumber;
use crate::property_exchange::NumberOfThisChunk;
use crate::property_exchange::{Chunk, RequestId};
use crate::{management, property_exchange};

fn bytes_of(sub_id2: u8, source: u32, destination: [u8; 4]) -> Vec<u8> {
    let mut bytes = vec![0x7E, 0x7F, 0x0D, sub_id2, 0x02];
    bytes.extend(Muid::new(source).unwrap().to_le_bytes());
    bytes.extend(destination);
    bytes.extend([0, 0, 0, 0, 0]);
    bytes
}

#[test]
fn a_message_to_us_we_do_not_support_is_nakked_with_0x01_naming_it() {
    // §5.3, Appendix E: a sub-ID#2 no message uses (0x3E) is not supported.
    let (mut device, _, now) = device([OURS]);
    let decoded = message::Message::decode(payload(&bytes_of(
        0x3E,
        PEER,
        Muid::new(OURS).unwrap().to_le_bytes(),
    )));
    let actions = collected(|out| device.on_message(&decoded, now, out));
    let [
        message::Message::Management(management::Message::Nak(management::Nak {
            header,
            destination,
            nak,
        })),
    ] = sent(&actions)[..]
    else {
        panic!("a NAK, got {actions:?}");
    };
    assert_eq!(header.source, Muid::new(OURS).unwrap());
    assert_eq!(*destination, Muid::new(PEER).unwrap());
    assert_eq!(nak.original_transaction_sub_id2, U7::new(0x3E).unwrap());
    assert_eq!(nak.status, nak::Status::MessageNotSupported);
}

// M2-101 §8.13: a Notify is still honoured on receipt, so it is neither refused as
// unsupported nor answered: its reading is the Property Exchange Initiator's.
#[test]
fn a_notify_to_us_is_not_nakked() {
    let (mut device, _, now) = device([OURS]);
    let notify = message::Message::PropertyExchange(property_exchange::Message::Notify(
        property_exchange::Notify {
            header: Header::new(Muid::new(PEER).unwrap()),
            destination: Muid::new(OURS).unwrap(),
            chunk: Chunk::new(
                RequestId::new(3).unwrap(),
                Some(ChunkNumber::FIRST),
                NumberOfThisChunk::Number(ChunkNumber::FIRST),
                br#"{"status":144}"#.to_vec(),
                vec![],
            )
            .unwrap(),
        },
    ));
    let decoded = message::Message::decode(payload(notify.encode().as_bytes()));
    assert_eq!(decoded, Decoded::Message(notify));
    assert!(collected(|out| device.on_message(&decoded, now, out)).is_empty());
}

#[test]
fn a_malformed_message_to_us_is_nakked_with_0x41() {
    let (mut device, _, now) = device([OURS]);
    // A Discovery reply cut short.
    let mut bytes = bytes_of(0x71, PEER, Muid::new(OURS).unwrap().to_le_bytes());
    bytes.truncate(13 + 3);
    let actions =
        collected(|out| device.on_message(&message::Message::decode(payload(&bytes)), now, out));
    let [message::Message::Management(management::Message::Nak(management::Nak { nak, .. }))] =
        sent(&actions)[..]
    else {
        panic!("a NAK, got {actions:?}");
    };
    assert_eq!(nak.status, nak::Status::Malformed);
}

#[test]
fn a_message_for_another_muid_or_for_everyone_is_never_nakked() {
    let (mut device, _, now) = device([OURS]);
    let to_other = message::Message::decode(payload(&bytes_of(
        0x30,
        PEER,
        Muid::new(OTHER).unwrap().to_le_bytes(),
    )));
    assert!(collected(|out| device.on_message(&to_other, now, out)).is_empty());
    let to_all = message::Message::decode(payload(&bytes_of(0x30, PEER, [0x7F; 4])));
    assert!(collected(|out| device.on_message(&to_all, now, out)).is_empty());
    assert!(collected(|out| device.on_message(&Decoded::NotCi, now, out)).is_empty());
}

#[test]
fn an_ack_or_a_nak_is_never_nakked() {
    let (mut device, _, now) = device([OURS]);
    for sub in [0x7D, 0x7F] {
        // Too short to read as a body, so each decodes however it does: unread
        // or read, neither is answered.
        let decoded = message::Message::decode(payload(&bytes_of(
            sub,
            PEER,
            Muid::new(OURS).unwrap().to_le_bytes(),
        )));
        assert!(
            collected(|out| device.on_message(&decoded, now, out)).is_empty(),
            "{sub:#x}"
        );
    }
    let unread = Decoded::NotUnderstood(NotUnderstood {
        device_id: 0x7F,
        sub_id2: U7::new(0x7D).unwrap(),
        message_format_version: 2,
        source: Some(Muid::new(PEER).unwrap()),
        destination: Some(Destination::Muid(Muid::new(OURS).unwrap())),
        reason: message::Reason::Malformed,
    });
    assert!(collected(|out| device.on_message(&unread, now, out)).is_empty());
}
