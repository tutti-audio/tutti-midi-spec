//! The packet form of a text: the cut of a byte string into Complete, Start,
//! Continue and End packets that every text message of UMP shares (the Flex
//! Data text of section 7.5.9, the Stream names of sections 7.1.4, 7.1.5 and
//! 7.1.9), and the Stream text's reader.

use core::iter::FusedIterator;

use tutti_units::Losses;

use crate::stream::{
    BLOCK_NAME_BYTES, BlockName, ENDPOINT_NAME_BYTES, EndpointName, FunctionBlockId,
    INSTANCE_ID_BYTES, ProductInstanceId, Stream,
};
use crate::{Field, Form};

/// The packets of `bytes`, `W` bytes each: one `Complete` when it fits, else a
/// `Start`, any number of `Continue` and an `End`, the last padded with `0x00`.
/// An empty text is one `Complete` of zeros: each Filter bit of an Endpoint
/// Discovery is owed a reply (M2-104 section 7.1.1), so a text that is empty
/// is still answered. A packet may end inside a multi-byte character: the
/// reader joins the bytes before it decodes them. Nothing is allocated.
///
/// ```
/// use tutti_ump::{Form};
/// use tutti_ump::stream::{text_packets};
///
/// let mut packets = text_packets::<4>(b"hello");
/// assert_eq!(packets.len(), 2);
/// assert_eq!(packets.next(), Some((Form::Start, *b"hell")));
/// assert_eq!(packets.next(), Some((Form::End, [b'o', 0, 0, 0])));
/// assert_eq!(text_packets::<4>(b"").next(), Some((Form::Complete, [0; 4])));
/// ```
#[must_use]
pub fn text_packets<const W: usize>(bytes: &[u8]) -> TextPackets<'_, W> {
    TextPackets {
        rest: bytes,
        started: false,
    }
}

/// The packets of one text; see [`text_packets`].
#[derive(Clone, Debug)]
pub struct TextPackets<'a, const W: usize> {
    rest: &'a [u8],
    /// Whether a packet has been yielded, so an empty text is one packet.
    started: bool,
}

impl<'a, const W: usize> TextPackets<'a, W> {
    /// The packets of `rest`, which is what is left of a text once `started`
    /// says whether its first packet is out.
    pub(crate) const fn resume(rest: &'a [u8], started: bool) -> Self {
        Self { rest, started }
    }
}

impl<const W: usize> Iterator for TextPackets<'_, W> {
    type Item = (Form, [u8; W]);

    fn next(&mut self) -> Option<Self::Item> {
        if self.started && self.rest.is_empty() {
            return None;
        }
        let form = match (self.started, self.rest.len() > W) {
            (false, false) => Form::Complete,
            (false, true) => Form::Start,
            (true, true) => Form::Continue,
            (true, false) => Form::End,
        };
        let (chunk, rest) = self.rest.split_at(self.rest.len().min(W));
        self.rest = rest;
        self.started = true;
        let mut packet = [0u8; W];
        packet[..chunk.len()].copy_from_slice(chunk);
        Some((form, packet))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = match (self.started, self.rest.len()) {
            (true, 0) => 0,
            (_, len) => len.div_ceil(W).max(1),
        };
        (n, Some(n))
    }
}

impl<const W: usize> ExactSizeIterator for TextPackets<'_, W> {}
impl<const W: usize> FusedIterator for TextPackets<'_, W> {}

/// A text a [`StreamTextAssembler`] finished, as the validated name type of the
/// message it came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StreamText {
    /// An Endpoint Name Notification (M2-104 section 7.1.4).
    EndpointName(EndpointName),
    /// A Product Instance Id Notification (section 7.1.5).
    ProductInstanceId(ProductInstanceId),
    /// A Function Block Name Notification (section 7.1.9).
    BlockName {
        /// The block the name is of.
        block: Field<FunctionBlockId>,
        /// Its name.
        name: BlockName,
    },
}

