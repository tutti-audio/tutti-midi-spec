//! The File Dump clauses (M1 pp.41 to 46), from each end.

use tutti_midi1::data_types::U28;
use tutti_universal_sysex::dumps::file::{Receiver, Requested, Sender};
use tutti_universal_sysex::dumps::{Action, Failure, Sink, Stored};
use tutti_universal_sysex::file_dump::{Header, Name, Type};

use super::*;

/// The sender is device 2, the receiver device 1.
const THEM: u8 = 2;
const ME: u8 = 1;

pub(crate) type Bytes = std::iter::Map<std::ops::Range<u32>, fn(u32) -> u8>;

pub(crate) fn byte(position: u32) -> u8 {
    position.wrapping_mul(167).wrapping_add(13) as u8
}

pub(crate) fn bytes(length: u32) -> Bytes {
    (0..length).map(byte as fn(u32) -> u8)
}

pub(crate) fn header(length: u32) -> Header {
    Header {
        source: device(THEM),
        file_type: Type::MIDI,
        length: U28::new(length).unwrap(),
        name: Name::new("song.mid").unwrap(),
    }
}

type Out = Action<Header>;

fn sender(length: u32, header_length: u32) -> (Sender<Bytes>, Vec<Action>) {
    let mut out = Vec::new();
    let sender = Sender::new(
        recipient(ME),
        header(header_length),
        bytes(length),
        millis(0),
        &mut out,
    );
    (sender, out)
}

fn reply(sender: &mut Sender<Bytes>, flag: u8, packet: u8) -> Vec<Action> {
    let mut out = Vec::new();
    sender.on_message(&handshake(THEM, flag, packet)[..], millis(1), &mut out);
    out
}

fn deliver<K: Sink<u8>>(receiver: &mut Receiver<K>, message: &[u8]) -> Vec<Out> {
    let mut out = Vec::new();
    receiver.on_message(&data_bytes(message)[..], millis(1), &mut out);
    out
}

/// A receiver with the header of a `length`-byte file offered, `header_length` in the header.
fn offered(header_length: u32) -> Receiver<Room<u8>> {
    let (_, header) = sender(0, header_length);
    let mut receiver = Receiver::new(device(ME), IDLE);
    let mut out = Vec::new();
    receiver.on_message(&data_bytes(&sent(&header)[0])[..], millis(0), &mut out);
    assert!(matches!(out[..], [Action::Offered(_)]));
    receiver
}

fn receiving(header_length: u32, room: Room<u8>) -> Receiver<Room<u8>> {
    let mut receiver = offered(header_length);
    let mut out = Vec::new();
    receiver.accept(room, millis(0), &mut out);
    assert_eq!(sent(&out), [vec![0x7E, THEM, ACK, 0]]);
    receiver
}

/// The data packets and the EOF of a file of `length` bytes, as sent open loop.
fn messages(length: u32) -> Vec<Vec<u8>> {
    let (mut sender, mut out) = sender(length, length);
    out.clear();
    let mut messages = Vec::new();
    while let Some(deadline) = sender.deadline() {
        sender.on_timeout(deadline, &mut out);
        messages.extend(sent(&take(&mut out)));
    }
    messages
}

fn eof() -> Vec<u8> {
    vec![0x7E, ME, EOF, 0]
}

/// Spec: m1/file-dump/send-to-requester, m1/file-dump/length-unencoded
#[test]
fn every_message_of_the_sender_is_for_the_other_end() {
    let (mut sender, out) = sender(200, 200);
    let header = &sent(&out)[0];
    // Destination, File Dump, Header, source, type, then 200 bytes as 7-bit groups.
    assert_eq!(header[..5], [0x7E, ME, 0x07, 0x01, THEM]);
    assert_eq!(header[5..9], *b"MIDI");
    assert_eq!(header[9..13], [200 - 128, 1, 0, 0]);
    let packet = sent(&reply(&mut sender, ACK, 0));
    assert_eq!(packet[0][..2], [0x7E, ME]);
    let mut out = Vec::new();
    sender.cancel(&mut out);
    assert_eq!(sent(&out), [vec![0x7E, ME, CANCEL, 0]]);

    // A length of zero says it is not known.
    let (_, out) = self::sender(3, 0);
    assert_eq!(sent(&out)[0][9..13], [0, 0, 0, 0]);
}

