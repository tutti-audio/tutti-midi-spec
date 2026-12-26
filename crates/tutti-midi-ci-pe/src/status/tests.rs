//! The ACK and NAK of chunked Property Exchange (M2-101 Tables 14 and 16, M2-103
//! §12 and §15). Each test names the property of the spec it holds.

use super::*;
use tutti_midi_ci::Muid;
use tutti_midi_ci::ack;
use tutti_midi_ci::header::Header;
use tutti_midi_ci::management;
use tutti_midi_ci::management::StatusCode;
use tutti_midi_ci::management::StatusMessage;
use tutti_midi_ci::message as ci_message;
use tutti_midi_ci::nak;
use tutti_midi_ci::property_exchange as ci_property_exchange;
use tutti_midi1::U7;

fn request_id() -> RequestId {
    RequestId::new(0x2A).unwrap()
}

fn message(signal: Signal, transaction: ci_property_exchange::Transaction) -> ci_message::Message {
    let header = Header::new(Muid::new(1).unwrap());
    signal.message(transaction, header, Muid::new(2).unwrap())
}

fn ack(signal: Signal) -> StatusMessage<ack::Status> {
    match message(signal, ci_property_exchange::Transaction::Get) {
        ci_message::Message::Management(management::Message::Ack(ack)) => ack.ack,
        other => panic!("not an ACK: {other:?}"),
    }
}

fn nak(
    signal: Signal,
    transaction: ci_property_exchange::Transaction,
) -> StatusMessage<nak::Status> {
    match message(signal, transaction) {
        ci_message::Message::Management(management::Message::Nak(nak)) => nak.nak,
        other => panic!("not a NAK: {other:?}"),
    }
}

fn detail_bytes(details: &StatusDetails) -> [u8; 5] {
    details.get().map(U7::get)
}

// M2-103 §12.2.1, Table 61: ACK 0x10, the status data the wait in tenths of a
// second (0x1E is 3 s, 0x3C 6 s, 0x7F 12.7 s), then the Request ID and the chunk
// number, least significant byte first.
/// Spec: m2-103/12.2.1#1
#[test]
fn a_timeout_wait_ack_lays_out_table_61() {
    let wait = ack(Signal::TimeoutWait {
        request_id: request_id(),
        wait: timeout::Wait::new(0x1E).unwrap(),
        chunk: Some(ChunkNumber::new(0x81).unwrap()),
    });
    assert_eq!(wait.original_transaction_sub_id2.get(), 0x34);
    assert_eq!(wait.status.code().get(), 0x10);
    assert_eq!(wait.status.data().get(), 0x1E);
    assert_eq!(detail_bytes(&wait.details), [0x2A, 0x01, 0x01, 0, 0]);
    assert_eq!(
        timeout::Wait::new(0x1E).unwrap().duration(),
        Duration::from_secs(3)
    );
    assert_eq!(
        timeout::Wait::new(0x3C).unwrap().duration(),
        Duration::from_secs(6)
    );
    assert_eq!(
        timeout::Wait::new(0x7F).unwrap().duration(),
        Duration::from_millis(12_700)
    );
    assert_eq!(timeout::Wait::new(0x80), None);
}

// M2-103 §12.2.1, Table 61: a Timeout Wait for a reply not begun has chunk 0.
#[test]
fn a_timeout_wait_without_a_chunk_writes_zero() {
    let wait = ack(Signal::TimeoutWait {
        request_id: request_id(),
        wait: timeout::Wait::new(1).unwrap(),
        chunk: None,
    });
    assert_eq!(detail_bytes(&wait.details), [0x2A, 0, 0, 0, 0]);
}

// M2-103 §15.1, Table 94: ACK 0x11, status data 0, the Request ID and the number
// of the chunk received.
#[test]
fn a_flow_control_ack_lays_out_table_94() {
    let next = ack(Signal::SendNextChunks {
        request_id: request_id(),
        chunk: ChunkNumber::new(300).unwrap(),
    });
    assert_eq!(next.status.code().get(), 0x11);
    assert_eq!(next.status.data().get(), 0);
    // 300 is 0b10_0101100: low seven bits 0x2C, then 2.
    assert_eq!(detail_bytes(&next.details), [0x2A, 0x2C, 0x02, 0, 0]);
}

// M2-103 §15.4, Table 97: NAK 0x12, the Request ID and the last successful chunk.
#[test]
fn a_resend_nak_lays_out_table_97() {
    let resend = nak(
        Signal::ResendMostRecentChunk {
            request_id: request_id(),
            last_good: Some(ChunkNumber::new(7).unwrap()),
        },
        ci_property_exchange::Transaction::Set,
    );
    assert_eq!(resend.original_transaction_sub_id2.get(), 0x36);
    assert_eq!(resend.status.code().get(), 0x12);
    assert_eq!(detail_bytes(&resend.details), [0x2A, 7, 0, 0, 0]);
}

