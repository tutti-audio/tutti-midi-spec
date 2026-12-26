//! The Sample Dump clauses (M1 pp.36 to 39), from each end.

use assert_no_alloc::assert_no_alloc;
use tutti_midi1::{U14, data_types::U28};
use tutti_ump::reserved::MaybeReserved;
use tutti_universal_sysex::dumps::sample::{self, Receiver, Sender, from_signed, to_signed};
use tutti_universal_sysex::dumps::{Action, Failure, Sink, Stored, Transfer, Unreadable};
use tutti_universal_sysex::sample_dump::{Format, Header, LoopType, Period, WordNumber};

use super::*;

pub(crate) fn header(sample: u16, bits: u8, length: u32) -> Header {
    Header {
        sample: U14::new(sample).unwrap(),
        format: Format::new(bits).unwrap(),
        period: Period::new(22_676).unwrap(),
        length: WordNumber::new(length).unwrap(),
        loop_start: WordNumber::new(0).unwrap(),
        loop_end: WordNumber::new(length.saturating_sub(1)).unwrap(),
        loop_type: MaybeReserved::Value(LoopType::Off),
    }
}

/// The word at position `at` of the test's sample, of 16 bits.
pub(crate) fn word(at: u64) -> U28 {
    U28::new((at as u32).wrapping_mul(40_503) & 0xFFFF).unwrap()
}

pub(crate) type Words = std::iter::Map<std::ops::Range<u64>, fn(u64) -> U28>;

pub(crate) fn words(length: u32) -> Words {
    (0..u64::from(length)).map(word as fn(u64) -> U28)
}

type Out = Action<Header>;

fn sender(length: u32) -> (Sender<Words>, Vec<Action>) {
    let mut out = Vec::new();
    let sender = Sender::new(to(0), header(3, 16, length), words(length), at(0), &mut out);
    (sender, out)
}

/// A receiver that has accepted a dump of `length` words.
fn receiving(length: u32, room: Room<U28>) -> (Receiver<Room<U28>>, Vec<Out>) {
    let (_, header) = sender(length);
    let mut receiver = Receiver::new(to(0), IDLE);
    let mut out = Vec::new();
    receiver.on_message(&u7s(&sent(&header)[0])[..], at(0), &mut out);
    assert!(matches!(out[..], [Action::Offered(offered)] if offered.length.get() == length));
    out.clear();
    receiver.accept(room, at(0), &mut out);
    (receiver, out)
}

/// The data packets of a dump of `length` words, as sent open loop.
fn packets(length: u32) -> Vec<Vec<u8>> {
    let (mut sender, mut out) = sender(length);
    out.clear();
    let mut packets = Vec::new();
    while let Some(deadline) = sender.deadline() {
        sender.on_timeout(deadline, &mut out);
        packets.extend(sent(&take(&mut out)));
    }
    packets
}

fn give<K: Sink<U28>>(receiver: &mut Receiver<K>, message: &[u8]) -> Vec<Out> {
    let mut out = Vec::new();
    receiver.on_message(&u7s(message)[..], at(1), &mut out);
    out
}

fn reply(sender: &mut Sender<Words>, flag: u8, packet: u8) -> Vec<Action> {
    let mut out = Vec::new();
    sender.on_message(&handshake(0, flag, packet)[..], at(1), &mut out);
    out
}

/// The number of a data packet, and its checksum's correctness (M1 p.37).
fn number(message: &[u8]) -> u8 {
    assert_eq!(message[..3], [0x7E, 0x00, 0x02]);
    assert_eq!(message.len(), 125);
    let checksum = message[..124].iter().fold(0, |sum, byte| sum ^ byte);
    assert_eq!(message[124], checksum);
    message[3]
}

/// Spec: m1/sample-dump/header-first, m1/sample-dump/header-timeout,
/// m1/sample-dump/header-no-reply
#[test]
fn the_header_goes_first_and_data_after_two_seconds_without_a_reply() {
    let (mut sender, mut out) = sender(80);
    assert_eq!(sent(&out).len(), 1);
    assert_eq!(sent(&out)[0][..3], [0x7E, 0x00, 0x01]);
    out.clear();
    assert_eq!(sender.deadline(), Some(at(2000)));
    sender.on_timeout(at(1999), &mut out);
    assert_eq!(out, []);
    sender.on_timeout(at(2000), &mut out);
    assert_eq!(number(&sent(&out)[0]), 0);
    // Open loop: the next packet 20 ms later, and the end 20 ms after the last.
    assert_eq!(sender.deadline(), Some(at(2020)));
    out.clear();
    sender.on_timeout(at(2020), &mut out);
    assert_eq!(number(&sent(&out)[0]), 1);
    out.clear();
    sender.on_timeout(at(2040), &mut out);
    assert_eq!(end(&out), done(80));
    assert!(sender.is_done());
}

