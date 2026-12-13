//! `TextAssembler`, `StreamTextAssembler` and `packets` allocate nothing once their input is
//! built.

use assert_no_alloc::assert_no_alloc;
use core::str::FromStr;
use tutti_ump::flex::{FlexAddress, PlainTextKind, TextAssembler, flex_text_packets};
use tutti_ump::stream::{EndpointName, Stream, StreamText, StreamTextAssembler, text_packets};
use tutti_ump::{BoundedText, Message, MidiGroup, Step, Ump, packets};

const TEXT: &str = "a text of more than one packet, in the Flex Data and Stream forms";

#[test]
fn flex_text_assembly_allocates_nothing() {
    let text = BoundedText::from_str(TEXT).unwrap();
    let umps: Vec<Ump> = flex_text_packets(
        MidiGroup::MIN,
        FlexAddress::Group,
        PlainTextKind::Composer,
        &text,
    )
    .collect();
    assert!(umps.len() > 2);
    let mut assembler = TextAssembler::<_, 128>::new(vec![0; 128], 1).unwrap();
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
fn packets_allocates_nothing() {
    let text = BoundedText::from_str(TEXT).unwrap();
    let umps: Vec<Ump> = flex_text_packets(
        MidiGroup::MIN,
        FlexAddress::Group,
        PlainTextKind::Composer,
        &text,
    )
    .chain([Ump::from(Message::Stream(Stream::StartOfClip))])
    .collect();
    let words: Vec<u32> = umps.iter().flat_map(|ump| ump.words().to_vec()).collect();
    let mut count = 0;
    assert_no_alloc(|| count = packets(&words).count());
    assert_eq!(count, umps.len());
}
