//! The packet form of a text: the cut of a byte string into Complete, Start,
//! Continue and End packets that every text message of UMP shares (the Flex
//! Data text of section 7.5.9, the Stream names of sections 7.1.4, 7.1.5 and
//! 7.1.9), and the Stream text's reader.

use crate::function_block;
use crate::stream;
use core::iter::FusedIterator;

use tutti_units::Losses;

use crate::Form;
use crate::reserved::MaybeReserved;
use crate::stream::{
    ENDPOINT_NAME_BYTES, EndpointName, FUNCTION_BLOCK_NAME_BYTES, FunctionBlockName,
    FunctionBlockNamePacket, PRODUCT_INSTANCE_ID_BYTES, Packet, ProductInstanceId, Stream,
};

/// Returns an iterator over the packets of a text message, each holding `W` bytes.
///
/// A text that fits in one packet is a single `Complete` packet; a longer one is a
/// `Start`, any number of `Continue` packets and an `End`, with the last packet padded
/// with zero bytes. An empty text is one packet of zeros. A packet may end inside a
/// multi-byte character: the reader joins the bytes before it decodes them. Nothing is
/// allocated.
///
/// `W` is at least 1: a text cut into packets of no bytes would never end, so
/// `text_packets::<0>` does not build.
///
/// ```compile_fail
/// let _ = tutti_ump::stream::text_packets::<0>(b"hello");
/// ```
///
/// ```
/// use tutti_ump::Form;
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
    const { assert!(W > 0) };
    TextPackets {
        rest: bytes,
        started: false,
    }
}

/// The packets of one text; see [`text_packets`].
///
/// M2-104 sections 7.1.4, 7.1.5 and 7.1.9 (the Form of a name that spans UMPs).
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
        const { assert!(W > 0) };
        Self { rest, started }
    }
}

impl<const W: usize> Iterator for TextPackets<'_, W> {
    type Item = (Form, [u8; W]);

    fn next(&mut self) -> Option<Self::Item> {
        if self.started && self.rest.is_empty() {
            return None;
        }
        let form = Form::new(self.started, self.rest.len() > W);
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

/// A text a [`crate::stream::TextAssembler`] finished, as the validated name type of the
/// message it came from.
///
/// M2-104 sections 7.1.4, 7.1.5 and 7.1.9 (Endpoint Name, Product Instance Id and Function Block Name Notifications).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Text {
    /// An Endpoint Name Notification (M2-104 section 7.1.4).
    EndpointName(EndpointName),
    /// A Product Instance Id Notification (section 7.1.5).
    ProductInstanceId(ProductInstanceId),
    /// A Function Block Name Notification (section 7.1.9).
    FunctionBlockName {
        /// The block the name is of.
        block: MaybeReserved<function_block::Number>,
        /// Its name.
        name: FunctionBlockName,
    },
}

/// Joins the packets of an Endpoint Name, a Product Instance Id or a Function Block
/// Name into a single [`Text`] (M2-104 sections 7.1.4, 7.1.5 and 7.1.9); the packets are
/// the ones [`text_packets`] writes.
///
/// UMP Stream messages have no Group and may interleave (section 7.1), and each Function
/// Block Name Notification carries its block number (section 7.1.9), so the names of
/// different Function Blocks can arrive interleaved and are assembled side by side. The
/// assembler holds one open message for each Function Block number (`0..=31`), one for the
/// Endpoint Name and one for the Product Instance Id. A packet touches only its own.
///
/// - A `Start` begins a message, and a `Complete` is one; one already open in
///   the same region is dropped, counted once, and a `Complete` leaves its tail
///   skipped.
/// - A `Continue` or `End` with its region idle is a packet of a message whose
///   head was lost: counted once, the rest of a `Continue`'s message skipped.
///   Open messages of other regions are untouched. See [the rules every assembler
///   follows](crate#assemblers).
/// - A packet of a reserved Function Block number has no region: its message is
///   lost, counted at its `Start` or `Complete`.
/// - A message longer than its kind's bound is dropped whole, counted, and its
///   remaining packets are skipped.
/// - The text ends at the first `0x00`, the padding, and a byte after it makes
///   the message invalid: dropped whole, counted.
/// - A message that is not UTF-8, or whose text its name type refuses (a NUL
///   cannot occur; a leading Byte Order Mark, text that is not in NFC, a byte
///   outside `32..=126` of an Id) is dropped whole, counted.
/// - Any other [`Stream`] message is not text: it changes nothing and `push`
///   answers `None`.
///
/// ```
/// use tutti_ump::stream::{Packet, Stream, text_packets};
///
/// let mut assembler = tutti_ump::stream::TextAssembler::new();
/// let mut done = None;
/// for (form, bytes) in text_packets::<14>(b"a name that is longer than one packet") {
///     done = assembler.push(Stream::EndpointName(Packet { form, bytes })).or(done);
/// }
/// let Some(tutti_ump::stream::Text::EndpointName(name)) = done else { unreachable!() };
/// assert_eq!(name.as_str(), "a name that is longer than one packet");
/// assert_eq!(assembler.dropped(), tutti_units::Losses::ZERO);
/// ```
#[derive(Clone, Debug)]
pub struct TextAssembler {
    endpoint_name: Collector<ENDPOINT_NAME_BYTES>,
    product_instance_id: Collector<PRODUCT_INSTANCE_ID_BYTES>,
    /// One region per Function Block number (`0..=31`).
    block_names: [Collector<FUNCTION_BLOCK_NAME_BYTES>; crate::function_block::Count::MOST],
    /// Messages of a reserved Function Block number, which has no region.
    reserved_block: Losses,
    /// Finished texts the name type refused.
    refused: Losses,
}

