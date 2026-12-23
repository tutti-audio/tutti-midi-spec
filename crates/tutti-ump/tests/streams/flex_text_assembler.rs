//! `TextAssembler`: M2-104 section 7.5.9 (UTF-8 text, zero padding only in
//! a Complete or End packet) and section 7.5.2 (what may sit between a Start and
//! its End), checked against packets built from the spec's fields, not only
//! against the writer.

use core::str::FromStr;
use tutti_midi1::system::{self, Common, RealTime};
use tutti_ump::Form;
use tutti_ump::assembler::Step;
use tutti_ump::flex;
use tutti_ump::flex::{Data, SetTempo, Setup, TextAssembler};
use tutti_ump::unicode::BoundedText;
use tutti_ump::utility::{Jr, Timestamp, Utility};
use tutti_ump::{Group, Message, Ump};
use tutti_units::Losses;

const GROUP_0: Group = Group::new(0).unwrap();

fn packet(group: Group, status: flex::Status, form: Form, bytes: &[u8]) -> Ump {
    let mut padded = [0u8; 12];
    padded[..bytes.len()].copy_from_slice(bytes);
    Ump::from(Message::FlexData(
        group,
        Data::from(flex::Packet {
            address: flex::Address::Group,
            status,
            form,
            bytes: padded,
        }),
    ))
}

const LYRICS: flex::Status = flex::Status::Performance(flex::PerformanceStatus::Lyrics);

fn assembler(simultaneous: usize) -> TextAssembler<Vec<u8>, 64> {
    TextAssembler::new(vec![0; 64 * simultaneous], simultaneous).unwrap()
}

/// The text a push completes, if it does.
fn text<const N: usize>(a: &mut TextAssembler<Vec<u8>, N>, ump: Ump) -> Option<String> {
    match a.push(ump) {
        Step::Complete(t) => Some(t.text.to_owned()),
        _ => None,
    }
}

fn feed<const N: usize>(
    a: &mut TextAssembler<Vec<u8>, N>,
    umps: impl IntoIterator<Item = Ump>,
) -> Vec<String> {
    umps.into_iter().filter_map(|u| text(a, u)).collect()
}

/// Every length from empty to past five packets comes back whole, including a
/// text whose multi-byte characters straddle the 12-byte packets (a packet may
/// end inside a character, 7.5.9: the reader joins the bytes before it decodes).
#[test]
fn a_written_text_reads_back_whole() {
    let mut a = TextAssembler::<_, 256>::new(vec![0; 256], 1).unwrap();
    for len in 0..70 {
        // 'é' is two bytes: odd offsets put a character across a packet edge.
        let original: String = std::iter::repeat_n("é", len).collect::<String>() + "x";
        let text = BoundedText::from_str(&original).unwrap();
        let packets =
            flex::MetadataText::CopyrightNotice(text).packets(GROUP_0, flex::Address::Group);
        assert_eq!(feed(&mut a, packets), [original], "{len}");
    }
    assert_eq!((a.dropped(), a.invalid()), (Losses::ZERO, Losses::ZERO));
}

/// The message carries its Group, address and kind.
#[test]
fn a_message_names_where_it_came_from() {
    let mut a = assembler(1);
    let g = Group::new(5).unwrap();
    let ump = Ump::from(Message::FlexData(
        g,
        Data::from(flex::Packet {
            address: flex::Address::Channel(tutti_midi1::MidiChannel::new(7).unwrap()),
            status: flex::Status::Metadata(flex::MetadataStatus::ComposerName),
            form: Form::Complete,
            bytes: *b"Bach\0\0\0\0\0\0\0\0",
        }),
    ));
    let Step::Complete(t) = a.push(ump) else {
        panic!("not done")
    };
    assert_eq!(
        (t.group, t.address, t.status, t.text),
        (
            g,
            flex::Address::Channel(tutti_midi1::MidiChannel::new(7).unwrap()),
            flex::Status::Metadata(flex::MetadataStatus::ComposerName),
            "Bach"
        )
    );
}