/// Spec: m1/file-dump/reply-to-source
#[test]
fn the_replies_go_to_the_source_of_the_first_message() {
    // `receiving` checks the ACK to the Header is for the sender.
    let mut receiver = receiving(10, Room::new());
    let messages = messages(10);
    let out = deliver(&mut receiver, &messages[0]);
    assert_eq!(sent(&out), [vec![0x7E, THEM, ACK, 0]]);

    // A Header for another device is not taken, one for the all-call is.
    let mut other = Receiver::<Room<u8>>::new(device(3), IDLE);
    let header = sent(&sender(0, 10).1).remove(0);
    assert_eq!(deliver(&mut other, &header), []);
    let mut to_all = header;
    to_all[1] = 0x7F;
    assert!(matches!(
        deliver(&mut other, &to_all)[..],
        [Action::Offered(_)]
    ));
}

fn request_from_me() -> Vec<u8> {
    let mut receiver = Receiver::<Room<u8>>::new(device(ME), IDLE);
    let mut out = Vec::new();
    let name = Name::new("a").unwrap();
    receiver.request(recipient(THEM), Type::TEXT, name, millis(0), &mut out);
    assert_eq!(receiver.deadline(), Some(millis(200)));
    sent(&out).remove(0)
}

fn requested() -> (Requested, Vec<Action>) {
    let request = data_bytes(&request_from_me());
    let requested = Requested::new(device(THEM), &request[..], millis(0)).unwrap();
    assert_eq!(requested.request().file_type, Type::TEXT);
    assert_eq!(requested.request().name.as_str(), "a");
    (requested, Vec::new())
}

fn send(requested: Requested, out: &mut Vec<Action>) -> Option<Sender<Bytes>> {
    let name = Name::new("a").unwrap();
    requested.send(name, U28::new(2).unwrap(), bytes(2), millis(1), out)
}

/// Spec: m1/file-dump/request-deadline
#[test]
fn a_request_is_answered_within_200_ms() {
    let (requested, mut out) = requested();
    assert_eq!(requested.deadline(), Some(millis(100)));
    assert!(send(requested, &mut out).is_some());
    assert_eq!(
        sent(&out)[0][..9],
        [0x7E, ME, 0x07, 0x01, THEM, b'T', b'E', b'X', b'T']
    );

    // Not answered: the WAIT goes for you.
    let (mut slow, mut out) = self::requested();
    slow.on_timeout(millis(99), &mut out);
    assert_eq!(out, []);
    slow.on_timeout(millis(100), &mut out);
    assert_eq!(sent(&out), [vec![0x7E, ME, WAIT, 0]]);
    assert_eq!(slow.deadline(), None);
}

/// Spec: m1/file-dump/request-unsupported-type
#[test]
fn a_refused_request_is_cancelled() {
    let (requested, mut out) = requested();
    requested.refuse(&mut out);
    assert_eq!(sent(&out), [vec![0x7E, ME, CANCEL, 0]]);
    assert_eq!(end(&out), failed(Failure::Stopped));
}

#[test]
fn a_requester_that_cancels_while_asked_to_wait_is_sent_nothing() {
    let (mut requested, mut out) = requested();
    requested.wait(&mut out);
    out.clear();
    // Another device's CANCEL says nothing here.
    requested.on_message(&handshake(3, CANCEL, 0)[..], &mut out);
    assert!(!requested.is_cancelled());
    requested.on_message(&handshake(THEM, CANCEL, 0)[..], &mut out);
    assert_eq!(end(&out), failed(Failure::Cancelled));
    assert!(requested.is_cancelled());
    out.clear();
    requested.wait(&mut out);
    requested.clone().refuse(&mut out);
    assert!(send(requested, &mut out).is_none());
    assert_eq!(out, []);
}

