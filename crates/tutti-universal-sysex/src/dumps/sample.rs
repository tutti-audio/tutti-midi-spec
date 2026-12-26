//! The Sample Dump handshake (M1 pp.35 to 39): [`Sender`] and [`Receiver`].
//!
//! Both ends use one device id, the sampler's. A sample word is offset binary: all zeros is full
//! negative and all ones full positive; [`Format::to_word`] and [`Format::to_signed`] convert.
//!
//! # Examples
//!
//! Sending a sample to a sampler. The "sampler" here is the other engine of this module; with a
//! real one, `answers` are the SysEx messages from its port:
//!
//! ```
//! use tutti_midi1::{U7, U14, data_types::U28};
//! use tutti_ump::{Instant, reserved::MaybeReserved};
//! use tutti_universal_sysex::dumps::{Action, Sink, Stored, sample};
//! use tutti_universal_sysex::sample_dump::{Format, Header, LoopType, Period, WordNumber};
//! use tutti_universal_sysex::{DeviceId, Recipient};
//!
//! let audio: [i16; 100] = core::array::from_fn(|i| i as i16 * 300);
//! let format = Format::new(16).unwrap();
//! let header = Header {
//!     sample: U14::new(3).unwrap(),
//!     format,
//!     period: Period::new(22_676).unwrap(), // 44.1 kHz
//!     length: WordNumber::new(100).unwrap(),
//!     loop_start: WordNumber::new(0).unwrap(),
//!     loop_end: WordNumber::new(99).unwrap(),
//!     loop_type: MaybeReserved::Value(LoopType::Off),
//! };
//! let words = audio.iter().map(move |&s| format.to_word(s.into()).unwrap());
//! let id = Recipient::Device(DeviceId::DEFAULT);
//! let now = Instant::from_micros(0);
//!
//! let mut to_sampler = Vec::new();
//! let mut sender = sample::Sender::new(id, header, words, now, &mut to_sampler);
//! # struct Memory(u64);
//! # impl Sink<U28> for Memory {
//! #     fn store(&mut self, at: u64, words: &[U28]) -> Stored {
//! #         self.0 = at + words.len() as u64;
//! #         Stored::Ready
//! #     }
//! # }
//! # let mut sampler = sample::Receiver::new(id, core::time::Duration::from_secs(1));
//! # let mut answers = Vec::new();
//! while let Some(action) = to_sampler.pop() {
//!     match action {
//!         Action::Send(message) => {
//!             // Write `message` to the port, and give the sampler's reply to the sender:
//! #           sampler.on_message(message.as_slice(), now, &mut answers);
//! #           while let Some(answer) = answers.pop() {
//! #               match answer {
//! #                   Action::Send(reply) => sender.on_message(reply.as_slice(), now, &mut to_sampler),
//! #                   Action::Offered(_) => sampler.accept(Memory(0), now, &mut answers),
//! #                   Action::Done(end) => assert!(end.unwrap().is_complete()),
//! #               }
//! #           }
//!         }
//!         Action::Done(end) => assert_eq!(end.unwrap().count, 100),
//!     }
//!     // With nothing from the port, `sender.on_timeout(now, &mut to_sampler)` once
//!     // `sender.deadline()` has passed.
//! }
//! assert!(sender.is_finished());
//! # assert_eq!(sampler.sink().unwrap().0, 100);
//! ```

use core::time::Duration;

use tutti_midi1::{U7, U14, data_types::U28};
use tutti_ump::{Instant, sysex7};

use super::{
    Action, Arrived, Failure, MAX_PAYLOAD, Sink, Source, Stored, Transfer, classify, distance,
    next, to_payload,
};
use crate::Recipient;
use crate::sample_dump::{
    DataPacket, Format, Handshake, HandshakeFlag, Header, LoopNumber, LoopPointTransmission,
    LoopTarget, Message, PACKET_BYTES,
};
use crate::universal::{NonRealTime, Payload};