impl stream::TextAssembler {
    /// An assembler with no message open.
    #[must_use]
    #[expect(
        clippy::new_without_default,
        reason = "an empty state is no value of the spec, so there is no Default"
    )]
    pub const fn new() -> Self {
        Self {
            endpoint_name: Collector::new(),
            product_instance_id: Collector::new(),
            block_names: [Collector::new(); crate::function_block::Count::MOST],
            reserved_block: Losses::ZERO,
            refused: Losses::ZERO,
        }
    }

    /// Takes one Stream message; the text it completes comes back, cut at the
    /// first `0x00`. A Stream message that is no text packet gives `None`.
    pub fn push(&mut self, stream: Stream) -> Option<stream::Text> {
        match stream {
            Stream::EndpointName(Packet { form, bytes }) => {
                let text = self.endpoint_name.feed(form, &bytes)?;
                Self::checked(&mut self.refused, EndpointName::new(text))
                    .map(stream::Text::EndpointName)
            }
            Stream::ProductInstanceId(Packet { form, bytes }) => {
                let text = self.product_instance_id.feed(form, &bytes)?;
                Self::checked(&mut self.refused, ProductInstanceId::new(text))
                    .map(stream::Text::ProductInstanceId)
            }
            Stream::FunctionBlockName(FunctionBlockNamePacket { block, form, bytes }) => {
                let MaybeReserved::Value(id) = block else {
                    // A reserved number names no region: its message is lost,
                    // counted at its `Start` or `Complete`.
                    if matches!(form, Form::Start | Form::Complete) {
                        self.reserved_block += Losses::lost(1);
                    }
                    return None;
                };
                let region = &mut self.block_names[usize::from(id.get())];
                let text = region.feed(form, &bytes)?;
                Self::checked(&mut self.refused, FunctionBlockName::new(text))
                    .map(|name| stream::Text::FunctionBlockName { block, name })
            }
            _ => None,
        }
    }

    /// The name a finished text became, or the refusal counted.
    fn checked<T, E>(refused: &mut Losses, name: Result<T, E>) -> Option<T> {
        if name.is_err() {
            *refused += Losses::lost(1);
        }
        name.ok()
    }

    /// Drops every open text, counted once each, and forgets what remained to skip: the next
    /// packet starts afresh. Never allocates.
    pub fn reset(&mut self) {
        self.endpoint_name.reset();
        self.product_instance_id.reset();
        for region in &mut self.block_names {
            region.reset();
        }
    }

    /// Messages lost since this assembler was made, each counted once, when it
    /// is lost, however it broke (see [the rules every assembler
    /// follows](crate#assemblers)): interrupted by another message's packet,
    /// longer than their kind's bound, missing their start, not UTF-8, or
    /// refused by their name type.
    #[must_use]
    pub fn dropped(&self) -> Losses {
        self.block_names
            .iter()
            .fold(Losses::ZERO, |sum, region| sum + region.dropped)
            + self.endpoint_name.dropped
            + self.product_instance_id.dropped
            + self.reserved_block
            + self.refused
    }
}