/// Spec: m1/file-dump/request-prompt-wait, m1/file-dump/wait-after-request
#[test]
fn a_requester_told_to_wait_waits_with_no_limit() {
    let (mut asked, mut out) = requested();
    asked.wait(&mut out);
    assert_eq!(sent(&out), [vec![0x7E, ME, WAIT, 0]]);

    let mut receiver = Receiver::<Room<u8>>::new(device(ME), IDLE);
    let mut actions = Vec::new();
    receiver.request(
        recipient(THEM),
        Type::TEXT,
        Name::default(),
        millis(0),
        &mut actions,
    );
    assert_eq!(deliver(&mut receiver, &sent(&out)[0]), []);
    assert_eq!(receiver.deadline(), None);
    let header = sent(&self::sender(0, 10).1).remove(0);
    assert!(matches!(
        deliver(&mut receiver, &header)[..],
        [Action::Offered(_)]
    ));

    let mut cancelled = Receiver::<Room<u8>>::new(device(ME), IDLE);
    cancelled.request(
        recipient(THEM),
        Type::TEXT,
        Name::default(),
        millis(0),
        &mut actions,
    );
    let out = deliver(&mut cancelled, &[0x7E, ME, CANCEL, 9]);
    assert_eq!(end(&out), failed(Failure::Cancelled));

    let mut silent = Receiver::<Room<u8>>::new(device(ME), IDLE);
    silent.request(
        recipient(THEM),
        Type::TEXT,
        Name::default(),
        millis(0),
        &mut actions,
    );
    let mut out = Vec::new();
    silent.on_timeout(millis(200), &mut out);
    assert_eq!(end(&out), failed(Failure::NoReply));
}

/// Spec: m1/file-dump/header-deadline, m1/file-dump/header-prompt-wait
#[test]
fn an_offered_header_gets_a_wait_within_200_ms() {
    let mut receiver = offered(10);
    let mut out = Vec::new();
    assert_eq!(receiver.deadline(), Some(millis(100)));
    receiver.on_timeout(millis(100), &mut out);
    assert_eq!(sent(&out), [vec![0x7E, THEM, WAIT, 0]]);
    assert_eq!(receiver.deadline(), None);

    let mut prompting = offered(10);
    out.clear();
    prompting.wait(&mut out);
    assert_eq!(sent(&out), [vec![0x7E, THEM, WAIT, 0]]);
}

/// Spec: m1/file-dump/header-no-reply
#[test]
fn a_header_with_no_reply_in_200_ms_is_followed_by_the_data() {
    let (mut sender, mut out) = sender(10, 10);
    out.clear();
    assert_eq!(sender.deadline(), Some(millis(200)));
    sender.on_timeout(millis(199), &mut out);
    assert_eq!(out, []);
    sender.on_timeout(millis(200), &mut out);
    assert_eq!(sent(&out)[0][..5], [0x7E, ME, 0x07, 0x02, 0]);
    assert_eq!(sender.deadline(), Some(millis(250)));
}

/// Spec: m1/file-dump/header-ack-number, m1/file-dump/next-on-ack,
/// m1/file-dump/packet-count, m1/file-dump/eof, m1/file-dump/eof-no-reply
#[test]
fn each_ack_brings_the_next_packet_and_the_last_brings_eof() {
    let (mut sender, _) = sender(130 * 112, 130 * 112);
    let mut out = reply(&mut sender, ACK, 0x55);
    for number in (0..=127).chain([0, 1]) {
        assert_eq!(sent(&out)[0][3..6], [0x02, number, 127]);
        out = reply(&mut sender, ACK, number);
    }
    assert_eq!(sent(&out), [vec![0x7E, ME, EOF, 1]]);
    assert_eq!(end(&out), completed(130 * 112));
    assert_eq!(sender.deadline(), None);
}