/// Spec: m1/sample-dump/header-ack, m1/sample-dump/send-and-listen
#[test]
fn each_ack_brings_the_next_packet() {
    let (mut sender, _) = sender(80);
    // The number of the ACK to the header says nothing.
    let out = reply(&mut sender, ACK, 0x55);
    assert_eq!(number(&sent(&out)[0]), 0);
    let out = reply(&mut sender, ACK, 0);
    assert_eq!(number(&sent(&out)[0]), 1);
    assert_eq!(end(&reply(&mut sender, ACK, 1)), done(80));
}

/// Spec: m1/sample-dump/header-cancel, m1/sample-dump/cancel-packet
#[test]
fn a_cancel_aborts_the_dump_at_either_end() {
    let (mut early, _) = sender(80);
    let out = reply(&mut early, CANCEL, 0);
    assert_eq!(
        (end(&out), sent(&out).len()),
        (failed(Failure::Cancelled), 0)
    );
    assert!(early.is_done());

    let (mut late, _) = sender(80);
    reply(&mut late, ACK, 0);
    reply(&mut late, ACK, 0);
    let mut out = Vec::new();
    late.cancel(&mut out);
    // The CANCEL carries the number of the packet the dump stops at.
    assert_eq!(sent(&out), [vec![0x7E, 0x00, CANCEL, 1]]);
    assert_eq!(end(&out), failed(Failure::Stopped));

    let (mut receiver, _) = receiving(80, Room::new());
    let out = give(&mut receiver, &[0x7E, 0x00, CANCEL, 0]);
    assert_eq!(end(&out), failed(Failure::Cancelled));
}

/// Spec: m1/sample-dump/header-wait
#[test]
fn a_wait_to_the_header_pauses_with_no_limit() {
    let (mut sender, _) = sender(80);
    assert_eq!(reply(&mut sender, WAIT, 0), []);
    assert_eq!(sender.deadline(), None);
    let mut out = Vec::new();
    sender.on_timeout(at(3_600_000), &mut out);
    assert_eq!(out, []);
    assert_eq!(number(&sent(&reply(&mut sender, ACK, 0))[0]), 0);
}

/// Spec: m1/sample-dump/packet-wait
#[test]
fn a_wait_to_a_packet_pauses_until_ack_nak_or_cancel() {
    let (mut sender, _) = sender(120);
    let first = sent(&reply(&mut sender, ACK, 0));
    reply(&mut sender, WAIT, 0);
    assert_eq!(sender.deadline(), None);
    assert_eq!(sent(&reply(&mut sender, NAK, 0)), first);
    reply(&mut sender, WAIT, 0);
    assert_eq!(number(&sent(&reply(&mut sender, ACK, 0))[0]), 1);
    reply(&mut sender, WAIT, 1);
    assert_eq!(
        end(&reply(&mut sender, CANCEL, 1)),
        failed(Failure::Cancelled)
    );
}

/// Spec: m1/sample-dump/wait-illegal
#[test]
fn another_dump_message_after_a_wait_aborts() {
    let (mut sender, _) = sender(80);
    reply(&mut sender, ACK, 0);
    reply(&mut sender, WAIT, 0);
    let mut out = Vec::new();
    // A Dump Request is no handshake.
    sender.on_message(&u7s(&[0x7E, 0x00, 0x03, 0x01, 0x00])[..], at(1), &mut out);
    assert_eq!(sent(&out), [vec![0x7E, 0x00, CANCEL, 0]]);
    assert_eq!(end(&out), failed(Failure::Unexpected));
}

/// Spec: m1/sample-dump/nak-resend, m1/sample-dump/nak-other-number
#[test]
fn a_nak_resends_only_the_packet_it_names() {
    let (mut sender, _) = sender(120);
    let first = sent(&reply(&mut sender, ACK, 0));
    assert_eq!(sent(&reply(&mut sender, NAK, 0)), first);
    assert_eq!(reply(&mut sender, NAK, 5), []);
    // An ACK of another number is an old one.
    assert_eq!(reply(&mut sender, ACK, 5), []);
    assert_eq!(number(&sent(&reply(&mut sender, ACK, 0))[0]), 1);
}