/// What a [`Collector`] is doing with the messages of its region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Collecting {
    /// No message open.
    Idle,
    /// A message is being collected.
    Open,
    /// A message was dropped and counted: its remaining packets are skipped up
    /// to its `End`.
    Skipping,
}

/// The reassembly of one region's text of up to `N` bytes: one message at a time.
#[derive(Clone, Copy, Debug)]
struct Collector<const N: usize> {
    buffer: [u8; N],
    len: usize,
    state: Collecting,
    dropped: Losses,
}

impl<const N: usize> Collector<N> {
    const fn new() -> Self {
        Self {
            buffer: [0; N],
            len: 0,
            state: Collecting::Idle,
            dropped: Losses::ZERO,
        }
    }

    /// The open message is lost, counted; nothing of it is skipped.
    fn reset(&mut self) {
        if self.state != Collecting::Idle {
            if self.state == Collecting::Open {
                self.dropped += Losses::lost(1);
            }
            self.state = Collecting::Idle;
        }
        self.len = 0;
    }

    /// A message is dropped whole and counted: with its `End` in hand
    /// (`form`) nothing is left to skip.
    fn drop_message(&mut self, form: Form) {
        self.dropped += Losses::lost(1);
        match form {
            // A Complete is no sequence: a lost message's skipping goes on.
            Form::Complete => {}
            Form::End => self.state = Collecting::Idle,
            Form::Start | Form::Continue => self.state = Collecting::Skipping,
        }
    }

    /// Takes one packet of the region's text; the text it completes comes back,
    /// cut at the first `0x00`.
    fn feed(&mut self, form: Form, bytes: &[u8]) -> Option<&str> {
        match form {
            // A Complete is a whole message that needs no sequence: an open message
            // is lost, and the skipping of a lost one goes on.
            Form::Complete => {
                if self.state == Collecting::Open {
                    self.dropped += Losses::lost(1);
                    self.state = Collecting::Skipping;
                }
                self.len = 0;
            }
            Form::Start => {
                if self.state == Collecting::Open {
                    self.dropped += Losses::lost(1);
                }
                self.len = 0;
                self.state = Collecting::Open;
            }
            Form::Continue | Form::End => match self.state {
                Collecting::Open => {}
                Collecting::Skipping => {
                    if form == Form::End {
                        self.state = Collecting::Idle;
                    }
                    return None;
                }
                // A packet of a message whose head was lost: counted once, and
                // the rest of a `Continue`'s message is skipped.
                Collecting::Idle => {
                    self.dropped += Losses::lost(1);
                    if form == Form::Continue {
                        self.state = Collecting::Skipping;
                    }
                    return None;
                }
            },
        }
        let end = self.len + bytes.len();
        if end > N {
            self.drop_message(form);
            return None;
        }
        self.buffer[self.len..end].copy_from_slice(bytes);
        self.len = end;
        if !matches!(form, Form::Complete | Form::End) {
            return None;
        }
        if form == Form::End {
            self.state = Collecting::Idle;
        }
        let text = &self.buffer[..self.len];
        let cut = text.iter().position(|&b| b == 0).unwrap_or(text.len());
        // The zero padding is the end of the text: a byte after it makes the
        // message invalid.
        let text = if text[cut..].iter().all(|&b| b == 0) {
            core::str::from_utf8(&text[..cut]).ok()
        } else {
            None
        };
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
        parts: &[(Form, &[u8])],
    ) -> Vec<Option<String>> {
        parts
            .iter()
            .map(|(form, bytes)| assembler.feed(*form, bytes).map(str::to_owned))
            .collect()
    }