/// Spec: m1/file-dump/eof
#[test]
fn a_file_of_no_known_length_ends_where_its_source_does() {
    let (mut sender, _) = sender(115, 0);
    let out = reply(&mut sender, ACK, 0);
    // 112 stored bytes are 128 sent, the count one less.
    assert_eq!(sent(&out)[0][5], 127);
    let out = reply(&mut sender, ACK, 0);
    // 3 stored bytes are 4 sent.
    assert_eq!(sent(&out)[0][5], 3);
    let out = reply(&mut sender, ACK, 1);
    assert_eq!(sent(&out), [vec![0x7E, ME, EOF, 1]]);
    assert_eq!(end(&out), completed(115));
}

/// Spec: m1/file-dump/nak-resend, m1/file-dump/reply-number-mismatch
#[test]
fn a_nak_resends_and_another_number_aborts() {
    let (mut sender, _) = sender(300, 300);
    let first = sent(&reply(&mut sender, ACK, 0));
    assert_eq!(sent(&reply(&mut sender, NAK, 0)), first);
    for flag in [ACK, NAK] {
        let mut sender = sender.clone();
        let out = reply(&mut sender, flag, 1);
        assert_eq!(sent(&out), [vec![0x7E, ME, CANCEL, 0]]);
        assert_eq!(end(&out), failed(Failure::WrongNumber));
    }
}

#[test]
fn a_nak_before_any_data_sends_the_header_again() {
    let (mut sender, header) = sender(10, 10);
    let header = sent(&header);
    assert_eq!(sent(&reply(&mut sender, NAK, 0)), header);
    assert_eq!(sender.deadline(), Some(millis(201)));
    reply(&mut sender, WAIT, 0);
    assert_eq!(sent(&reply(&mut sender, NAK, 0)), header);
    assert_eq!(sender.deadline(), Some(millis(201)));
}

/// Spec: m1/file-dump/wait-after-header
#[test]
fn after_a_wait_to_the_header_no_data_goes_until_an_ack() {
    let (mut sender, _) = sender(10, 10);
    assert_eq!(reply(&mut sender, WAIT, 3), []);
    let mut out = Vec::new();
    sender.on_timeout(millis(3_600_000), &mut out);
    assert_eq!(out, []);
    assert_eq!(sent(&reply(&mut sender, ACK, 0))[0][3], 0x02);
}

/// Spec: m1/file-dump/wait-after-packet
#[test]
fn after_a_wait_to_a_packet_the_sender_holds_back() {
    let (mut sender, _) = sender(300, 300);
    let first = sent(&reply(&mut sender, ACK, 0));
    reply(&mut sender, WAIT, 9);
    assert_eq!(sender.deadline(), None);
    assert_eq!(sent(&reply(&mut sender, NAK, 0)), first);
    reply(&mut sender, WAIT, 0);
    assert_eq!(sent(&reply(&mut sender, ACK, 0))[0][4], 1);
    reply(&mut sender, WAIT, 0);
    let out = reply(&mut sender, CANCEL, 0);
    assert_eq!(end(&out), failed(Failure::Cancelled));
}

/// Spec: m1/file-dump/wait-illegal
#[test]
fn a_file_message_after_a_wait_aborts() {
    let (mut sender, _) = sender(10, 10);
    reply(&mut sender, WAIT, 0);
    let request = [0x7E, THEM, 0x07, 0x03, ME, b'M', b'I', b'D', b'I'];
    let mut out = Vec::new();
    sender.on_message(&data_bytes(&request)[..], millis(1), &mut out);
    assert_eq!(sent(&out), [vec![0x7E, ME, CANCEL, 0]]);
    assert_eq!(end(&out), failed(Failure::Unexpected));
}