/// Spec: m1/sample-dump/packet-count
#[test]
fn packet_numbers_wrap_after_127() {
    let packets = packets(130 * 40);
    let numbers: Vec<u8> = packets.iter().map(|packet| number(packet)).collect();
    let expected: Vec<u8> = (0..=127).chain([0, 1]).collect();
    assert_eq!(numbers, expected);
}

/// Spec: m1/sample-dump/last-packet-padded
#[test]
fn the_last_packet_is_filled_with_zeros() {
    let packets = packets(41);
    assert_eq!(packets.len(), 2);
    assert_eq!(number(&packets[1]), 1);
    // Word 40 is 40 * 40503 mod 65536 = 0xB898, in three bytes left-justified (M1 p.39).
    assert_eq!(packets[1][4..7], [0x5C, 0x26, 0x00]);
    assert!(packets[1][7..124].iter().all(|&byte| byte == 0));
}

/// Spec: m1/sample-dump/offset-binary
#[test]
fn a_word_is_offset_binary() {
    let format = Format::new(16).unwrap();
    assert_eq!(from_signed(format, -32_768), U28::new(0));
    assert_eq!(from_signed(format, 32_767), U28::new(0xFFFF));
    assert_eq!(from_signed(format, 0), U28::new(0x8000));
    assert_eq!(from_signed(format, -32_769), None);
    assert_eq!(from_signed(format, 32_768), None);
    assert_eq!(to_signed(format, U28::new(0).unwrap()), -32_768);
    assert_eq!(to_signed(format, U28::new(0xFFFF).unwrap()), 32_767);
    let widest = Format::new(28).unwrap();
    assert_eq!(from_signed(widest, i32::MAX), None);
}

/// Spec: m1/sample-dump/request-dump, m1/sample-dump/request-out-of-range
#[test]
fn a_request_for_a_sample_in_range_is_answered_with_its_dump() {
    let library =
        |number: U14| (number.get() < 4).then(|| (header(number.get(), 16, 40), words(40)));
    let mut asking = Receiver::<Room<U28>>::new(to(0), IDLE);
    let mut out = Vec::new();
    asking.request(U14::new(3).unwrap(), at(0), &mut out);
    let request = sent(&out)[0].clone();
    assert_eq!(request, [0x7E, 0x00, 0x03, 0x03, 0x00]);
    assert_eq!(asking.deadline(), Some(at(2000)));

    let mut answer = Vec::new();
    let sender = Sender::answer(to(0), &u7s(&request)[..], library, at(0), &mut answer);
    assert!(sender.is_some());
    assert_eq!(sent(&answer)[0][..5], [0x7E, 0x00, 0x01, 0x03, 0x00]);

    answer.clear();
    let out_of_range = u7s(&[0x7E, 0x00, 0x03, 0x04, 0x00]);
    assert!(Sender::answer(to(0), &out_of_range[..], library, at(0), &mut answer).is_none());
    // Another device's request is not for this one.
    let other = u7s(&[0x7E, 0x01, 0x03, 0x03, 0x00]);
    assert!(Sender::answer(to(0), &other[..], library, at(0), &mut answer).is_none());
    assert_eq!(answer, []);

    out.clear();
    asking.on_timeout(at(2000), &mut out);
    assert_eq!(end(&out), failed(Failure::NoReply));
}

/// Spec: m1/sample-dump/header-reply
#[test]
fn an_offered_header_is_answered_within_the_senders_time() {
    let (_, header) = sender(80);
    let header = u7s(&sent(&header)[0]);
    let offered = || {
        let mut receiver = Receiver::<Room<U28>>::new(to(0), IDLE);
        let mut out = Vec::new();
        receiver.on_message(&header[..], at(0), &mut out);
        receiver
    };

    let mut slow = offered();
    let mut out = Vec::new();
    assert_eq!(slow.deadline(), Some(at(1000)));
    slow.on_timeout(at(1000), &mut out);
    assert_eq!(sent(&out), [vec![0x7E, 0x00, WAIT, 0]]);
    assert_eq!(slow.deadline(), None);

    out.clear();
    slow.accept(Room::new(), at(5000), &mut out);
    assert_eq!(sent(&out), [vec![0x7E, 0x00, ACK, 0]]);

    out.clear();
    offered().refuse(&mut out);
    assert_eq!(sent(&out), [vec![0x7E, 0x00, CANCEL, 0]]);
    assert_eq!(end(&out), failed(Failure::Stopped));
}