    #[test]
    fn the_packets_of_a_text_reassemble_to_it() {
        for text in ["", "a", "abcd", "abcde", "twenty-three bytes of txt"] {
            let mut assembler = Collector::<32>::new();
            let mut done = None;
            for (form, packet) in text_packets::<4>(text.as_bytes()) {
                done = assembler.feed(form, &packet).map(str::to_owned).or(done);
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
            &[
                (Form::Start, b"abcd"),
                (Form::Start, b"wxyz"),
                (Form::End, b"yy\0\0"),
            ],
        );
        assert_eq!(out[2].as_deref(), Some("wxyzyy"));
        assert_eq!(a.dropped, Losses::lost(1));
    }

    /// An `End` with no open message is one lost message, and nothing after it is lost again.
    #[test]
    fn an_end_with_nothing_open_counts_one_lost_message() {
        let mut a = Collector::<8>::new();
        assert_eq!(a.feed(Form::End, b"abcd"), None);
        assert_eq!(a.dropped, Losses::lost(1));
        assert_eq!(a.feed(Form::Start, b"abcd"), None);
        assert_eq!(a.feed(Form::End, b"ef\0\0"), Some("abcdef"));
        assert_eq!(a.dropped, Losses::lost(1));
    }

    /// A `Complete` over an open message loses it once and is delivered whole; the lost message's
    /// remaining packets are skipped, not counted again.
    #[test]
    fn a_complete_is_delivered_and_the_lost_messages_end_is_skipped() {
        let mut a = Collector::<8>::new();
        let out = feed_all(
            &mut a,
            &[
                (Form::Start, b"abcd"),
                (Form::Complete, b"ok\0\0"),
                (Form::Continue, b"efgh"),
                (Form::End, b"ij\0\0"),
                (Form::Complete, b"again"),
            ],
        );
        assert_eq!(out[1].as_deref(), Some("ok"));
        assert_eq!(out[2], None);
        assert_eq!(out[3], None);
        assert_eq!(out[4].as_deref(), Some("again"));
        assert_eq!(a.dropped, Losses::lost(1));
    }

    /// An `End` with no message open is one lost message; the next message is read as usual.
    #[test]
    fn an_orphan_end_alone_counts_one_lost_message() {
        let mut a = Collector::<8>::new();
        assert_eq!(a.feed(Form::End, b"ab\0\0"), None);
        assert_eq!(a.dropped, Losses::lost(1));
        assert_eq!(a.feed(Form::Complete, b"ok\0\0"), Some("ok"));
        assert_eq!(a.dropped, Losses::lost(1));
    }

    /// A message past the bound is counted once where it outgrows the buffer; the packets up to its
    /// `End` are skipped, and the next message is read as usual.
    #[test]
    fn an_over_long_message_counts_once_and_its_tail_is_skipped() {
        let mut a = Collector::<8>::new();
        let out = feed_all(
            &mut a,
            &[
                (Form::Start, b"abcd"),
                (Form::Continue, b"efgh"),
                (Form::Continue, b"ijkl"),
                (Form::Continue, b"mnop"),
                (Form::End, b"qr\0\0"),
                (Form::Complete, b"ok\0\0"),
            ],
        );
        assert_eq!(out[5].as_deref(), Some("ok"));
        assert!(out[..5].iter().all(Option::is_none));
        assert_eq!(a.dropped, Losses::lost(1));
    }

    /// A `Start` over an open message counts that message once, and the new one is read whole.
    #[test]
    fn a_message_interrupted_by_a_start_counts_once_and_the_next_is_whole() {
        let mut a = Collector::<8>::new();
        let out = feed_all(
            &mut a,
            &[
                (Form::Start, b"abcd"),
                (Form::Continue, b"efgh"),
                (Form::Start, b"wxyz"),
                (Form::End, b"yy\0\0"),
            ],
        );
        assert_eq!(out[3].as_deref(), Some("wxyzyy"));
        assert_eq!(a.dropped, Losses::lost(1));
    }

    /// An orphan `Continue` is counted once, and the packets up to its `End` are skipped, not counted
    /// again; the next message is read as usual.
    #[test]
    fn the_rest_of_an_orphaned_message_is_skipped_and_counted_once() {
        let mut a = Collector::<8>::new();
        let out = feed_all(
            &mut a,
            &[
                (Form::Continue, b"abcd"),
                (Form::Continue, b"efgh"),
                (Form::End, b"ij\0\0"),
                (Form::Complete, b"ok\0\0"),
            ],
        );
        assert_eq!(out, [None, None, None, Some("ok".to_owned())]);
        assert_eq!(a.dropped, Losses::lost(1));
    }

    /// The zero padding ends the text: a byte after it, in the same packet or a later one, makes the
    /// message invalid, dropped whole and counted.
    #[test]
    fn a_byte_after_the_zero_padding_makes_the_message_invalid() {
        let mut a = Collector::<8>::new();
        assert_eq!(a.feed(Form::Complete, b"ab\0c"), None);
        assert_eq!(a.dropped, Losses::lost(1));
        let out = feed_all(&mut a, &[(Form::Start, b"ab\0\0"), (Form::End, b"cd\0\0")]);
        assert_eq!(out, [None, None]);
        assert_eq!(a.dropped, Losses::lost(2));
        assert_eq!(a.feed(Form::Complete, b"ab\0\0"), Some("ab"));
    }

    #[test]
    fn a_message_past_capacity_is_dropped_whole_and_counted() {
        let mut a = Collector::<6>::new();
        let out = feed_all(
            &mut a,
            &[
                (Form::Start, b"abcd"),
                (Form::Continue, b"efgh"),
                (Form::End, b"ij\0\0"),
            ],
        );
        assert_eq!(out, [None, None, None]);
        assert_eq!(a.dropped, Losses::lost(1));
        // The message ended: the next one is read.
        assert_eq!(a.feed(Form::Complete, b"ok\0\0"), Some("ok"));
    }

    /// A message that is not UTF-8 is dropped whole and counted, never handed
    /// on as a text.
    #[test]
    fn a_message_that_is_not_utf8_is_dropped_and_counted() {
        let mut a = Collector::<8>::new();
        assert_eq!(a.feed(Form::Complete, b"\xFF\xFEab"), None);
        assert_eq!(a.dropped, Losses::lost(1));
        // A character split across two packets is joined before it is read.
        let out = feed_all(&mut a, &[(Form::Start, b"a\xC3"), (Form::End, b"\xA9\0\0")]);
        assert_eq!(out, [None, Some("a\u{e9}".to_owned())]);
        assert_eq!(a.dropped, Losses::lost(1));
    }

    fn text_stream(kind: fn(Packet) -> Stream, text: &[u8]) -> impl Iterator<Item = Stream> {
        text_packets::<14>(text).map(move |(form, bytes)| kind(Packet { form, bytes }))
    }

    fn block_stream(block: u8, text: &[u8]) -> impl Iterator<Item = Stream> {
        text_packets::<13>(text).map(move |(form, bytes)| {
            Stream::FunctionBlockName(FunctionBlockNamePacket {
                block: MaybeReserved::from_raw(block),
                form,
                bytes,
            })
        })
    }

    fn last(
        assembler: &mut stream::TextAssembler,
        stream: impl Iterator<Item = Stream>,
    ) -> Option<stream::Text> {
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
        let mut a = stream::TextAssembler::new();
        let name = "x".repeat(98);
        assert_eq!(
            last(&mut a, text_stream(Stream::EndpointName, name.as_bytes())),
            Some(stream::Text::EndpointName(
                EndpointName::new(&name).unwrap()
            ))
        );
        assert_eq!(
            last(
                &mut a,
                text_stream(Stream::ProductInstanceId, b"serial-0042")
            ),
            Some(stream::Text::ProductInstanceId(
                ProductInstanceId::new("serial-0042").unwrap()
            ))
        );
        assert_eq!(
            last(&mut a, block_stream(3, "b".repeat(91).as_bytes())),
            Some(stream::Text::FunctionBlockName {
                block: MaybeReserved::from_raw(3),
                name: FunctionBlockName::new(&"b".repeat(91)).unwrap()
            })
        );
        assert_eq!(a.dropped(), Losses::ZERO);
    }

    /// Two blocks' names, and an endpoint name between them, are three
    /// messages: none breaks another.
    #[test]
    fn the_kinds_and_the_blocks_assemble_side_by_side() {
        let mut a = stream::TextAssembler::new();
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
        let mut a = stream::TextAssembler::new();
        let done = last(&mut a, text_stream(Stream::ProductInstanceId, &[b'a'; 43]));
        assert_eq!(done, None);
        assert_eq!(a.dropped(), Losses::lost(1));
    }

    /// A text its name type refuses is dropped and counted, never handed on.
    #[test]
    fn a_text_the_name_type_refuses_is_dropped_and_counted() {
        let mut a = stream::TextAssembler::new();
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
        // M2-104 section 1.8: "e" and a combining accent are text that is not in NFC.
        assert_eq!(
            last(
                &mut a,
                text_stream(Stream::EndpointName, "Cafe\u{301}".as_bytes())
            ),
            None
        );
        assert_eq!(a.dropped(), Losses::lost(3));
    }

    fn full(parts: &[(char, usize)]) -> String {
        parts
            .iter()
            .map(|&(c, n)| c.to_string().repeat(n))
            .collect()
    }

    fn names(a: &mut stream::TextAssembler, packets: &[(u8, Form, &[u8])]) -> Vec<(u8, String)> {
        packets
            .iter()
            .filter_map(|&(block, form, bytes)| {
                // A one-byte token: a packet that does not end the text is full.
                let mut b = [0u8; 13];
                let fill = if matches!(form, Form::Start | Form::Continue) {
                    13
                } else {
                    1
                };
                b[..fill].fill(bytes[0]);
                let stream = Stream::FunctionBlockName(FunctionBlockNamePacket {
                    block: MaybeReserved::from_raw(block),
                    form,
                    bytes: b,
                });
                match a.push(stream)? {
                    stream::Text::FunctionBlockName { block, name } => Some((
                        block.raw(function_block::Number::get),
                        name.as_str().to_owned(),
                    )),
                    _ => None,
                }
            })
            .collect()
    }

    /// M2-104 7.1, 7.1.9: Stream messages may interleave and each packet names its block, so two
    /// blocks' names assemble side by side and nothing is lost.
    #[test]
    fn interleaved_blocks_names_both_assemble_and_nothing_is_lost() {
        let mut a = stream::TextAssembler::new();
        let done = names(
            &mut a,
            &[
                (0, Form::Start, b"a"),
                (1, Form::Start, b"b"),
                (0, Form::End, b"A"),
                (1, Form::End, b"B"),
            ],
        );
        assert_eq!(
            done,
            [
                (0, full(&[('a', 13), ('A', 1)])),
                (1, full(&[('b', 13), ('B', 1)]))
            ]
        );
        let done = names(
            &mut a,
            &[
                (4, Form::Start, b"a"),
                (5, Form::Start, b"b"),
                (4, Form::Continue, b"c"),
                (5, Form::Continue, b"d"),
                (5, Form::End, b"e"),
                (4, Form::End, b"f"),
            ],
        );
        assert_eq!(
            done,
            [
                (5, full(&[('b', 13), ('d', 13), ('e', 1)])),
                (4, full(&[('a', 13), ('c', 13), ('f', 1)]))
            ]
        );
        assert_eq!(a.dropped(), Losses::ZERO);
    }

    /// A `Start` for a block with an open name loses that block's name only.
    #[test]
    fn a_start_supersedes_only_its_own_blocks_open_name() {
        let mut a = stream::TextAssembler::new();
        let done = names(
            &mut a,
            &[
                (2, Form::Start, b"a"),
                (3, Form::Start, b"b"),
                (2, Form::Start, b"c"),
                (3, Form::End, b"B"),
                (2, Form::End, b"C"),
            ],
        );
        assert_eq!(
            done,
            [
                (3, full(&[('b', 13), ('B', 1)])),
                (2, full(&[('c', 13), ('C', 1)]))
            ]
        );
        assert_eq!(a.dropped(), Losses::lost(1));
    }

    /// An `End` for a block with no open name is one lost message and leaves other blocks' names
    /// and the other kinds' open.
    #[test]
    fn an_orphan_end_for_an_idle_block_counts_once_and_leaves_other_regions_open() {
        let mut a = stream::TextAssembler::new();
        let done = names(
            &mut a,
            &[
                (1, Form::Start, b"a"),
                (7, Form::End, b"z"),
                (1, Form::End, b"A"),
            ],
        );
        assert_eq!(done, [(1, full(&[('a', 13), ('A', 1)]))]);
        assert_eq!(a.dropped(), Losses::lost(1));
    }

    /// A Function Block number is `0..=31`: each has its own region, the last included, and a
    /// reserved number has none.
    #[test]
    fn every_function_block_number_has_a_region() {
        let mut a = stream::TextAssembler::new();
        let starts: Vec<_> = (0..32).map(|b| (b, Form::Start, &b"x"[..])).collect();
        assert!(names(&mut a, &starts).is_empty());
        let ends: Vec<_> = (0..32).rev().map(|b| (b, Form::End, &b"y"[..])).collect();
        let done = names(&mut a, &ends);
        assert_eq!(done.len(), 32);
        assert!(
            done.iter()
                .all(|(_, name)| *name == full(&[('x', 13), ('y', 1)]))
        );
        assert_eq!(a.dropped(), Losses::ZERO);
        assert!(names(&mut a, &[(32, Form::Complete, b"x")]).is_empty());
        assert_eq!(a.dropped(), Losses::lost(1));
    }

    /// A Stream message that is no text packet changes nothing.
    #[test]
    fn a_stream_message_that_is_no_text_is_none() {
        let mut a = stream::TextAssembler::new();
        assert_eq!(a.push(Stream::StartOfClip), None);
        assert_eq!(a.dropped(), Losses::ZERO);
    }
}