/// Spec: m1/file-dump/cancel-aborts
#[test]
fn a_cancel_aborts_at_either_end() {
    let (mut sender, _) = sender(300, 300);
    reply(&mut sender, ACK, 0);
    let out = reply(&mut sender, CANCEL, 77);
    assert_eq!(
        (sent(&out).len(), end(&out)),
        (0, failed(Failure::Cancelled))
    );
    assert!(sender.is_finished());

    let mut receiver = receiving(300, Room::new());
    let out = deliver(&mut receiver, &[0x7E, ME, CANCEL, 77]);
    assert_eq!(end(&out), failed(Failure::Cancelled));
    assert!(receiver.is_idle());

    let mut refusing = receiving(300, Room::new());
    let mut out = Vec::new();
    refusing.refuse(&mut out);
    assert_eq!(sent(&out), [vec![0x7E, THEM, CANCEL, 0]]);
    assert_eq!(end(&out), failed(Failure::Stopped));
}

/// Spec: m1/file-dump/ack-good-packet, m1/file-dump/eof-ends-file
#[test]
fn good_packets_are_acknowledged_and_eof_ends_the_file() {
    for header_length in [200, 0] {
        let mut receiver = receiving(header_length, Room::new());
        let messages = messages(200);
        assert_eq!(
            sent(&deliver(&mut receiver, &messages[0])),
            [vec![0x7E, THEM, ACK, 0]]
        );
        assert_eq!(
            sent(&deliver(&mut receiver, &messages[1])),
            [vec![0x7E, THEM, ACK, 1]]
        );
        let out = deliver(&mut receiver, &eof());
        assert_eq!((sent(&out).len(), end(&out)), (0, completed(200)));
        assert_eq!(receiver.sink().unwrap().whole(), Some(bytes(200).collect()));
    }
}

#[test]
fn the_sink_is_taken_only_once_the_file_is_over() {
    let mut receiver = receiving(10, Room::new());
    deliver(&mut receiver, &messages(10)[0]);
    assert!(receiver.take_sink().is_none());
    assert_eq!(receiver.sink_mut().unwrap().calls, 1);
    deliver(&mut receiver, &eof());
    assert_eq!(receiver.take_sink().unwrap().whole().unwrap().len(), 10);
    assert!(receiver.sink().is_none());
}

#[test]
fn a_file_of_another_length_than_said_fails() {
    // Fewer: EOF comes early. More: a packet would pass the length.
    let mut short = receiving(200, Room::new());
    deliver(&mut short, &messages(200)[0]);
    assert_eq!(end(&deliver(&mut short, &eof())), failed(Failure::Length));

    let mut long = receiving(100, Room::new());
    let out = deliver(&mut long, &messages(200)[0]);
    assert_eq!(end(&out), failed(Failure::Length));
    assert_eq!(long.sink().unwrap().data.len(), 0);

    let (mut sender, _) = sender(10, 200);
    let out = reply(&mut sender, ACK, 0);
    assert_eq!(end(&out), failed(Failure::Length));
}

/// Spec: m1/file-dump/nak-bad-packet, m1/file-dump/nak-expects-same
#[test]
fn a_bad_packet_is_rejected_and_expected_again() {
    let mut receiver = receiving(200, Room::new());
    let messages = messages(200);
    let mut wrong = messages[0].clone();
    wrong[10] ^= 1;
    assert_eq!(
        sent(&deliver(&mut receiver, &wrong)),
        [vec![0x7E, THEM, NAK, 0]]
    );
    // Shorter than its byte count says.
    let short = &messages[0][..50];
    assert_eq!(
        sent(&deliver(&mut receiver, short)),
        [vec![0x7E, THEM, NAK, 0]]
    );
    assert_eq!(receiver.sink().unwrap().data.len(), 0);
    assert_eq!(
        sent(&deliver(&mut receiver, &messages[0])),
        [vec![0x7E, THEM, ACK, 0]]
    );
}