/// The most words a packet carries (M1 p.39: 30, 40 or 60).
const MAX_WORDS: usize = 60;
/// How long a sender waits for a reply to the Dump Header (M1 p.39: at least two seconds).
const HEADER_REPLY: Duration = Duration::from_secs(2);
/// How long a sender waits for a reply to a data packet (M1 p.39).
const PACKET_REPLY: Duration = Duration::from_millis(20);
/// How long an offered header waits for your answer before the receiver sends WAIT for you:
/// half the sender's time.
const AUTO_WAIT: Duration = Duration::from_secs(1);
/// A packet number up to this many ahead means packets were lost; further ahead is an old one.
const MAX_LOST: u8 = 63;
/// The data packet's sub-ID#1.
const PACKET_SUB_ID: &[u8] = &[0x02];

impl Format {
    /// The word of a signed sample value, or `None` if it does not fit. A word is offset binary:
    /// all zeros is full negative and all ones full positive.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::sample_dump::Format;
    ///
    /// let twelve = Format::new(12).unwrap();
    /// assert_eq!(twelve.to_word(-2048).unwrap().get(), 0x000);
    /// assert_eq!(twelve.to_word(2047).unwrap().get(), 0xFFF);
    /// assert_eq!(twelve.to_word(2048), None);
    /// assert_eq!(twelve.to_signed(twelve.to_word(0).unwrap()), 0);
    /// ```
    ///
    /// Specification: M1 p.39.
    #[must_use]
    pub fn to_word(self, value: i32) -> Option<U28> {
        let word = u32::try_from(value.checked_add(self.zero_word())?).ok()?;
        (word < self.value_count())
            .then(|| U28::new(word))
            .flatten()
    }

    /// The signed sample value of a word. Bits above the format's are ignored.
    ///
    /// See [`to_word`](Self::to_word).
    #[must_use]
    pub fn to_signed(self, word: U28) -> i32 {
        let value_bits = word.get() % self.value_count();
        value_bits.cast_signed() - self.zero_word()
    }

    /// How many values a word takes: two to the power of the format's bits.
    fn value_count(self) -> u32 {
        2_u32.pow(u32::from(self.get()))
    }

    /// The word of the value zero.
    fn zero_word(self) -> i32 {
        (self.value_count() / 2).cast_signed()
    }
}

impl Header {
    /// The sustain loop as loop number 00 00, which is the same loop (M1 p.38).
    ///
    /// # Examples
    ///
    /// See [`set_sustain_loop`](Self::set_sustain_loop).
    #[must_use]
    pub fn sustain_loop(&self) -> LoopPointTransmission {
        LoopPointTransmission {
            sample: self.sample,
            target: LoopTarget::Loop(SUSTAIN),
            loop_type: self.loop_type,
            start: self.loop_start,
            end: self.loop_end,
        }
    }

    /// Puts a loop transmission for loop 00 00 of this sample into the header, and returns
    /// whether it was one.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::U14;
    /// use tutti_ump::reserved::MaybeReserved;
    /// use tutti_universal_sysex::sample_dump::{Format, Header, LoopType, Period, WordNumber};
    ///
    /// let word = |number| WordNumber::new(number).unwrap();
    /// let mut header = Header {
    ///     sample: U14::MIN,
    ///     format: Format::new(16).unwrap(),
    ///     period: Period::new(20_833).unwrap(),
    ///     length: word(1000),
    ///     loop_start: word(10),
    ///     loop_end: word(900),
    ///     loop_type: MaybeReserved::Value(LoopType::Forward),
    /// };
    /// let mut change = header.sustain_loop();
    /// change.start = word(20);
    /// assert!(header.set_sustain_loop(&change));
    /// assert_eq!(header.loop_start, word(20));
    /// ```
    pub fn set_sustain_loop(&mut self, change: &LoopPointTransmission) -> bool {
        let is_sustain = change.sample == self.sample && change.target == LoopTarget::Loop(SUSTAIN);
        if is_sustain {
            self.loop_type = change.loop_type;
            self.loop_start = change.start;
            self.loop_end = change.end;
        }
        is_sustain
    }
}

const SUSTAIN: LoopNumber = LoopNumber::new(0).unwrap();

fn dump_message(message: NonRealTime) -> Option<Message> {
    match message {
        NonRealTime::SampleDump(message) => Some(message),
        _ => None,
    }
}