/// Spec: m1/sample-dump/ack-packet, m1/sample-dump/checksum-ack,
/// m1/sample-dump/last-packet-handshake
#[test]
fn every_good_packet_is_acknowledged_by_its_number() {
    let (mut receiver, _) = receiving(90, Room::new());
    let packets = packets(90);
    for (at, packet) in packets.iter().enumerate() {
        let out = give(&mut receiver, packet);
        assert_eq!(sent(&out), [vec![0x7E, 0x00, ACK, at as u8]]);
        assert_eq!(end(&out), if at == 2 { done(90) } else { None });
    }
    let room = receiver.sink().unwrap();
    assert_eq!(room.whole(), Some(words(90).collect()));
}

/// Spec: m1/sample-dump/nak-packet, m1/sample-dump/checksum-nak
#[test]
fn a_packet_with_a_wrong_checksum_is_rejected_by_its_number() {
    let (mut receiver, _) = receiving(90, Room::new());
    let packets = packets(90);
    let mut wrong = packets[0].clone();
    wrong[10] ^= 1;
    let out = give(&mut receiver, &wrong);
    assert_eq!(sent(&out), [vec![0x7E, 0x00, NAK, 0]]);
    assert_eq!(receiver.sink().unwrap().data.len(), 0);
    // A packet cut short is as bad.
    let out = give(&mut receiver, &packets[0][..60]);
    assert_eq!(sent(&out), [vec![0x7E, 0x00, NAK, 0]]);
    let out = give(&mut receiver, &packets[0]);
    assert_eq!(sent(&out), [vec![0x7E, 0x00, ACK, 0]]);
}

/// Spec: m1/sample-dump/packet-resent
#[test]
fn a_repeated_packet_is_acknowledged_and_stored_once() {
    let (mut receiver, _) = receiving(120, Room::new());
    let packets = packets(120);
    give(&mut receiver, &packets[0]);
    let out = give(&mut receiver, &packets[0]);
    assert_eq!(sent(&out), [vec![0x7E, 0x00, ACK, 0]]);
    assert_eq!(receiver.sink().unwrap().calls, 1);
}

/// Spec: m1/sample-dump/number-mismatch-ignored
#[test]
fn a_sender_that_goes_on_after_a_nak_has_its_bad_packet_stored() {
    let (mut receiver, _) = receiving(120, Room::new());
    let packets = packets(120);
    give(&mut receiver, &packets[0]);
    let mut wrong = packets[1].clone();
    // The lowest bit sent of word 40.
    wrong[6] ^= 0x20;
    assert_eq!(
        sent(&give(&mut receiver, &wrong)),
        [vec![0x7E, 0x00, NAK, 1]]
    );
    // Not packet 1 again: it goes on as if the checksum had matched.
    let out = give(&mut receiver, &packets[2]);
    assert_eq!(sent(&out), [vec![0x7E, 0x00, ACK, 2]]);
    assert_eq!(
        end(&out),
        Some(Ok(Transfer {
            count: 120,
            missing: 0,
            damaged: 40
        }))
    );
    assert!(!end(&out).unwrap().unwrap().is_complete());
    let got = receiver.sink().unwrap().whole().unwrap();
    assert_eq!(got[40], U28::new(word(40).get() ^ 1).unwrap());
    let right: Vec<U28> = words(120).collect();
    assert_eq!((&got[..40], &got[41..]), (&right[..40], &right[41..]));
}

#[test]
fn a_bad_packet_that_is_sent_again_or_cut_short_is_not_stored() {
    // Sent again: the good one replaces it.
    let (mut receiver, _) = receiving(80, Room::new());
    let packets = packets(80);
    let mut wrong = packets[0].clone();
    wrong[10] ^= 1;
    give(&mut receiver, &wrong);
    give(&mut receiver, &packets[0]);
    let out = give(&mut receiver, &packets[1]);
    assert_eq!(end(&out), done(80));
    assert_eq!(receiver.sink().unwrap().whole(), Some(words(80).collect()));

    // Too long: it is not known which of its bytes are the data.
    let (mut receiver, _) = receiving(80, Room::new());
    let mut long = packets[0].clone();
    long.push(0);
    give(&mut receiver, &long);
    let out = give(&mut receiver, &packets[1]);
    assert_eq!(receiver.sink().unwrap().data[0], None);
    assert_eq!(end(&out).unwrap().unwrap().missing, 40);

    // Cut short: there is nothing whole to keep, and its words are missing.
    let (mut receiver, _) = receiving(80, Room::new());
    give(&mut receiver, &packets[0][..60]);
    let out = give(&mut receiver, &packets[1]);
    assert_eq!(
        end(&out),
        Some(Ok(Transfer {
            count: 40,
            missing: 40,
            damaged: 0
        }))
    );
}

