//! `messages` and `message_len`, which cut a batch of packets into the messages that must stay
//! together (M2-104 §7.7.1 and the assemblers' framing), and that cutting allocates nothing.

use core::num::NonZeroU16;
use tutti_midi1::system;
use tutti_ump::flex;
use tutti_ump::sysex7;
use tutti_ump::utility;

use tutti_ump::flex::Data;
use tutti_ump::mixed_data_set::{Header, MfrId, Packet, Payload, ValidBytes};
use tutti_ump::stream::{self, Stream};

use tutti_midi1::data_types::U4;
use tutti_ump::Form;
use tutti_ump::assembler::message_len;
use tutti_ump::assembler::messages;
use tutti_ump::assembler::prefix_len;
use tutti_ump::{Group, Message, Ump};

const GROUP: Group = Group::MIN;

fn sysex7(status: Form) -> Ump {
    Ump::from(Message::SysEx7(
        GROUP,
        sysex7::Packet::new(status, &[1, 2]).unwrap(),
    ))
}

/// A SysEx 8 packet of one data byte (message type 5, `# of bytes` 2: the Stream ID and the byte).
fn sysex8(status: Form, stream: u8) -> Ump {
    let status = u32::from(status as u8);
    Ump::masked([
        0x5000_0000 | status << 20 | 2 << 16 | u32::from(stream) << 8 | 1,
        0,
        0,
        0,
    ])
}

fn name(at: Form) -> Ump {
    Ump::from(Message::Stream(Stream::EndpointName(stream::Packet {
        form: at,
        bytes: [b'a'; 14],
    })))
}

fn note() -> Ump {
    Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0])
}

fn span_lengths(batch: &[Ump]) -> Vec<usize> {
    messages(batch, |ump| *ump).map(<[Ump]>::len).collect()
}

#[test]
fn a_sysex7_sequence_from_start_to_end_is_one_message() {
    use Form::{Continue, End, Start};
    let batch = [
        sysex7(Start),
        sysex7(Continue),
        sysex7(Continue),
        sysex7(End),
        note(),
    ];
    assert_eq!(span_lengths(&batch), [4, 1]);
}

#[test]
fn a_complete_packet_is_a_message_of_one() {
    let batch = [sysex7(Form::Complete), note(), note()];
    assert_eq!(span_lengths(&batch), [1, 1, 1]);
}

#[test]
fn a_sequence_the_batch_ends_inside_ends_with_the_batch() {
    use Form::{Continue, Start};
    assert_eq!(
        span_lengths(&[note(), sysex7(Start), sysex7(Continue)]),
        [1, 2]
    );
}

/// Spec: m2-104/7.7.1#3
#[test]
fn a_sequence_another_message_interrupts_ends_before_it() {
    use Form::{Continue, Start};
    let batch = [sysex7(Start), sysex7(Continue), note(), sysex7(Continue)];
    assert_eq!(span_lengths(&batch), [2, 1, 1]);
}

#[test]
fn a_continuation_or_end_with_no_start_is_a_message_of_one() {
    use Form::{Continue, End};
    assert_eq!(span_lengths(&[sysex7(Continue), sysex7(End)]), [1, 1]);
}

/// Spec: m2-104/7.8#1
#[test]
fn interleaved_sysex8_streams_are_one_message_until_both_close() {
    use Form::{End, Start};
    let batch = [
        sysex8(Start, 1),
        sysex8(Start, 2),
        sysex8(End, 2),
        sysex8(End, 1),
        note(),
    ];
    assert_eq!(span_lengths(&batch), [4, 1]);
    let one_left_open = [sysex8(Start, 1), sysex8(Start, 2), sysex8(End, 2)];
    assert_eq!(
        span_lengths(&one_left_open),
        [3],
        "the batch ends inside stream 1"
    );
}

#[test]
fn the_messages_iterator_clones_at_its_place() {
    use Form::{End, Start};
    let batch = [sysex7(Start), sysex7(End), note()];
    let mut spans = messages(&batch, |ump| *ump);
    assert_eq!(spans.next().map(<[Ump]>::len), Some(2));
    let rest = spans.clone();
    assert_eq!(spans.map(<[Ump]>::len).collect::<Vec<_>>(), [1]);
    assert_eq!(rest.map(<[Ump]>::len).collect::<Vec<_>>(), [1]);
}