fn encode(to: Recipient, message: Message) -> Payload<MAX_PAYLOAD> {
    to_payload(to, NonRealTime::SampleDump(message))
}

fn handshake(to: Recipient, flag: HandshakeFlag, packet: U7) -> Payload<MAX_PAYLOAD> {
    encode(to, Message::Handshake(Handshake { flag, packet }))
}

#[derive(Clone, Copy, Debug)]
enum Sending {
    Header(Instant),
    Packet(Instant),
    /// Told to wait; `before_data` if no packet has gone yet.
    Paused {
        before_data: bool,
    },
    Done,
}

/// The end that has the sample.
///
/// It sends the Dump Header, waits for the reply, then sends the data packets one by one as they
/// are acknowledged, or as the replies stay away. See [the module's example](self#examples).
///
/// Specification: M1 pp.36 to 39.
#[derive(Clone, Debug)]
pub struct Sender<S> {
    id: Recipient,
    length: u32,
    format: Format,
    source: S,
    state: Sending,
    sent: u32,
    number: U7,
    last_sent: Payload<MAX_PAYLOAD>,
}

impl<S: Source<U28>> Sender<S> {
    /// Starts a dump at `now`: adds the Dump Header to `out`.
    ///
    /// `source` gives the `header.length` words of the sample, each below two to the power of
    /// `header.format`.
    #[must_use]
    pub fn new(
        id: Recipient,
        header: Header,
        source: S,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Self {
        let last_sent = encode(id, Message::DumpHeader(header));
        out.extend([Action::Send(last_sent)]);
        Self {
            id,
            length: header.length.get(),
            format: header.format,
            source,
            state: Sending::Header(now + HEADER_REPLY),
            sent: 0,
            number: U7::MIN,
            last_sent,
        }
    }

    /// Answers a Dump Request, if `message` is one for this device and `library` has the sample
    /// it asks for. A request for a number it does not have is ignored (M1 p.37).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::{U14, data_types::U28};
    /// use tutti_ump::Instant;
    /// use tutti_universal_sysex::dumps::sample::Sender;
    /// use tutti_universal_sysex::sample_dump::Header;
    /// use tutti_universal_sysex::{DeviceId, Recipient};
    ///
    /// let id = Recipient::Device(DeviceId::DEFAULT);
    /// let request = [0x7E, 0x00, 0x03, 0x05, 0x00]; // sample 5
    /// let message = request.map(|byte| tutti_midi1::U7::new(byte).unwrap());
    /// let mut out = Vec::new();
    /// let empty_bank = |_: U14| None::<(Header, core::iter::Empty<U28>)>;
    /// let sender = Sender::answer(id, &message[..], empty_bank, Instant::from_micros(0), &mut out);
    /// assert!(sender.is_none() && out.is_empty());
    /// ```
    pub fn answer<'a>(
        id: Recipient,
        message: impl Into<sysex7::Payload<'a>>,
        library: impl FnOnce(U14) -> Option<(Header, S)>,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Option<Self> {
        let Arrived::Message(Message::DumpRequest(number)) =
            classify(message.into(), id, PACKET_SUB_ID, dump_message)
        else {
            return None;
        };
        let (header, source) = library(number)?;
        Some(Self::new(id, header, source, now, out))
    }

    /// Returns when to call [`on_timeout`](Self::on_timeout), or `None` while the sender has
    /// been told to wait and once it is over.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        match self.state {
            Sending::Header(deadline) | Sending::Packet(deadline) => Some(deadline),
            Sending::Paused { .. } | Sending::Done => None,
        }
    }

    /// Returns whether the transfer is over.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        matches!(self.state, Sending::Done)
    }

    /// Takes a SysEx message from the other device.
    pub fn on_message<'a>(
        &mut self,
        message: impl Into<sysex7::Payload<'a>>,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) {
        let before_data = match self.state {
            Sending::Header(_) => true,
            Sending::Packet(_) => false,
            Sending::Paused { before_data } => before_data,
            Sending::Done => return,
        };
        let Arrived::Message(message) =
            classify(message.into(), self.id, PACKET_SUB_ID, dump_message)
        else {
            return;
        };
        let Message::Handshake(Handshake { flag, packet }) = message else {
            if matches!(self.state, Sending::Paused { .. }) {
                self.abort(Failure::Unexpected, out);
            }
            return;
        };
        match flag {
            HandshakeFlag::Cancel => self.finish(Err(Failure::Cancelled), out),
            HandshakeFlag::Wait => self.state = Sending::Paused { before_data },
            // The number of the reply to a header says nothing.
            HandshakeFlag::Ack if before_data => self.send_next(now, out),
            HandshakeFlag::Ack if packet == self.number => self.send_next(now, out),
            // The header arrived wrong: send it again.
            HandshakeFlag::Nak if before_data => {
                self.state = Sending::Header(now + HEADER_REPLY);
                out.extend([Action::Send(self.last_sent)]);
            }
            HandshakeFlag::Nak if packet == self.number => {
                self.state = Sending::Packet(now + PACKET_REPLY);
                out.extend([Action::Send(self.last_sent)]);
            }
            // Another number: this sender sends in order, and ignores it (M1 p.39).
            _ => {}
        }
    }

    /// Tells the sender that the time is `now`. With no reply in time it takes the link as open
    /// loop and goes on (M1 p.39). Calling it early does nothing.
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action>) {
        if self.deadline().is_some_and(|deadline| now >= deadline) {
            self.send_next(now, out);
        }
    }

    /// Stops the dump: adds a CANCEL to `out`.
    pub fn cancel(&mut self, out: &mut impl Extend<Action>) {
        if !self.is_finished() {
            self.abort(Failure::Stopped, out);
        }
    }

    fn abort(&mut self, failure: Failure, out: &mut impl Extend<Action>) {
        out.extend([Action::Send(handshake(
            self.id,
            HandshakeFlag::Cancel,
            self.number,
        ))]);
        self.finish(Err(failure), out);
    }

    fn finish(&mut self, end: Result<Transfer, Failure>, out: &mut impl Extend<Action>) {
        self.state = Sending::Done;
        out.extend([Action::Done(end)]);
    }

    /// Sends the next packet, or ends.
    fn send_next(&mut self, now: Instant, out: &mut impl Extend<Action>) {
        if self.sent == self.length {
            let count = u64::from(self.sent);
            self.finish(
                Ok(Transfer {
                    count,
                    missing: 0,
                    damaged: 0,
                }),
                out,
            );
            return;
        }
        let number = if self.sent == 0 {
            U7::MIN
        } else {
            next(self.number)
        };
        self.number = number;
        let Some((packet, words)) = self.packet(number) else {
            self.abort(Failure::Source, out);
            return;
        };
        self.sent += words;
        self.last_sent = encode(self.id, Message::DataPacket(packet));
        self.state = Sending::Packet(now + PACKET_REPLY);
        out.extend([Action::Send(self.last_sent)]);
    }

    /// The next packet, its unused words zero (M1 p.39), and how many words of the sample it
    /// carries.
    fn packet(&mut self, number: U7) -> Option<(DataPacket, u32)> {
        let mut words = [U28::MIN; MAX_WORDS];
        let left = self.length - self.sent;
        let count = u32::try_from(self.format.words_per_packet())
            .ok()?
            .min(left);
        let words = &mut words[..count as usize];
        let mut filled = 0;
        while filled < words.len() {
            match self.source.read(&mut words[filled..]) {
                Ok(0) | Err(_) => return None,
                Ok(read) => filled += read,
            }
        }
        let mut packet = DataPacket::new(number);
        for (index, word) in words.iter().enumerate() {
            packet.set_word(self.format, index, *word).ok()?;
        }
        Some((packet, count))
    }
}

