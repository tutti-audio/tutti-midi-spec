//! `FlexTextAssembler`, `StreamTextAssembler`, `spans` and `split_stream` allocate nothing once
//! their input is built.

use assert_no_alloc::assert_no_alloc;
use core::str::FromStr;
use tutti_ump::flex::{FlexAddress, FlexTextAssembler, PlainTextKind, flex_text_packets};
use tutti_ump::stream::{EndpointName, Stream, StreamText, StreamTextAssembler, text_packets};
use tutti_ump::{BoundedText, Join, Message, MidiGroup, Step, Ump, spans, split_stream};

const TEXT: &str = "a text of more than one packet, in the Flex Data and Stream forms";

#[test]
fn flex_text_assembly_allocates_nothing() {
    let text = BoundedText::from_str(TEXT).unwrap();
    let umps: Vec<Ump> = flex_text_packets(
        MidiGroup::FIRST,
        FlexAddress::Group,
        PlainTextKind::Composer,
        &text,
    )
    .collect();
    assert!(umps.len() > 2);
    let mut assembler = FlexTextAssembler::new(vec![0; 128], 128, 1);
    let mut done = 0;
    assert_no_alloc(|| {
        for ump in &umps {
            if let Step::Complete(flex) = assembler.push(*ump) {
                done += flex.text.len();
            }
        }
    });
    assert_eq!(done, TEXT.len());
}

#[test]
fn stream_text_assembly_allocates_nothing() {
    let streams: Vec<Stream> = text_packets::<14>(TEXT.as_bytes())
        .map(|(form, bytes)| Stream::EndpointName(form, bytes))
        .collect();
    assert!(streams.len() > 2);
    let mut assembler = StreamTextAssembler::new();
    let mut done = None;
    assert_no_alloc(|| {
        for stream in &streams {
            done = assembler.push(*stream).or(done);
        }
    });
    assert_eq!(
        done,
        Some(StreamText::EndpointName(EndpointName::new(TEXT).unwrap()))
    );
}

#[test]
fn spans_and_split_stream_allocate_nothing() {
    let text = BoundedText::from_str(TEXT).unwrap();
    let umps: Vec<Ump> = flex_text_packets(
        MidiGroup::FIRST,
        FlexAddress::Group,
        PlainTextKind::Composer,
        &text,
    )
    .chain([Ump::from(Message::Stream(Stream::StartOfClip))])
    .collect();
    let words: Vec<u32> = umps.iter().flat_map(|ump| ump.words().to_vec()).collect();
    let (mut messages, mut packets) = (0, 0);
    assert_no_alloc(|| {
        for message in spans(&umps, |ump| *ump, |_| Join::Alone) {
            messages += 1;
            assert!(!message.is_empty());
        }
        packets = split_stream(&words).count();
    });
    // The text is one message, the Start of Clip another.
    assert_eq!((messages, packets), (2, umps.len()));
}