#[test]
fn a_nak_before_any_data_sends_the_header_again() {
    let (mut sender, header) = sender(80);
    let header = sent(&header);
    assert_eq!(sent(&reply(&mut sender, NAK, 0)), header);
    assert_eq!(sender.deadline(), Some(at(2001)));
    reply(&mut sender, WAIT, 0);
    assert_eq!(sent(&reply(&mut sender, NAK, 0)), header);
    assert_eq!(sender.deadline(), Some(at(2001)));
}

#[test]
fn a_lost_packet_leaves_a_hole_and_the_dump_goes_on() {
    let (mut receiver, _) = receiving(120, Room::new());
    let packets = packets(120);
    give(&mut receiver, &packets[0]);
    let out = give(&mut receiver, &packets[2]);
    assert_eq!(sent(&out), [vec![0x7E, 0x00, ACK, 2]]);
    assert_eq!(
        end(&out),
        Some(Ok(Transfer {
            count: 80,
            missing: 40,
            damaged: 0
        }))
    );
    let data = &receiver.sink().unwrap().data;
    assert!(data[40..80].iter().all(Option::is_none));
    assert_eq!(data[80], Some(word(80)));
}

#[test]
fn a_packet_from_far_back_is_left_alone() {
    let (mut receiver, _) = receiving(120, Room::new());
    let packets = packets(120);
    give(&mut receiver, &packets[0]);
    // Number 100 is 99 ahead of the packet expected, so an old one.
    let mut old = packets[1].clone();
    old[124] ^= old[3] ^ 100;
    old[3] = 100;
    assert_eq!(give(&mut receiver, &old), []);
    assert_eq!(
        sent(&give(&mut receiver, &packets[1])),
        [vec![0x7E, 0x00, ACK, 1]]
    );
}

/// Spec: m1/sample-dump/memory-full
#[test]
fn a_full_receiver_cancels() {
    let (mut receiver, _) = receiving(80, Room::answering(Stored::Full));
    let out = give(&mut receiver, &packets(80)[0]);
    assert_eq!(sent(&out), [vec![0x7E, 0x00, CANCEL, 0]]);
    assert_eq!(end(&out), failed(Failure::Full));
}

#[test]
fn a_busy_sink_makes_the_sender_wait() {
    let (mut receiver, _) = receiving(40, Room::answering(Stored::Busy));
    let out = give(&mut receiver, &packets(40)[0]);
    assert_eq!(sent(&out), [vec![0x7E, 0x00, WAIT, 0]]);
    assert_eq!(end(&out), None);
    assert_eq!(receiver.deadline(), None);
    let mut out = Vec::new();
    receiver.stored(at(9000), &mut out);
    assert_eq!(sent(&out), [vec![0x7E, 0x00, ACK, 0]]);
    assert_eq!(end(&out), done(40));
}

#[test]
fn the_sink_is_taken_only_once_the_dump_is_over() {
    let (mut receiver, _) = receiving(80, Room::new());
    let packets = packets(80);
    give(&mut receiver, &packets[0]);
    assert!(receiver.take_sink().is_none());
    assert_eq!(receiver.sink_mut().unwrap().calls, 1);
    give(&mut receiver, &packets[1]);
    assert_eq!(receiver.take_sink().unwrap().whole().unwrap().len(), 80);
    assert!(receiver.sink().is_none());
}

#[test]
fn a_silent_sender_and_a_short_source_end_the_dump() {
    let (mut receiver, _) = receiving(80, Room::new());
    let mut out = Vec::new();
    receiver.on_timeout(at(0) + IDLE, &mut out);
    assert_eq!(end(&out), failed(Failure::NoReply));
    assert!(receiver.is_idle());

    let mut out = Vec::new();
    let mut sender = Sender::new(to(0), header(0, 16, 80), words(10), at(0), &mut out);
    out.clear();
    sender.on_timeout(at(2000), &mut out);
    assert_eq!(end(&out), failed(Failure::Source));
    assert_eq!(sent(&out), [vec![0x7E, 0x00, CANCEL, 0]]);

    struct Broken;
    impl tutti_universal_sysex::dumps::Source<U28> for Broken {
        fn read(&mut self, _: &mut [U28]) -> Result<usize, Unreadable> {
            Err(Unreadable)
        }
    }
    let mut out = Vec::new();
    let mut sender = Sender::new(to(0), header(0, 16, 80), Broken, at(0), &mut out);
    sender.on_timeout(at(2000), &mut out);
    assert_eq!(end(&out), failed(Failure::Source));
}