/// 7.5.10.1: a Complete packet of all zeros is a melisma, an empty text.
#[test]
fn an_all_zero_complete_packet_is_an_empty_text() {
    let mut a = assembler(1);
    assert_eq!(
        text(&mut a, packet(GROUP_0, LYRICS, Form::Complete, b"")),
        Some(String::new())
    );
    assert_eq!(a.invalid(), Losses::ZERO);
}

/// 7.5.9: zero may occur only in an End or Complete packet; the text of a
/// Start (and, by the same sentence, a Continue) has none. The whole message
/// is refused once, its End skipped, and the next message is fine.
/// Spec: m2-104/7.5.9#3
#[test]
fn a_zero_in_a_start_or_continue_refuses_the_message() {
    for bad_form in [Form::Start, Form::Continue] {
        let mut a = assembler(1);
        let mut umps = vec![];
        if bad_form == Form::Continue {
            umps.push(packet(GROUP_0, LYRICS, Form::Start, b"abcdefghijkl"));
        }
        umps.push(packet(GROUP_0, LYRICS, bad_form, b"abcdef"));
        umps.push(packet(GROUP_0, LYRICS, Form::End, b"tail"));
        assert_eq!(feed(&mut a, umps), Vec::<String>::new(), "{bad_form:?}");
        assert_eq!(
            (a.invalid(), a.dropped()),
            (Losses::lost(1), Losses::ZERO),
            "{bad_form:?}"
        );
        let ok = packet(GROUP_0, LYRICS, Form::Complete, b"fine");
        assert_eq!(text(&mut a, ok).as_deref(), Some("fine"));
    }
}

/// 7.5.9: the remaining data bytes are zero: a byte after the
/// first zero of an End or Complete packet refuses it.
/// Spec: m2-104/7.5.9#2
#[test]
fn a_byte_after_the_padding_began_refuses_the_message() {
    let mut a = assembler(1);
    let mut bytes = [0u8; 12];
    bytes[..2].copy_from_slice(b"ab");
    bytes[5] = b'z';
    let complete = Ump::from(Message::FlexData(
        GROUP_0,
        Data::from(flex::Packet {
            address: flex::Address::Group,
            status: LYRICS,
            form: Form::Complete,
            bytes,
        }),
    ));
    assert_eq!(text(&mut a, complete), None);
    let end = Ump::from(Message::FlexData(
        GROUP_0,
        Data::from(flex::Packet {
            address: flex::Address::Group,
            status: LYRICS,
            form: Form::End,
            bytes,
        }),
    ));
    let start = packet(GROUP_0, LYRICS, Form::Start, b"abcdefghijkl");
    assert_eq!(feed(&mut a, [start, end]), Vec::<String>::new());
    assert_eq!((a.invalid(), a.dropped()), (Losses::lost(2), Losses::ZERO));
}

/// 7.5.9: UTF-8 without a Byte Order Mark. A text that is not UTF-8, a
/// truncated character, and a BOM, each refused and counted once.
/// Spec: m2-104/7.5.9#1
#[test]
fn text_must_be_utf8_without_a_bom() {
    let mut a = assembler(1);
    for bad in [
        &[0xFF, b'a'][..],
        &[b'a', 0xC3][..],
        &[0xEF, 0xBB, 0xBF, b'a'][..],
    ] {
        assert_eq!(
            text(&mut a, packet(GROUP_0, LYRICS, Form::Complete, bad)),
            None,
            "{bad:?}"
        );
    }
    assert_eq!(a.invalid(), Losses::lost(3));
    // A character split over the join is valid.
    let start = packet(GROUP_0, LYRICS, Form::Start, b"abcdefghijk\xC3");
    let end = packet(GROUP_0, LYRICS, Form::End, b"\xA9z");
    assert_eq!(
        feed(&mut a, [start, end]),
        ["abcdefghijké"[..].to_owned() + "z"]
    );
}