/// Where a receiver is in a dump.
#[derive(Clone, Copy, Debug)]
struct Progress {
    header: Header,
    /// The number of the packet expected next.
    expected: U7,
    /// The position of that packet's first word.
    position: u64,
    missing: u64,
    damaged: u64,
    /// The data of the expected packet, which arrived at its full length with a wrong checksum.
    /// If the next packet has the next number, or none comes and these were the last words, the
    /// sender is not sending it again.
    damaged_packet: Option<[U7; PACKET_BYTES]>,
}

impl Progress {
    fn length(&self) -> u64 {
        u64::from(self.header.length.get())
    }

    fn per_packet(&self) -> u64 {
        self.header.format.words_per_packet() as u64
    }

    fn transfer(&self) -> Result<Transfer, Failure> {
        Ok(Transfer {
            count: self.position - self.missing,
            missing: self.missing,
            damaged: self.damaged,
        })
    }

    /// Puts the words of `packet` that are part of the sample at the start of `into`, moves past
    /// them, and returns how many they are.
    fn unpack(&mut self, packet: &DataPacket, into: &mut [U28]) -> usize {
        let count = self.per_packet().min(self.length() - self.position) as usize;
        for (index, word) in into[..count].iter_mut().enumerate() {
            *word = packet.word(self.header.format, index).unwrap_or(U28::MIN);
        }
        self.position += count as u64;
        count
    }