/// One place for the actions of a call, which adds two at most.
struct Two<H>([Option<Action<H>>; 2]);

impl<H> Extend<Action<H>> for Two<H> {
    fn extend<I: IntoIterator<Item = Action<H>>>(&mut self, actions: I) {
        for action in actions {
            let slot = self.0.iter_mut().find(|slot| slot.is_none());
            *slot.expect("a call adds two actions at most") = Some(action);
        }
    }
}

/// Checks each word as it comes and keeps none.
struct Check(u64);

impl Sink<U28> for Check {
    fn store(&mut self, at: u64, data: &[U28]) -> Stored {
        assert_eq!(at, self.0);
        for (at, got) in (at..).zip(data) {
            assert_eq!(*got, word(at));
        }
        self.0 += data.len() as u64;
        Stored::Stored
    }
}

#[test]
fn a_million_words_stream_through_without_allocating() {
    const LENGTH: u32 = 1_000_000;
    let mut to_receiver = Two([None, None]);
    let mut to_sender: Two<Header> = Two([None, None]);
    let mut receiver = Receiver::<Check>::new(to(0), IDLE);
    let ends = assert_no_alloc(|| {
        let mut sender = Sender::new(
            to(0),
            header(0, 16, LENGTH),
            words(LENGTH),
            at(0),
            &mut to_receiver,
        );
        let mut ends = [None, None];
        while ends.iter().any(Option::is_none) {
            // With nothing on the way the transfer has stopped short.
            if to_receiver.0.iter().all(Option::is_none) && to_sender.0.iter().all(Option::is_none)
            {
                break;
            }
            for action in std::mem::take(&mut to_receiver.0).into_iter().flatten() {
                match action {
                    Action::Send(message) => {
                        receiver.on_message(message.as_slice(), at(0), &mut to_sender);
                    }
                    Action::Done(end) => ends[0] = Some(end),
                    Action::Offered(never) => match never {},
                }
            }
            for action in std::mem::take(&mut to_sender.0).into_iter().flatten() {
                match action {
                    Action::Send(message) => {
                        sender.on_message(message.as_slice(), at(0), &mut to_receiver);
                    }
                    Action::Offered(_) => receiver.accept(Check(0), at(0), &mut to_sender),
                    Action::Done(end) => ends[1] = Some(end),
                }
            }
        }
        ends
    });
    assert_eq!(ends, [done(LENGTH.into()), done(LENGTH.into())]);
    assert_eq!(receiver.sink().unwrap().0, u64::from(LENGTH));
}

fn sustain_target() -> tutti_universal_sysex::sample_dump::LoopTarget {
    use tutti_universal_sysex::sample_dump::{LoopNumber, LoopTarget};
    LoopTarget::Loop(LoopNumber::new(0).unwrap())
}

/// Spec: m1/sample-dump/loop-zero-is-sustain
#[test]
fn loop_zero_is_the_sustain_loop_of_the_header() {
    let mut dumped = header(2, 16, 100);
    let mut change = sample::sustain_loop(&dumped);
    assert_eq!(change.target, sustain_target());
    assert_eq!(
        (change.start, change.end, change.loop_type),
        (dumped.loop_start, dumped.loop_end, dumped.loop_type)
    );
    change.start = WordNumber::new(10).unwrap();
    change.end = WordNumber::new(90).unwrap();
    change.loop_type = MaybeReserved::Value(LoopType::Forward);

    let mut other_sample = change;
    other_sample.sample = U14::new(3).unwrap();
    assert!(!sample::set_sustain_loop(&mut dumped, &other_sample));
    let mut other_loop = change;
    other_loop.target = tutti_universal_sysex::sample_dump::LoopTarget::All;
    assert!(!sample::set_sustain_loop(&mut dumped, &other_loop));
    assert_eq!(dumped, header(2, 16, 100));

    assert!(sample::set_sustain_loop(&mut dumped, &change));
    assert_eq!(
        (dumped.loop_start, dumped.loop_end, dumped.loop_type),
        (change.start, change.end, change.loop_type)
    );
}