/// Spec: m1/file-dump/third-error
#[test]
fn the_third_error_in_a_row_cancels() {
    let mut receiver = receiving(300, Room::new());
    let messages = messages(300);
    let wrong = |index: usize| {
        let mut wrong = messages[index].clone();
        wrong[10] ^= 1;
        wrong
    };
    // Two errors, a good packet, and the count starts again.
    for (packet, good) in messages.iter().enumerate().take(2) {
        deliver(&mut receiver, &wrong(packet));
        deliver(&mut receiver, &wrong(packet));
        deliver(&mut receiver, good);
    }
    assert!(!receiver.is_idle());
    deliver(&mut receiver, &wrong(2));
    deliver(&mut receiver, &wrong(2));
    let out = deliver(&mut receiver, &wrong(2));
    assert_eq!(sent(&out), [vec![0x7E, THEM, CANCEL, 0]]);
    assert_eq!(end(&out), failed(Failure::BadData));
}

/// Spec: m1/file-dump/unexpected-number, m1/file-dump/ignore-after-cancel
#[test]
fn a_packet_out_of_turn_cancels_and_the_rest_is_ignored() {
    let mut receiver = receiving(300, Room::new());
    let messages = messages(300);
    let out = deliver(&mut receiver, &messages[1]);
    assert_eq!(sent(&out), [vec![0x7E, THEM, CANCEL, 0]]);
    assert_eq!(end(&out), failed(Failure::WrongNumber));
    for message in &messages {
        assert_eq!(deliver(&mut receiver, message), []);
    }
    let header = sent(&sender(0, 300).1).remove(0);
    assert!(matches!(
        deliver(&mut receiver, &header)[..],
        [Action::Offered(_)]
    ));
}

/// Spec: m1/file-dump/ignored-numbers
#[test]
fn the_numbers_of_wait_cancel_and_eof_are_ignored() {
    let mut receiver = receiving(10, Room::new());
    deliver(&mut receiver, &messages(10)[0]);
    let out = deliver(&mut receiver, &[0x7E, ME, EOF, 99]);
    assert_eq!(end(&out), completed(10));
    let mut receiver = receiving(10, Room::new());
    let out = deliver(&mut receiver, &[0x7E, ME, CANCEL, 99]);
    assert_eq!(end(&out), failed(Failure::Cancelled));
    let (mut sender, _) = sender(10, 10);
    reply(&mut sender, WAIT, 99);
    assert_eq!(sender.deadline(), None);
}

/// Spec: m1/file-dump/store-wait
#[test]
fn a_slow_store_sends_wait_and_then_ack() {
    let mut receiver = receiving(10, Room::answering(Stored::Pending));
    let messages = messages(10);
    let out = deliver(&mut receiver, &messages[0]);
    assert_eq!(sent(&out), [vec![0x7E, THEM, WAIT, 0]]);
    assert_eq!(receiver.deadline(), None);
    let mut out = Vec::new();
    receiver.mark_stored(millis(9000), &mut out);
    assert_eq!(sent(&out), [vec![0x7E, THEM, ACK, 0]]);
    assert_eq!(end(&deliver(&mut receiver, &eof())), completed(10));
}

/// Spec: m1/file-dump/memory-full
#[test]
fn a_full_receiver_cancels_also_on_the_last_packet() {
    let mut receiver = receiving(10, Room::answering(Stored::Full));
    let out = deliver(&mut receiver, &messages(10)[0]);
    assert_eq!(sent(&out), [vec![0x7E, THEM, CANCEL, 0]]);
    assert_eq!(end(&out), failed(Failure::Full));
}

/// Spec: m1/file-dump/default-extension
#[test]
fn the_extension_is_the_names_or_the_types() {
    let named = |text| Name::new(text).unwrap();
    assert_eq!(named("a.b.sty").extension(Type::MIDI), Some("sty"));
    for (file_type, recommended) in [
        (Type::MIDI, "MID"),
        (Type::MIDI_EX, "MEX"),
        (Type::ESEQ, "ESQ"),
        (Type::TEXT, "TXT"),
        (Type::BINARY, "BIN"),
    ] {
        assert_eq!(named("a").extension(file_type), Some(recommended));
    }
}