    /// The number of the last packet taken.
    fn previous_number(&self) -> U7 {
        U7::masked(self.expected.get().wrapping_add(0x7F))
    }
}

#[derive(Clone, Copy, Debug)]
enum Receiving {
    Idle,
    /// A Dump Request is out.
    Requested(Option<Instant>),
    /// A header waits for the app; the time is when to send WAIT for it.
    Offered(Header, Option<Instant>),
    Packets(Progress, Instant),
    /// The sink is busy with the last packet.
    Storing(Progress),
}

/// The end that takes the sample.
///
/// A header that arrives is [offered](Action::Offered) to you: [`accept`](Self::accept) it
/// with a sink, [`wait`](Self::wait) or [`refuse`](Self::refuse). Each packet is checked, put
/// into the sink and acknowledged. After one dump the receiver takes the next.
///
/// # Examples
///
/// See [the module's example](self#examples).
///
/// Specification: M1 pp.36 to 39.
#[derive(Clone, Debug)]
pub struct Receiver<K> {
    id: Recipient,
    idle: Duration,
    sink: Option<K>,
    state: Receiving,
}

type Out = Action<Header>;

impl<K: Sink<U28>> Receiver<K> {
    /// A receiver for the device `id`. A dump whose next packet does not come within `idle` has
    /// failed; the specification sets no time, so you choose it.
    #[must_use]
    pub fn new(id: Recipient, idle: Duration) -> Self {
        Self {
            id,
            idle,
            sink: None,
            state: Receiving::Idle,
        }
    }

    /// Asks the other device for its sample `number`: adds a Dump Request to `out`. Its header is
    /// then offered like any other. A dump that was running is forgotten.
    pub fn request(&mut self, number: U14, now: Instant, out: &mut impl Extend<Out>) {
        self.state = Receiving::Requested(Some(now + HEADER_REPLY));
        out.extend([Out::Send(encode(self.id, Message::DumpRequest(number)))]);
    }