/// 7.5.2: only the message's own Continue packets, System Real Time messages
/// and JR Clock messages may sit between Start and End. Those do not end it.
/// Spec: m2-104/7.5.2#2, m2-104/7.5.2#3
#[test]
fn real_time_and_jr_clock_do_not_interrupt() {
    let mut a = assembler(1);
    let start = packet(GROUP_0, LYRICS, Form::Start, b"abcdefghijkl");
    let clock = Ump::from(Message::System(
        GROUP_0,
        system::Message::RealTime(RealTime::TimingClock),
    ));
    let jr = Ump::from(Message::Utility(Utility::Jr(Jr::Clock(Timestamp::new(7)))));
    let end = packet(GROUP_0, LYRICS, Form::End, b"mn");
    assert_eq!(feed(&mut a, [start, clock, jr, end]), ["abcdefghijklmn"]);
    assert_eq!(a.dropped(), Losses::ZERO);
}

/// 7.5.2: anything else of the Group loses the open message, counted once; the End
/// that still arrives is skipped, not counted again, also after a Complete message of the
/// Group, which is delivered whole. Another Group's traffic ends nothing.
/// Spec: m2-104/7.5.2#2
#[test]
fn another_message_of_the_group_drops_the_open_one() {
    for (other, counted) in [
        (
            Ump::from(Message::System(
                GROUP_0,
                system::Message::Common(Common::TuneRequest),
            )),
            1,
        ),
        (
            Ump::from(Message::FlexData(
                GROUP_0,
                Data::Setup(Setup::SetTempo(SetTempo::new(500_000))),
            )),
            1,
        ),
        (
            packet(
                GROUP_0,
                flex::Status::Metadata(flex::MetadataStatus::ComposerName),
                Form::Complete,
                b"x",
            ),
            1,
        ),
    ] {
        let mut a = assembler(1);
        let start = packet(GROUP_0, LYRICS, Form::Start, b"abcdefghijkl");
        let end = packet(GROUP_0, LYRICS, Form::End, b"mn");
        let got = feed(&mut a, [start, other, end]);
        // Only the interrupting Complete text can be delivered.
        assert!(got.is_empty() || got == ["x"], "{got:?}");
        assert_eq!(a.dropped(), Losses::lost(counted), "{other:?}");
    }
    let mut a = assembler(1);
    let g1 = Group::new(1).unwrap();
    let start = packet(GROUP_0, LYRICS, Form::Start, b"abcdefghijkl");
    let other = Ump::from(Message::System(
        g1,
        system::Message::Common(Common::TuneRequest),
    ));
    let end = packet(GROUP_0, LYRICS, Form::End, b"mn");
    assert_eq!(feed(&mut a, [start, other, end]), ["abcdefghijklmn"]);
}

/// A Continue or End of another kind than the open message's is another
/// message's packet: it interrupts (counted), is not spliced on, and is itself a packet of no
/// open message (counted).
#[test]
fn a_packet_of_another_kind_is_not_spliced_on() {
    let mut a = assembler(1);
    let start = packet(GROUP_0, LYRICS, Form::Start, b"abcdefghijkl");
    let end = packet(
        GROUP_0,
        flex::Status::Performance(flex::PerformanceStatus::Ruby),
        Form::End,
        b"mn",
    );
    assert_eq!(feed(&mut a, [start, end]), Vec::<String>::new());
    assert_eq!(a.dropped(), Losses::lost(2));
}

/// Two Groups assemble at once when there are regions for them; with one region a
/// second Start is dropped whole (counted once) and its packets skipped.
#[test]
fn groups_assemble_apart_up_to_the_regions() {
    let g1 = Group::new(1).unwrap();
    let umps = |g: Group, a: &[u8], b: &[u8]| {
        [
            packet(g, LYRICS, Form::Start, a),
            packet(g, LYRICS, Form::End, b),
        ]
    };
    let (x, y) = (
        umps(GROUP_0, b"aaaaaaaaaaaa", b"1"),
        umps(g1, b"bbbbbbbbbbbb", b"2"),
    );
    let mut a = assembler(2);
    assert_eq!(
        feed(&mut a, [x[0], y[0], x[1], y[1]]),
        ["aaaaaaaaaaaa1", "bbbbbbbbbbbb2"]
    );
    let mut a = assembler(1);
    assert_eq!(feed(&mut a, [x[0], y[0], x[1], y[1]]), ["aaaaaaaaaaaa1"]);
    assert_eq!((a.dropped(), a.invalid()), (Losses::lost(1), Losses::ZERO));
}