/// Reassembles the packets of the Stream texts (M2-104 sections 7.1.4, 7.1.5
/// and 7.1.9) that [`text_packets`] writes: Endpoint Name, Product Instance Id
/// and Function Block Name Notifications, each message's owner taken from the
/// message (the endpoint, the instance id, or the block a name is of).
///
/// Each kind holds one message at a time, and a block's name belongs to its
/// block, so the names of two blocks do not mix.
///
/// - A `Complete` or `Start` begins a message; one already open of the same
///   kind is dropped, counted.
/// - A `Continue` or `End` of another block than the open message's, or with
///   none open, is not part of a message the assembler holds: it is skipped.
/// - A message longer than its kind's bound is dropped whole, counted, and its
///   remaining packets are skipped.
/// - The text ends at the first `0x00`, the padding.
/// - A message that is not UTF-8, or whose text its name type refuses (a NUL
///   cannot occur; a leading Byte Order Mark, a byte outside `32..=126` of an
///   Id) is dropped whole, counted.
/// - Any other [`Stream`] message is not text: it changes nothing and `push`
///   answers `None`.
///
/// ```
/// use tutti_ump::stream::{Stream, StreamText, StreamTextAssembler, text_packets};
///
/// let mut assembler = StreamTextAssembler::new();
/// let mut done = None;
/// for (form, bytes) in text_packets::<14>(b"a name that is longer than one packet") {
///     done = assembler.push(Stream::EndpointName(form, bytes)).or(done);
/// }
/// let Some(StreamText::EndpointName(name)) = done else { unreachable!() };
/// assert_eq!(name.as_str(), "a name that is longer than one packet");
/// assert_eq!(assembler.dropped(), tutti_units::Losses::ZERO);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct StreamTextAssembler {
    endpoint_name: Collector<ENDPOINT_NAME_BYTES>,
    instance_id: Collector<INSTANCE_ID_BYTES>,
    block_name: Collector<BLOCK_NAME_BYTES>,
    /// Finished texts the name type refused.
    refused: Losses,
}

impl Default for StreamTextAssembler {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamTextAssembler {
    /// An assembler with no message open.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            endpoint_name: Collector::new(),
            instance_id: Collector::new(),
            block_name: Collector::new(),
            refused: Losses::ZERO,
        }
    }

    /// Takes one Stream message; the text it completes comes back, cut at the
    /// first `0x00`. A Stream message that is no text packet gives `None`.
    pub fn push(&mut self, stream: Stream) -> Option<StreamText> {
        match stream {
            Stream::EndpointName(form, bytes) => {
                let text = self.endpoint_name.feed(0, form, &bytes)?;
                Self::checked(&mut self.refused, EndpointName::new(text))
                    .map(StreamText::EndpointName)
            }
            Stream::ProductInstanceId(form, bytes) => {
                let text = self.instance_id.feed(0, form, &bytes)?;
                Self::checked(&mut self.refused, ProductInstanceId::new(text))
                    .map(StreamText::ProductInstanceId)
            }
            Stream::FunctionBlockName { block, form, bytes } => {
                let owner = block.raw(FunctionBlockId::get);
                let text = self.block_name.feed(owner, form, &bytes)?;
                Self::checked(&mut self.refused, BlockName::new(text))
                    .map(|name| StreamText::BlockName { block, name })
            }
            _ => None,
        }
    }

    /// The name a finished text became, or the refusal counted.
    fn checked<T>(refused: &mut Losses, name: Option<T>) -> Option<T> {
        if name.is_none() {
            *refused += Losses::lost(1);
        }
        name
    }

    /// Messages dropped whole since this assembler was made: interrupted by
    /// another message's start, longer than their kind's bound, not UTF-8, or
    /// refused by their name type.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.endpoint_name.dropped
            + self.instance_id.dropped
            + self.block_name.dropped
            + self.refused
    }
}

/// The reassembly of one kind of text of up to `N` bytes. It holds one message
/// at a time, which belongs to the `owner` that started it.
#[derive(Clone, Copy, Debug)]
struct Collector<const N: usize> {
    buf: [u8; N],
    len: usize,
    open: Option<u8>,
    dropped: Losses,
}

