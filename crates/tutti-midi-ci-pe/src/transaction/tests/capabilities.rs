use super::*;
use tutti_midi_ci::Action;
use tutti_midi_ci::management;
use tutti_midi_ci::message as ci_message;

// M2-103 §3.2 step 2, M2-101 §8.5: Property Exchange Capabilities is asked
// before anything else, and Table 30 is its message.
/// Spec: m2-101/8.5#1, m2-101/8.5#2
#[test]
fn the_capabilities_inquiry_is_the_first_message_and_nothing_is_asked_before_the_reply() {
    let now = Instant::from_micros(0);
    let mut actions = Vec::new();
    let mut i = Initiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        settings(),
        now,
        &mut actions,
    );
    let [message] = sent(&actions)[..] else {
        panic!("one message, got {actions:?}");
    };
    assert_eq!(
        *message.encode().as_bytes(),
        [
            0x7E, 0x7F, 0x0D, 0x30, 0x02, // preamble, sub-ID#2, version 2
            0x01, 0, 0, 0x08, // our MUID, 0x0100_0001, 7 bits a byte, least significant first
            0x02, 0, 0, 0x10, // the peer's MUID, 0x0200_0002
            4, 0, 0, // four requests, Common Rules 1.1
        ]
    );
    assert_eq!(
        collected(|out| i.send(get("State"), now, out)),
        Err(Error::CapabilitiesPending)
    );
    assert_eq!(i.capabilities(), None);
    let actions = collected(|out| i.on_message(&caps_reply(3), now, out));
    assert_eq!(
        actions,
        [Action::Event(Event::Capabilities(Ok(Capabilities::new(
            SimultaneousRequests::new(3).unwrap()
        ))))]
    );
    assert!(collected(|out| i.send(get("State"), now, out)).is_ok());
}

// M2-101 §8.5 (Table 32 and the Version 1 form): the reply of a Message Format
// Version 1 peer has no version fields, and the exchange still succeeds.
#[test]
fn a_version_1_capabilities_reply_is_enough() {
    let now = Instant::from_micros(0);
    let mut i = Initiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        settings(),
        now,
        &mut Vec::new(),
    );
    let reply = Capabilities {
        simultaneous_requests: SimultaneousRequests::ONE,
        version: None,
    };
    collected(|out| i.on_message(&caps_reply_from_peer(reply), now, out));
    assert_eq!(i.capabilities(), Some(&reply));
}

// M2-103 §12.2: a Responder replies within 3 seconds; a Capabilities inquiry
// that is not answered is over at that instant, and a NAK of it ends it too.
#[test]
fn the_capabilities_inquiry_times_out_at_three_seconds_and_a_nak_refuses_it() {
    let now = Instant::from_micros(0);
    let mut i = Initiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        settings(),
        now,
        &mut Vec::new(),
    );
    assert_eq!(i.deadline(), Some(now + 3 * SECOND));
    assert!(
        collected(|out| i.on_timeout(now + 3 * SECOND - Duration::from_micros(1), out)).is_empty()
    );
    assert_eq!(
        collected(|out| i.on_timeout(now + 3 * SECOND, out)),
        [Action::Event(Event::Capabilities(Err(
            InquiryError::Timeout
        )))]
    );
    assert_eq!(
        collected(|out| i.send(get("State"), now, out)),
        Err(Error::CapabilitiesUnavailable)
    );
    assert_eq!(i.deadline(), None);

    let mut i = Initiator::new(
        Muid::new(OURS).unwrap(),
        Muid::new(PEER).unwrap(),
        settings(),
        now,
        &mut Vec::new(),
    );
    let nak = StatusMessage::new(U7::new(0x30).unwrap(), nak::Status::MessageNotSupported);
    let refusal = Decoded::Message(ci_message::Message::Management(management::Message::Nak(
        management::Nak {
            header: Header::new(Muid::new(PEER).unwrap()),
            destination: Muid::new(OURS).unwrap(),
            nak: nak.clone(),
        },
    )));
    assert_eq!(
        collected(|out| i.on_message(&refusal, now, out)),
        [Action::Event(Event::Capabilities(Err(InquiryError::Nak(
            nak
        ))))]
    );
    // Asking again starts the exchange over.
    let again = collected(|out| i.inquire_capabilities(now, out));
    assert_eq!(sent(&again).len(), 1);
    collected(|out| i.on_message(&caps_reply(1), now, out));
    assert!(i.capabilities().is_some());
}