/// Spec: m2-103/12#1
// M2-103 §12.1.1, §12.1.2: NAK 0x20, the status data 0 when the Responder ends
// the transaction and 1 when the Initiator does.
#[test]
fn a_terminate_nak_says_who_ends_the_transaction() {
    let terminate_by = |by| {
        nak(
            Signal::Terminate {
                request_id: request_id(),
                ended_by: by,
            },
            ci_property_exchange::Transaction::Get,
        )
    };
    assert_eq!(terminate_by(Role::Responder).status.code().get(), 0x20);
    assert_eq!(terminate_by(Role::Responder).status.data().get(), 0);
    assert_eq!(terminate_by(Role::Initiator).status.data().get(), 1);
}

// M2-101 Table 16 and M2-103 §12.2.3: 0x21 out of sequence, 0x41 malformed and
// 0x42 timeout have status data 0.
#[test]
fn the_failure_naks_carry_their_codes() {
    for (signal, code) in [
        (
            Signal::OutOfSequence {
                request_id: request_id(),
            },
            0x21,
        ),
        (
            Signal::Malformed {
                request_id: request_id(),
            },
            0x41,
        ),
        (
            Signal::TimeoutHasOccurred {
                request_id: request_id(),
            },
            0x42,
        ),
    ] {
        let n = nak(signal, ci_property_exchange::Transaction::Subscription);
        assert_eq!(n.original_transaction_sub_id2.get(), 0x38);
        assert_eq!(n.status.code().get(), code);
        assert_eq!(n.status.data().get(), 0);
        assert_eq!(detail_bytes(&n.details)[0], 0x2A);
    }
}

/// Spec: m2-101/8.13#1
// The reader holds every writer: the signals read back as they were written.
#[test]
fn every_signal_reads_back_from_its_message() {
    for transaction in [
        ci_property_exchange::Transaction::Get,
        ci_property_exchange::Transaction::Set,
        ci_property_exchange::Transaction::Subscription,
    ] {
        for signal in [
            Signal::TimeoutWait {
                request_id: request_id(),
                wait: timeout::Wait::new(60).unwrap(),
                chunk: Some(ChunkNumber::new(2).unwrap()),
            },
            Signal::SendNextChunks {
                request_id: request_id(),
                chunk: ChunkNumber::new(16383).unwrap(),
            },
            Signal::ResendMostRecentChunk {
                request_id: request_id(),
                last_good: None,
            },
            Signal::Terminate {
                request_id: request_id(),
                ended_by: Role::Initiator,
            },
            Signal::OutOfSequence {
                request_id: request_id(),
            },
            Signal::Malformed {
                request_id: request_id(),
            },
            Signal::TimeoutHasOccurred {
                request_id: request_id(),
            },
        ] {
            let read = match message(signal, transaction) {
                ci_message::Message::Management(management::Message::Ack(a)) => {
                    Signal::from_ack(&a.ack)
                }
                ci_message::Message::Management(management::Message::Nak(n)) => {
                    Signal::from_nak(&n.nak)
                }
                other => panic!("neither an ACK nor a NAK: {other:?}"),
            };
            assert_eq!(read, Some((transaction, signal)));
        }
    }
}

// M2-101 Tables 14 and 16: a code that is not Property Exchange's, and an ACK of
// another branch, are not read as a signal.
#[test]
fn other_acks_and_naks_are_not_signals() {
    let plain = StatusMessage::new(U7::new(0x34).unwrap(), ack::Status::Ack);
    assert_eq!(Signal::from_ack(&plain), None);
    let profile = StatusMessage::new(
        U7::new(0x20).unwrap(),
        ack::Status::TimeoutWait(timeout::Wait::new(5).unwrap()),
    );
    assert_eq!(Signal::from_ack(&profile), None);
    let busy = StatusMessage::new(
        U7::new(0x34).unwrap(),
        nak::Status::Busy(timeout::Wait::new(5).unwrap()),
    );
    assert_eq!(Signal::from_nak(&busy), None);
}

// The three statuses a Notify carries (M2-103 §12) survive the round trip, and
// Header Data that is not a header with a status is not one.
#[test]
fn a_notify_status_is_read_back_from_its_header_data() {
    for status in [
        Code::TimeoutWait,
        Code::TerminateInquiry,
        Code::TimeoutHasOccurred,
    ] {
        assert_eq!(
            notify_status(&notify(RequestId::new(0).unwrap(), status)),
            Some(status)
        );
    }
    let junk = Chunk::new(
        RequestId::new(0).unwrap(),
        Some(ChunkNumber::FIRST),
        NumberOfThisChunk::Number(ChunkNumber::FIRST),
        br#"{"status":777}"#.to_vec(),
        vec![],
    )
    .unwrap();
    assert_eq!(notify_status(&junk), None);
}