impl<const N: usize> Collector<N> {
    const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
            open: None,
            dropped: Losses::ZERO,
        }
    }

    /// Takes one packet of `owner`'s text; the text it completes comes back,
    /// cut at the first `0x00`.
    fn feed(&mut self, owner: u8, form: Form, bytes: &[u8]) -> Option<&str> {
        match form {
            Form::Complete | Form::Start => {
                if self.open.is_some() {
                    self.dropped += Losses::lost(1);
                }
                self.len = 0;
                self.open = Some(owner);
            }
            Form::Continue | Form::End => {}
        }
        if self.open != Some(owner) {
            return None;
        }
        let end = self.len + bytes.len();
        if end > N {
            self.open = None;
            self.dropped += Losses::lost(1);
            return None;
        }
        self.buf[self.len..end].copy_from_slice(bytes);
        self.len = end;
        if !matches!(form, Form::Complete | Form::End) {
            return None;
        }
        self.open = None;
        let text = &self.buf[..self.len];
        let cut = text.iter().position(|&b| b == 0).unwrap_or(text.len());
        let text = core::str::from_utf8(&text[..cut]).ok();
        if text.is_none() {
            self.dropped += Losses::lost(1);
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_all<const N: usize>(
        assembler: &mut Collector<N>,
        owner: u8,
        parts: &[(Form, &[u8])],
    ) -> Vec<Option<String>> {
        parts
            .iter()
            .map(|(form, bytes)| assembler.feed(owner, *form, bytes).map(str::to_owned))
            .collect()
    }

    /// M2-104 7.1.4: a name of up to W bytes is one Complete packet; a longer
    /// one is Start, Continues, End with the last padded with zeros.
    /// Spec: m2-104/7.1.4#3, m2-104/7.1.4#4, m2-104/7.1.4#5
    #[test]
    fn a_text_is_one_complete_packet_or_start_continues_end() {
        let forms = |text: &[u8]| {
            text_packets::<4>(text)
                .map(|(form, _)| form)
                .collect::<Vec<_>>()
        };
        assert_eq!(forms(b"abcd"), [Form::Complete]);
        assert_eq!(forms(b"abcde"), [Form::Start, Form::End]);
        assert_eq!(
            forms(b"abcdefghi"),
            [Form::Start, Form::Continue, Form::End]
        );
        assert_eq!(forms(b""), [Form::Complete]);
        assert_eq!(text_packets::<4>(b"abcdefghi").len(), 3);
    }

    #[test]
    fn the_packets_of_a_text_reassemble_to_it() {
        for text in ["", "a", "abcd", "abcde", "twenty-three bytes of txt"] {
            let mut assembler = Collector::<32>::new();
            let mut done = None;
            for (form, packet) in text_packets::<4>(text.as_bytes()) {
                done = assembler.feed(0, form, &packet).map(str::to_owned).or(done);
            }
            assert_eq!(done.as_deref(), Some(text), "{text:?}");
        }
    }

    /// M2-104 7.1.4: the padding after the text is `0x00`, which ends it.
    #[test]
    fn the_text_ends_at_the_padding() {
        let mut a = Collector::<98>::new();
        let out = feed_all(
            &mut a,
            0,
            &[
                (Form::Start, b"AAAAAAAAAAAAAA"),
                (Form::End, b"BB\0\0\0\0\0\0\0\0\0\0\0\0"),
            ],
        );
        assert_eq!(out, [None, Some("AAAAAAAAAAAAAABB".to_owned())]);
    }

    #[test]
    fn a_start_drops_the_open_message_and_counts_it() {
        let mut a = Collector::<8>::new();
        let out = feed_all(
            &mut a,
            0,
            &[
                (Form::Start, b"abcd"),
                (Form::Start, b"wxyz"),
                (Form::End, b"yy\0\0"),
            ],
        );
        assert_eq!(out[2].as_deref(), Some("wxyzyy"));
        assert_eq!(a.dropped, Losses::lost(1));
    }

    #[test]
    fn a_continue_with_no_start_or_of_another_owner_is_skipped() {
        let mut a = Collector::<8>::new();
        assert_eq!(a.feed(0, Form::End, b"abcd"), None);
        assert_eq!(a.feed(1, Form::Start, b"abcd"), None);
        assert_eq!(a.feed(2, Form::End, b"zz\0\0"), None);
        assert_eq!(a.feed(1, Form::End, b"ef\0\0"), Some("abcdef"));
        assert_eq!(a.dropped, Losses::ZERO);
    }

    #[test]
    fn a_message_past_capacity_is_dropped_whole_and_counted() {
        let mut a = Collector::<6>::new();
        let out = feed_all(
            &mut a,
            0,
            &[
                (Form::Start, b"abcd"),
                (Form::Continue, b"efgh"),
                (Form::End, b"ij\0\0"),
            ],
        );
        assert_eq!(out, [None, None, None]);
        assert_eq!(a.dropped, Losses::lost(1));
    }

    /// A message that is not UTF-8 is dropped whole and counted, never handed
    /// on as a text.
    #[test]
    fn a_message_that_is_not_utf8_is_dropped_and_counted() {
        let mut a = Collector::<8>::new();
        assert_eq!(a.feed(0, Form::Complete, b"\xFF\xFEab"), None);
        assert_eq!(a.dropped, Losses::lost(1));
        // A character split across two packets is joined before it is read.
        let out = feed_all(
            &mut a,
            0,
            &[(Form::Start, b"a\xC3"), (Form::End, b"\xA9\0\0")],
        );
        assert_eq!(out, [None, Some("a\u{e9}".to_owned())]);
        assert_eq!(a.dropped, Losses::lost(1));
    }

    fn text_stream(
        kind: fn(Form, [u8; 14]) -> Stream,
        text: &[u8],
    ) -> impl Iterator<Item = Stream> {
        text_packets::<14>(text).map(move |(form, bytes)| kind(form, bytes))
    }

    fn block_stream(block: u8, text: &[u8]) -> impl Iterator<Item = Stream> {
        text_packets::<13>(text).map(move |(form, bytes)| Stream::FunctionBlockName {
            block: Field::from_raw(block),
            form,
            bytes,
        })
    }

    fn last(
        assembler: &mut StreamTextAssembler,
        stream: impl Iterator<Item = Stream>,
    ) -> Option<StreamText> {
        let mut done = None;
        for message in stream {
            done = assembler.push(message).or(done);
        }
        done
    }

    /// M2-104 7.1.4, 7.1.5, 7.1.9: each notification's text comes back as its
    /// validated name type, the block name with its block.
    #[test]
    fn each_stream_text_comes_back_as_its_name_type() {
        let mut a = StreamTextAssembler::new();
        let name = "x".repeat(98);
        assert_eq!(
            last(&mut a, text_stream(Stream::EndpointName, name.as_bytes())),
            Some(StreamText::EndpointName(EndpointName::new(&name).unwrap()))
        );
        assert_eq!(
            last(
                &mut a,
                text_stream(Stream::ProductInstanceId, b"serial-0042")
            ),
            Some(StreamText::ProductInstanceId(
                ProductInstanceId::new("serial-0042").unwrap()
            ))
        );
        assert_eq!(
            last(&mut a, block_stream(3, "b".repeat(91).as_bytes())),
            Some(StreamText::BlockName {
                block: Field::from_raw(3),
                name: BlockName::new(&"b".repeat(91)).unwrap()
            })
        );
        assert_eq!(a.dropped(), Losses::ZERO);
    }

    /// Two blocks' names, and an endpoint name between them, are three
    /// messages: none breaks another.
    #[test]
    fn the_kinds_and_the_blocks_assemble_side_by_side() {
        let mut a = StreamTextAssembler::new();
        let long = |c: char| c.to_string().repeat(20);
        let streams = [
            block_stream(1, long('a').as_bytes()).collect::<Vec<_>>(),
            text_stream(Stream::EndpointName, long('e').as_bytes()).collect(),
        ];
        let mut done = Vec::new();
        for i in 0..2 {
            for stream in &streams {
                done.extend(a.push(stream[i]));
            }
        }
        assert_eq!(done.len(), 2);
        assert_eq!(a.dropped(), Losses::ZERO);
    }

    /// A message longer than the bound of its kind is dropped whole and counted.
    #[test]
    fn a_stream_text_past_its_bound_is_dropped_and_counted() {
        let mut a = StreamTextAssembler::new();
        let done = last(&mut a, text_stream(Stream::ProductInstanceId, &[b'a'; 43]));
        assert_eq!(done, None);
        assert_eq!(a.dropped(), Losses::lost(1));
    }

    /// A text its name type refuses is dropped and counted, never handed on.
    #[test]
    fn a_text_the_name_type_refuses_is_dropped_and_counted() {
        let mut a = StreamTextAssembler::new();
        let bom = "\u{feff}name";
        assert_eq!(
            last(&mut a, text_stream(Stream::EndpointName, bom.as_bytes())),
            None
        );
        assert_eq!(
            last(
                &mut a,
                text_stream(Stream::ProductInstanceId, "caf\u{e9}".as_bytes())
            ),
            None
        );
        assert_eq!(a.dropped(), Losses::lost(2));
    }

    /// A Stream message that is no text packet changes nothing.
    #[test]
    fn a_stream_message_that_is_no_text_is_none() {
        let mut a = StreamTextAssembler::new();
        assert_eq!(a.push(Stream::StartOfClip), None);
        assert_eq!(a.dropped(), Losses::ZERO);
    }
}