/// A SysEx7 message is taken whole or not at all, and nothing after the first that does not fit.
#[test]
fn a_prefix_holds_whole_messages_within_the_budget() {
    use Form::{End, Start};
    // A note is two words and each SysEx7 packet two: messages of 2, 4 and 2 words.
    let batch = [note(), sysex7(Start), sysex7(End), note()];
    let words = |budget| prefix_len(&batch, |ump| *ump, budget, |ump| ump.words().len());
    for (budget, packets) in [(0, 0), (1, 0), (2, 1), (5, 1), (6, 3), (7, 3), (8, 4)] {
        assert_eq!(words(budget), packets, "{budget} words");
    }
    // By packets, a cost of one each.
    assert_eq!(prefix_len(&batch, |ump| *ump, 2, |_| 1), 1);
    assert_eq!(prefix_len(&batch[1..], |ump| *ump, 1, |_| 1), 0);
    // A cost that would overflow ends the prefix.
    assert_eq!(
        prefix_len(&batch, |ump| *ump, usize::MAX, |_| usize::MAX),
        1
    );
}

/// Spec: m2-104/7.7.1#2
#[test]
fn a_real_time_message_inside_a_sysex7_sequence_belongs_to_it() {
    use Form::{End, Start};
    let clock = Ump::from(Message::System(
        Group::MIN,
        system::Message::RealTime(system::RealTime::TimingClock),
    ));
    let batch = [sysex7(Start), clock, sysex7(End), clock];
    assert_eq!(span_lengths(&batch), [3, 1]);
}

/// Spec: m2-104/7.7.1#4
#[test]
fn a_packet_of_another_group_inside_a_sequence_belongs_to_it() {
    use Form::{End, Start};
    let elsewhere = Ump::masked([0x4191_3C00, 0x8000_0000, 0, 0]);
    let batch = [sysex7(Start), elsewhere, sysex7(End)];
    assert_eq!(span_lengths(&batch), [3]);
    let same_group = note();
    assert_eq!(
        span_lengths(&[sysex7(Start), same_group, sysex7(End)]),
        [1, 1, 1]
    );
}

/// Spec: m2-104/7.7.1#3
#[test]
fn midi_time_code_on_the_sequences_group_ends_it_but_real_time_does_not() {
    use Form::{End, Start};
    let mtc = Ump::from(Message::System(
        Group::MIN,
        system::Message::Common(system::Common::QuarterFrame(
            system::QuarterFrame::from_data(tutti_midi1::U7::new(0x21).unwrap()),
        )),
    ));
    assert_eq!(span_lengths(&[sysex7(Start), mtc, sysex7(End)]), [1, 1, 1]);
}

#[test]
fn a_ump_stream_message_inside_a_sequence_belongs_to_it() {
    use Form::{End, Start};
    let stream = Ump::from(Message::Stream(Stream::StartOfClip));
    assert_eq!(span_lengths(&[sysex7(Start), stream, sysex7(End)]), [3]);
}

#[test]
fn a_ninth_open_sequence_ends_the_message_before_it() {
    use Form::Start;
    let batch: Vec<_> = (0..9).map(|stream| sysex8(Start, stream)).collect();
    assert_eq!(span_lengths(&batch), [8, 1]);
}

#[test]
fn a_jr_clock_inside_a_flex_text_belongs_to_it() {
    let text = |form| {
        Ump::from(Message::FlexData(
            GROUP,
            Data::from(flex::Packet {
                address: flex::Address::Group,
                status: flex::Status::Performance(flex::PerformanceStatus::Lyrics),
                form,
                bytes: [b'a'; 12],
            }),
        ))
    };
    let clock = Ump::from(Message::Utility(utility::Utility::Jr(utility::Jr::Clock(
        utility::Timestamp::new(9),
    ))));
    assert_eq!(
        span_lengths(&[text(Form::Start), clock, text(Form::End)]),
        [3]
    );
}