    /// Returns when to call [`on_timeout`](Self::on_timeout), if ever.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        match self.state {
            Receiving::Requested(deadline) | Receiving::Offered(_, deadline) => deadline,
            Receiving::Packets(_, deadline) => Some(deadline),
            Receiving::Idle | Receiving::Storing(_) => None,
        }
    }

    /// Returns whether no dump is under way.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        matches!(self.state, Receiving::Idle)
    }

    /// The sink of the last dump accepted.
    #[must_use]
    pub fn sink(&self) -> Option<&K> {
        self.sink.as_ref()
    }

    /// The sink of the last dump accepted, to change: to write out what a
    /// [pending](Stored::Pending) one has taken, for example.
    pub fn sink_mut(&mut self) -> Option<&mut K> {
        self.sink.as_mut()
    }

    /// Takes the sink out, once the transfer is over: `None` while one is under way.
    pub fn take_sink(&mut self) -> Option<K> {
        if self.is_idle() {
            self.sink.take()
        } else {
            None
        }
    }

    /// Takes the offered dump into `sink`: adds an ACK to `out`. Does nothing if no header is
    /// offered.
    pub fn accept(&mut self, sink: K, now: Instant, out: &mut impl Extend<Out>) {
        let Receiving::Offered(header, _) = self.state else {
            return;
        };
        self.sink = Some(sink);
        out.extend([Out::Send(handshake(self.id, HandshakeFlag::Ack, U7::MIN))]);
        let progress = Progress {
            header,
            expected: U7::MIN,
            position: 0,
            missing: 0,
            damaged: 0,
            damaged_packet: None,
        };
        self.continue_or_finish(progress, now, out);
    }

    /// Tells the sender to wait while you decide about the offered header, for example while you
    /// ask the user: adds a WAIT to `out`.
    pub fn wait(&mut self, out: &mut impl Extend<Out>) {
        if let Receiving::Offered(header, _) = self.state {
            self.state = Receiving::Offered(header, None);
            out.extend([Out::Send(handshake(self.id, HandshakeFlag::Wait, U7::MIN))]);
        }
    }

    /// Stops the dump, offered or running: adds a CANCEL to `out`.
    pub fn refuse(&mut self, out: &mut impl Extend<Out>) {
        if !self.is_idle() {
            self.abort(Failure::Stopped, U7::MIN, out);
        }
    }

    /// Tells the receiver that the sink has stored what it was [pending](Stored::Pending) with: adds
    /// the ACK to `out`.
    pub fn mark_stored(&mut self, now: Instant, out: &mut impl Extend<Out>) {
        if let Receiving::Storing(progress) = self.state {
            out.extend([Out::Send(handshake(
                self.id,
                HandshakeFlag::Ack,
                progress.previous_number(),
            ))]);
            self.continue_or_finish(progress, now, out);
        }
    }

    /// Takes a SysEx message from the other device.
    pub fn on_message<'a>(
        &mut self,
        message: impl Into<sysex7::Payload<'a>>,
        now: Instant,
        out: &mut impl Extend<Out>,
    ) {
        let message = match classify(message.into(), self.id, PACKET_SUB_ID, dump_message) {
            Arrived::Message(message) => message,
            Arrived::BadPacket(bytes) => {
                if let Receiving::Packets(mut progress, _) = self.state {
                    // `7E dev 02 kk`, the data and the checksum.
                    if let Some((number, data)) = bytes.get(3).zip(bytes.get(4..4 + PACKET_BYTES))
                        && bytes.len() == 5 + PACKET_BYTES
                        && *number == progress.expected.get()
                    {
                        progress.damaged_packet =
                            Some(core::array::from_fn(|at| U7::masked(data[at])));
                    }
                    self.state = Receiving::Packets(progress, now + self.idle);
                    out.extend([Out::Send(handshake(
                        self.id,
                        HandshakeFlag::Nak,
                        progress.expected,
                    ))]);
                }
                return;
            }
            Arrived::Other => return,
        };
        match (message, self.state) {
            (Message::DumpHeader(header), Receiving::Idle | Receiving::Requested(_)) => {
                self.state = Receiving::Offered(header, Some(now + AUTO_WAIT));
                out.extend([Out::Offered(header)]);
            }
            // The header again, before any data: the ACK was lost.
            (Message::DumpHeader(header), Receiving::Packets(progress, _))
                if progress.position == 0 && progress.header == header =>
            {
                out.extend([Out::Send(handshake(self.id, HandshakeFlag::Ack, U7::MIN))]);
            }
            (Message::DataPacket(packet), Receiving::Packets(progress, _)) => {
                self.receive_packet(&packet, progress, now, out);
            }
            (Message::DataPacket(packet), Receiving::Storing(progress)) => {
                if packet.number == progress.previous_number() {
                    out.extend([Out::Send(handshake(
                        self.id,
                        HandshakeFlag::Wait,
                        packet.number,
                    ))]);
                } else {
                    // The sender did not get the WAIT and went on.
                    self.receive_packet(&packet, progress, now, out);
                }
            }
            (
                Message::Handshake(Handshake { flag, .. }),
                Receiving::Requested(_) | Receiving::Packets(..) | Receiving::Storing(_),
            ) => match flag {
                HandshakeFlag::Cancel => self.finish(Err(Failure::Cancelled), out),
                HandshakeFlag::Wait if matches!(self.state, Receiving::Requested(_)) => {
                    self.state = Receiving::Requested(None);
                }
                _ => {}
            },
            (Message::Handshake(handshake), Receiving::Offered(..))
                if handshake.flag == HandshakeFlag::Cancel =>
            {
                self.finish(Err(Failure::Cancelled), out);
            }
            _ => {}
        }
    }

    /// Tells the receiver that the time is `now`. Calling it early does nothing.
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Out>) {
        if self.deadline().is_none_or(|deadline| now < deadline) {
            return;
        }
        match self.state {
            Receiving::Offered(..) => self.wait(out),
            // The packet that was wrong was the last: a one-way sender sends nothing after it,
            // so take it as if its checksum had matched (M1 p.39).
            Receiving::Packets(mut progress, _)
                if progress.damaged_packet.is_some()
                    && progress.position + progress.per_packet() >= progress.length() =>
            {
                if let Some(data) = progress.damaged_packet.take() {
                    progress.damaged += progress.length() - progress.position;
                    let packet = DataPacket {
                        number: progress.expected,
                        data,
                    };
                    self.receive_packet(&packet, progress, now, out);
                }
            }
            _ => self.finish(Err(Failure::NoReply), out),
        }
    }

    fn receive_packet(
        &mut self,
        packet: &DataPacket,
        mut progress: Progress,
        now: Instant,
        out: &mut impl Extend<Out>,
    ) {
        let distance = distance(progress.expected, packet.number);
        if progress.position > 0 && packet.number == progress.previous_number() {
            // Sent again: it is stored already.
            self.state = Receiving::Packets(progress, now + self.idle);
            out.extend([Out::Send(handshake(
                self.id,
                HandshakeFlag::Ack,
                packet.number,
            ))]);
            return;
        }
        if distance > MAX_LOST {
            return;
        }
        let start;
        let mut words = [U28::MIN; 2 * MAX_WORDS];
        let mut filled = 0;
        match progress.damaged_packet.take() {
            // The sender went on past the packet that was wrong: take it as if its checksum
            // had matched (M1 p.39).
            Some(data) if distance == 1 => {
                start = progress.position;
                let bad = DataPacket {
                    number: progress.expected,
                    data,
                };
                filled = progress.unpack(&bad, &mut words);
                progress.damaged += filled as u64;
            }
            // Packets were lost: keep the positions, and count what is missing (M1 p.39 has a
            // receiver that cannot reorder go on).
            _ => {
                let lost = (u64::from(distance) * progress.per_packet())
                    .min(progress.length() - progress.position);
                progress.position += lost;
                progress.missing += lost;
                start = progress.position;
            }
        }
        filled += progress.unpack(packet, &mut words[filled..]);
        let words = &words[..filled];
        let answer = match &mut self.sink {
            Some(sink) if !words.is_empty() => sink.store(start, words),
            _ => Stored::Ready,
        };
        progress.expected = next(packet.number);
        match answer {
            Stored::Ready => {
                out.extend([Out::Send(handshake(
                    self.id,
                    HandshakeFlag::Ack,
                    packet.number,
                ))]);
                self.continue_or_finish(progress, now, out);
            }
            Stored::Pending => {
                self.state = Receiving::Storing(progress);
                out.extend([Out::Send(handshake(
                    self.id,
                    HandshakeFlag::Wait,
                    packet.number,
                ))]);
            }
            Stored::Full => self.abort(Failure::Full, packet.number, out),
        }
    }

    fn continue_or_finish(&mut self, progress: Progress, now: Instant, out: &mut impl Extend<Out>) {
        if progress.position >= progress.length() {
            self.finish(progress.transfer(), out);
        } else {
            self.state = Receiving::Packets(progress, now + self.idle);
        }
    }

    fn abort(&mut self, failure: Failure, packet: U7, out: &mut impl Extend<Out>) {
        out.extend([Out::Send(handshake(self.id, HandshakeFlag::Cancel, packet))]);
        self.finish(Err(failure), out);
    }

    fn finish(&mut self, end: Result<Transfer, Failure>, out: &mut impl Extend<Out>) {
        self.state = Receiving::Idle;
        out.extend([Out::Done(end)]);
    }
}