/// A text past `N` bytes is dropped whole, counted once, skipped to its End;
/// the region is then free.
#[test]
fn a_text_over_capacity_is_dropped_whole() {
    let mut a = TextAssembler::<_, 24>::new(vec![0; 24], 1).unwrap();
    let long = "x".repeat(25);
    let text = BoundedText::from_str(&long).unwrap();
    let packets = flex::MetadataText::CopyrightNotice(text).packets(GROUP_0, flex::Address::Group);
    let mut got = vec![];
    for u in packets {
        if let Step::Complete(t) = a.push(u) {
            got.push(t.text.to_owned());
        }
    }
    assert!(got.is_empty());
    assert_eq!(a.dropped(), Losses::lost(1));
    let exact = "y".repeat(24);
    let text = BoundedText::from_str(&exact).unwrap();
    let packets = flex::MetadataText::CopyrightNotice(text).packets(GROUP_0, flex::Address::Group);
    let mut got = vec![];
    for u in packets {
        if let Step::Complete(t) = a.push(u) {
            got.push(t.text.to_owned());
        }
    }
    assert_eq!(got, [exact]);
    assert_eq!(a.dropped(), Losses::lost(1));
}

/// A Continue or End with no open message is a loss, counted: a Continue once for its
/// whole message (the rest of it is skipped up to its End), an End alone once. A packet
/// that is no Flex text is `Ignored`.
#[test]
fn orphans_are_counted_and_other_umps_pass() {
    let mut a = assembler(1);
    for form in [Form::Continue, Form::End] {
        let step = a.push(packet(GROUP_0, LYRICS, form, b"abcdefghijkl"));
        assert_eq!(step, Step::Consumed);
    }
    assert_eq!((a.dropped(), a.invalid()), (Losses::lost(1), Losses::ZERO));
    let step = a.push(packet(GROUP_0, LYRICS, Form::End, b"mn"));
    assert_eq!(step, Step::Consumed);
    assert_eq!((a.dropped(), a.invalid()), (Losses::lost(2), Losses::ZERO));
    let tempo = Ump::from(Message::FlexData(
        GROUP_0,
        Data::Setup(Setup::SetTempo(SetTempo::new(1))),
    ));
    assert_eq!(a.push(tempo), Step::Ignored);
}

/// An upstream gap and a reset drop the open message, once each, so the rest
/// of it is not spliced onto a later one.
#[test]
fn a_gap_or_reset_drops_the_open_message() {
    let mut a = assembler(1);
    a.push(packet(GROUP_0, LYRICS, Form::Start, b"abcdefghijkl"));
    a.reset();
    assert_eq!(a.dropped(), Losses::lost(1));
    // Its End arrives after the loss: skipped, not counted again.
    assert_eq!(
        text(&mut a, packet(GROUP_0, LYRICS, Form::End, b"mn")),
        None
    );
    assert_eq!(a.dropped(), Losses::lost(1));
    a.push(packet(GROUP_0, LYRICS, Form::Start, b"abcdefghijkl"));
    a.reset();
    assert_eq!(a.dropped(), Losses::lost(2));
}

/// **A message counts once, however it breaks, and the next one assembles
/// whole.**
mod counted_once {
    use super::*;

    const WORDS: &str = "thirty-one bytes of text, in all";

    /// Start, Continue, End.
    fn umps() -> Vec<Ump> {
        let text = BoundedText::from_str(WORDS).unwrap();
        flex::MetadataText::CopyrightNotice(text)
            .packets(GROUP_0, flex::Address::Group)
            .collect()
    }