#[test]
fn a_sysex8_sequence_is_closed_by_its_own_stream() {
    use Form::{Continue, End, Start};
    let batch = [sysex8(Start, 7), sysex8(Continue, 7), sysex8(End, 7)];
    assert_eq!(span_lengths(&batch), [3]);
}

#[test]
fn a_utility_packet_inside_a_sequence_belongs_to_it_and_one_after_it_does_not() {
    use Form::{End, Start};
    let stamp = Ump::from(Message::Utility(utility::Utility::Jr(
        utility::Jr::Timestamp(utility::Timestamp::new(5)),
    )));
    let batch = [sysex7(Start), stamp, sysex7(End), stamp, note()];
    assert_eq!(span_lengths(&batch), [3, 1, 1]);
}

#[test]
fn a_stream_text_is_one_message_from_start_to_end() {
    let batch = [
        name(Form::Start),
        name(Form::Continue),
        name(Form::End),
        name(Form::Complete),
    ];
    assert_eq!(span_lengths(&batch), [3, 1]);
}

#[test]
fn a_flex_text_is_one_message_from_start_to_end() {
    let text = |form| {
        Ump::from(Message::FlexData(
            GROUP,
            Data::from(flex::Packet {
                address: flex::Address::Group,
                status: flex::Status::Performance(flex::PerformanceStatus::Lyrics),
                form,
                bytes: [b'a'; 12],
            }),
        ))
    };
    assert_eq!(
        span_lengths(&[text(Form::Start), text(Form::End), text(Form::Complete)]),
        [2, 1]
    );
}

#[test]
fn a_mixed_data_chunk_is_its_header_and_the_payloads_it_declares() {
    let header = Ump::from(Message::MixedDataSet(
        GROUP,
        Packet::Header(Header {
            mds_id: U4::new(3).unwrap(),
            number_of_valid_bytes: ValidBytes::from_data_len(30).unwrap(),
            chunks: NonZeroU16::new(1),
            number_of_this_chunk: NonZeroU16::new(1),
            manufacturer_id: MfrId::new(0x41).unwrap(),
            device_id: 0,
            sub_id_1: 0,
            sub_id_2: 0,
        }),
    ));
    let payload = Ump::from(Message::MixedDataSet(
        GROUP,
        Packet::Payload(Payload {
            mds_id: U4::new(3).unwrap(),
            bytes: [0; 14],
        }),
    ));
    // 30 data bytes are 3 payload packets.
    let batch = [header, payload, payload, payload, payload, note()];
    assert_eq!(span_lengths(&batch), [4, 1, 1]);
    assert_eq!(
        span_lengths(&batch[..3]),
        [3],
        "a chunk the batch ends inside ends with it"
    );
}

#[test]
fn message_len_is_zero_for_no_items_and_the_first_message_otherwise() {
    use Form::{End, Start};
    assert_eq!(message_len::<Ump>(&[], |ump| *ump), 0);
    let batch = [sysex7(Start), sysex7(End), note()];
    assert_eq!(message_len(&batch, |ump| *ump), 2);
    assert_eq!(message_len(&batch[2..], |ump| *ump), 1);
}

/// A framed message of several packets and two lone packets are cut as three messages
/// (M2-104 section 7.7.1 framing), walked to the end and again from a clone of the iterator,
/// and neither walk allocates or frees.
/// Spec: m2-104/7.7.1#1
#[test]
fn cutting_a_batch_into_messages_allocates_nothing() {
    let note = Ump::masked([0x4090_3C00, 0x8000_0000, 0, 0]);
    let batch = [sysex7(Form::Start), sysex7(Form::End), note, note];
    let (mut lens, mut again) = ([0; 3], 0);
    assert_no_alloc::assert_no_alloc(|| {
        let cuts = messages(&batch, |p| *p);
        again = cuts.clone().count();
        for (slot, message) in lens.iter_mut().zip(cuts) {
            *slot = message.len();
        }
    });
    assert_eq!(lens, [2, 1, 1]);
    assert_eq!(again, 3);
}