    fn then_the_next_message_is_whole<const N: usize>(
        a: &mut TextAssembler<Vec<u8>, N>,
        dropped: u64,
    ) {
        assert_eq!(feed(a, umps()), [WORDS]);
        assert_eq!(
            a.dropped(),
            Losses::lost(dropped),
            "the next message adds nothing"
        );
    }

    fn long_assembler() -> TextAssembler<Vec<u8>, 64> {
        assembler(1)
    }

    #[test]
    fn a_message_interrupted_by_another_packet_of_its_group_counts_once() {
        let all = umps();
        assert_eq!(all.len(), 3);
        let mut a = long_assembler();
        assert!(feed(&mut a, all[..2].iter().copied()).is_empty());
        let tempo = Ump::from(Message::FlexData(
            GROUP_0,
            Data::Setup(Setup::SetTempo(SetTempo::new(1))),
        ));
        assert_eq!(a.push(tempo), Step::Ignored);
        assert!(feed(&mut a, all[2..].iter().copied()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut a, 1);
    }

    #[test]
    fn a_message_interrupted_by_a_new_start_counts_once() {
        let mut a = long_assembler();
        assert!(feed(&mut a, umps()[..2].iter().copied()).is_empty());
        then_the_next_message_is_whole(&mut a, 1);
    }

    #[test]
    fn a_message_past_its_capacity_counts_once_and_its_tail_is_skipped() {
        let mut a = TextAssembler::<_, 16>::new(vec![0; 16], 1).unwrap();
        assert!(feed(&mut a, umps()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        assert_eq!(
            feed(&mut a, [packet(GROUP_0, LYRICS, Form::Complete, b"ok")]),
            ["ok"]
        );
        assert_eq!((a.dropped(), a.invalid()), (Losses::lost(1), Losses::ZERO));
    }

    #[test]
    fn a_message_ended_by_reset_counts_once_and_its_tail_is_skipped() {
        let all = umps();
        let mut a = long_assembler();
        assert!(feed(&mut a, all[..2].iter().copied()).is_empty());
        a.reset();
        assert!(feed(&mut a, all[2..].iter().copied()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut a, 1);
    }

    #[test]
    fn an_orphan_continue_and_its_end_count_one_lost_message() {
        let mut a = long_assembler();
        assert!(feed(&mut a, umps()[1..].iter().copied()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut a, 1);
    }

    #[test]
    fn an_orphan_end_alone_counts_one_lost_message() {
        let mut a = long_assembler();
        assert!(feed(&mut a, umps()[2..].iter().copied()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut a, 1);
    }

    /// A message refused as invalid is counted in `invalid` alone: its tail is
    /// skipped, and neither `reset` nor the tail adds to `dropped`.
    #[test]
    fn an_invalid_message_is_never_also_counted_as_dropped() {
        let all = umps();
        let mut a = long_assembler();
        let copyright = flex::Status::Metadata(flex::MetadataStatus::CopyrightNotice);
        assert!(feed(&mut a, [packet(GROUP_0, copyright, Form::Start, b"ab")]).is_empty());
        assert_eq!((a.dropped(), a.invalid()), (Losses::ZERO, Losses::lost(1)));
        a.reset();
        assert!(feed(&mut a, all[1..].iter().copied()).is_empty());
        assert_eq!((a.dropped(), a.invalid()), (Losses::ZERO, Losses::lost(1)));
        then_the_next_message_is_whole(&mut a, 0);
    }

    #[test]
    fn a_complete_of_the_group_is_delivered_and_the_lost_messages_end_is_skipped() {
        let all = umps();
        let mut a = long_assembler();
        assert!(feed(&mut a, all[..2].iter().copied()).is_empty());
        let whole = packet(
            GROUP_0,
            flex::Status::Metadata(flex::MetadataStatus::CopyrightNotice),
            Form::Complete,
            b"x",
        );
        assert_eq!(feed(&mut a, [whole]), ["x"]);
        assert!(feed(&mut a, all[2..].iter().copied()).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
        then_the_next_message_is_whole(&mut a, 1);
    }
}
