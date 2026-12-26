//! The File Dump handshake (M1 pp.41 to 46): [`Sender`], [`Receiver`] and, for a device that
//! is asked for a file, [`Requested`].
//!
//! Every message is addressed to the other end. The first one, a Request or a Header, also says
//! who sent it, and the replies go there.
//!
//! # Examples
//!
//! Receiving a file. The other end here is the other engine of this module; with a real device,
//! `to_receiver` holds the SysEx messages from its port:
//!
//! ```
//! use core::time::Duration;
//! use tutti_midi1::data_types::U28;
//! use tutti_ump::Instant;
//! use tutti_universal_sysex::dumps::{Action, Sink, Stored, file};
//! use tutti_universal_sysex::file_dump::{Name, Type};
//! use tutti_universal_sysex::{DeviceId, Recipient};
//!
//! let me = DeviceId::new(1).unwrap();
//! let device = DeviceId::new(2).unwrap();
//! let now = Instant::from_micros(0);
//!
//! // Where the file goes: here into memory, and as well into a file on disk.
//! struct Kept(Vec<u8>);
//! impl Sink<u8> for Kept {
//!     fn store(&mut self, _position: u64, bytes: &[u8]) -> Stored {
//!         self.0.extend_from_slice(bytes);
//!         Stored::Ready
//!     }
//! }
//!
//! let mut to_device = Vec::new();
//! let mut receiver = file::Receiver::new(me, Duration::from_secs(1));
//! receiver.request(Recipient::Device(device), Type::MIDI, Name::default(), now, &mut to_device);
//! # let song = b"MThd".to_vec();
//! # let mut sender = None;
//! # let mut to_receiver = Vec::new();
//! while let Some(action) = to_device.pop() {
//!     match action {
//!         Action::Send(message) => {
//!             // Write `message` to the port, and give each reply to the receiver:
//! #           match &mut sender {
//! #               None => {
//! #                   let asked = file::Requested::new(device, message.as_slice(), now).unwrap();
//! #                   sender = asked.send(
//! #                       Name::new("song.mid").unwrap(),
//! #                       U28::new(4).unwrap(),
//! #                       song.clone().into_iter(),
//! #                       now,
//! #                       &mut to_receiver,
//! #                   );
//! #               }
//! #               Some(sender) => sender.on_message(message.as_slice(), now, &mut to_receiver),
//! #           }
//! #           while let Some(sent) = to_receiver.pop() {
//! #               let Action::Send(reply) = sent else { continue };
//!             receiver.on_message(reply.as_slice(), now, &mut to_device);
//! #           }
//!         }
//!         // The header says what is coming: take it.
//!         Action::Offered(header) => {
//!             assert_eq!(header.name.as_str(), "song.mid");
//!             receiver.accept(Kept(Vec::new()), now, &mut to_device);
//!         }
//!         Action::Done(end) => assert_eq!(end.unwrap().count, 4),
//!     }
//! }
//! assert_eq!(receiver.sink().unwrap().0, b"MThd");
//! ```

use core::time::Duration;

use tutti_midi1::{U7, data_types::U28};
use tutti_ump::{Instant, sysex7};

use super::{
    Action, Arrived, Failure, MAX_PAYLOAD, Sink, Source, Stored, Transfer, classify, next,
    to_payload,
};
use crate::file_dump::{DataPacket, Header, Message, Name, PACKET_MAX_BYTES, Request, Type};
use crate::sample_dump::{self, Handshake, HandshakeFlag};
use crate::universal::{NonRealTime, Payload};
use crate::{DeviceId, Recipient};

/// How long after a Request or a Header a reply comes (M1 pp.45 and 46).
const HEADER_REPLY: Duration = Duration::from_millis(200);
/// How long a sender waits for a reply to a data packet (M1 p.46).
const PACKET_REPLY: Duration = Duration::from_millis(50);
/// How long an offered header waits for your answer before the receiver sends WAIT for you:
/// half the sender's time.
const AUTO_WAIT: Duration = Duration::from_millis(100);
/// The errors in a row on one packet that end the transfer (M1 p.44).
const MAX_ERRORS: u8 = 3;
/// The data packet's sub-IDs.
const PACKET_SUB_ID: &[u8] = &[0x07, 0x02];

impl Name {
    /// The extension a received file takes: what follows the last period of the name, or without
    /// one the extension M1 recommends for its type (M1 pp.41 and 42).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_universal_sysex::file_dump::{Name, Type};
    ///
    /// let named = Name::new("song.smf").unwrap();
    /// assert_eq!(named.extension(Type::MIDI), Some("smf"));
    /// assert_eq!(Name::default().extension(Type::MIDI), Some("MID"));
    /// ```
    #[must_use]
    pub fn extension(&self, file_type: Type) -> Option<&str> {
        if let Some((_, extension)) = self.as_str().rsplit_once('.') {
            return Some(extension);
        }
        [
            (Type::MIDI, "MID"),
            (Type::MIDI_EX, "MEX"),
            (Type::ESEQ, "ESQ"),
            (Type::TEXT, "TXT"),
            (Type::BINARY, "BIN"),
            (Type::MACINTOSH, "MAC"),
        ]
        .into_iter()
        .find_map(|(known, extension)| (known == file_type).then_some(extension))
    }
}

fn dump_message(message: NonRealTime) -> Option<DumpMessage> {
    match message {
        NonRealTime::FileDump(message) => Some(DumpMessage::File(message)),
        // The handshakes are those of the Sample Dump.
        NonRealTime::SampleDump(sample_dump::Message::Handshake(handshake)) => {
            Some(DumpMessage::Handshake(handshake))
        }
        _ => None,
    }
}

enum DumpMessage {
    File(Message),
    Handshake(Handshake),
}

fn encode(to: Recipient, message: Message) -> Payload<MAX_PAYLOAD> {
    to_payload(to, NonRealTime::FileDump(message))
}

fn handshake(to: Recipient, flag: HandshakeFlag, packet: U7) -> Payload<MAX_PAYLOAD> {
    let message = sample_dump::Message::Handshake(Handshake { flag, packet });
    to_payload(to, NonRealTime::SampleDump(message))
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

/// The end that has the file.
///
/// It sends the Header, then the file in packets as they are acknowledged or as the replies stay
/// away, then EOF.
///
/// # Examples
///
/// Sending without having been asked:
///
/// ```
/// use tutti_midi1::data_types::U28;
/// use tutti_ump::Instant;
/// use tutti_universal_sysex::dumps::file::Sender;
/// use tutti_universal_sysex::file_dump::{Header, Name, Type};
/// use tutti_universal_sysex::{DeviceId, Recipient};
///
/// let header = Header {
///     source: DeviceId::new(1).unwrap(),
///     file_type: Type::TEXT,
///     length: U28::new(2).unwrap(),
///     name: Name::new("a.txt").unwrap(),
/// };
/// let mut out = Vec::new();
/// let now = Instant::from_micros(0);
/// let sender = Sender::new(Recipient::AllCall, header, b"hi".iter().copied(), now, &mut out);
/// assert!(!sender.is_finished());
/// assert_eq!(out.len(), 1); // the Header
/// ```
///
/// Specification: M1 pp.41 to 46.
#[derive(Clone, Debug)]
pub struct Sender<S> {
    own: Recipient,
    peer: Recipient,
    /// 0 if not known.
    length: u64,
    source: S,
    state: Sending,
    sent: u64,
    number: U7,
    last_sent: Payload<MAX_PAYLOAD>,
}

impl<S: Source<u8>> Sender<S> {
    /// Starts a transfer to `peer` at `now`: adds the Header to `out`. `header.source` is this
    /// device's id, and `source` gives the file's bytes.
    #[must_use]
    pub fn new(
        peer: Recipient,
        header: Header,
        source: S,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Self {
        let length = u64::from(header.length.get());
        let own = Recipient::Device(header.source);
        let last_sent = encode(peer, Message::Header(header));
        out.extend([Action::Send(last_sent)]);
        Self {
            own,
            peer,
            length,
            source,
            state: Sending::Header(now + HEADER_REPLY),
            sent: 0,
            number: U7::MIN,
            last_sent,
        }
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
        let paused = matches!(self.state, Sending::Paused { .. });
        let Handshake { flag, packet } =
            match classify(message.into(), self.own, PACKET_SUB_ID, dump_message) {
                Arrived::Message(DumpMessage::Handshake(handshake)) => handshake,
                Arrived::Message(DumpMessage::File(_)) | Arrived::BadPacket(_) if paused => {
                    self.abort(Failure::Unexpected, out);
                    return;
                }
                _ => return,
            };
        match flag {
            HandshakeFlag::Cancel => self.finish(Err(Failure::Cancelled), out),
            HandshakeFlag::Wait => self.state = Sending::Paused { before_data },
            // The number of the reply to a header says nothing (M1 p.44).
            HandshakeFlag::Ack if before_data => self.send_next(now, out),
            HandshakeFlag::Ack | HandshakeFlag::Nak if !before_data && packet != self.number => {
                self.abort(Failure::WrongNumber, out);
            }
            HandshakeFlag::Ack => self.send_next(now, out),
            // The header arrived wrong: send it again.
            HandshakeFlag::Nak if before_data => {
                self.state = Sending::Header(now + HEADER_REPLY);
                out.extend([Action::Send(self.last_sent)]);
            }
            HandshakeFlag::Nak => {
                self.state = Sending::Packet(now + PACKET_REPLY);
                out.extend([Action::Send(self.last_sent)]);
            }
            HandshakeFlag::EndOfFile => {}
        }
    }

    /// Tells the sender that the time is `now`. With no reply in time it takes the link as open
    /// loop and goes on (M1 p.46). Calling it early does nothing.
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action>) {
        if self.deadline().is_some_and(|deadline| now >= deadline) {
            self.send_next(now, out);
        }
    }

    /// Stops the transfer: adds a CANCEL to `out`.
    pub fn cancel(&mut self, out: &mut impl Extend<Action>) {
        if !self.is_finished() {
            self.abort(Failure::Stopped, out);
        }
    }

    fn abort(&mut self, failure: Failure, out: &mut impl Extend<Action>) {
        out.extend([Action::Send(handshake(
            self.peer,
            HandshakeFlag::Cancel,
            self.number,
        ))]);
        self.finish(Err(failure), out);
    }

    fn finish(&mut self, end: Result<Transfer, Failure>, out: &mut impl Extend<Action>) {
        self.state = Sending::Done;
        out.extend([Action::Done(end)]);
    }

    /// Sends the next packet, or EOF after the last.
    fn send_next(&mut self, now: Instant, out: &mut impl Extend<Action>) {
        let mut data = [0; PACKET_MAX_BYTES];
        let wanted = match self.length {
            0 => PACKET_MAX_BYTES,
            length => (length - self.sent).min(PACKET_MAX_BYTES as u64) as usize,
        };
        let mut filled = 0;
        while filled < wanted {
            match self.source.read(&mut data[filled..wanted]) {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(_) => {
                    self.abort(Failure::Source, out);
                    return;
                }
            }
        }
        if self.length > 0 && filled < wanted {
            self.abort(Failure::Length, out);
            return;
        }
        let number = if self.sent == 0 {
            U7::MIN
        } else {
            next(self.number)
        };
        // An empty packet is no packet: the file has ended.
        let Ok(packet) = DataPacket::new(number, &data[..filled]) else {
            out.extend([Action::Send(handshake(
                self.peer,
                HandshakeFlag::EndOfFile,
                self.number,
            ))]);
            let count = self.sent;
            self.finish(
                Ok(Transfer {
                    count,
                    missing: 0,
                    damaged: 0,
                }),
                out,
            );
            return;
        };
        self.number = number;
        self.sent += filled as u64;
        self.last_sent = encode(self.peer, Message::DataPacket(packet));
        self.state = Sending::Packet(now + PACKET_REPLY);
        out.extend([Action::Send(self.last_sent)]);
    }
}

/// A File Dump Request that arrived, until you answer it.
///
/// [`send`](Self::send) makes it the [`Sender`], [`refuse`](Self::refuse) cancels it, and
/// [`wait`](Self::wait) asks the requester for time, for example while you ask the user. Until
/// then give it the messages that arrive, so that it hears a CANCEL, and call
/// [`on_timeout`](Self::on_timeout) once its [`deadline`](Self::deadline) has passed: it sends
/// the WAIT if you have not answered in half the requester's time.
///
/// # Examples
///
/// ```
/// use tutti_midi1::U7;
/// use tutti_ump::Instant;
/// use tutti_universal_sysex::DeviceId;
/// use tutti_universal_sysex::dumps::file::Requested;
/// use tutti_universal_sysex::file_dump::Type;
///
/// // Device 2 asks device 1 for its MIDI file, with no name.
/// let request = [0x7E, 0x01, 0x07, 0x03, 0x02, b'M', b'I', b'D', b'I'];
/// let message = request.map(|byte| U7::new(byte).unwrap());
/// let own = DeviceId::new(1).unwrap();
/// let requested = Requested::new(own, &message[..], Instant::from_micros(0)).unwrap();
/// assert_eq!(requested.request().file_type, Type::MIDI);
///
/// let mut out = Vec::new();
/// requested.refuse(&mut out);
/// assert_eq!(out.len(), 2); // the CANCEL, and the end
/// ```
///
/// Specification: M1 pp.41 to 45.
#[derive(Clone, Debug)]
pub struct Requested {
    own: DeviceId,
    request: Request,
    /// When to send WAIT for you.
    auto_wait: Option<Instant>,
    cancelled: bool,
}

impl Requested {
    /// The request in `message`, if it is one for the device `own`, taken at `now`.
    #[must_use]
    pub fn new<'a>(
        own: DeviceId,
        message: impl Into<sysex7::Payload<'a>>,
        now: Instant,
    ) -> Option<Self> {
        let Arrived::Message(DumpMessage::File(Message::Request(request))) = classify(
            message.into(),
            Recipient::Device(own),
            PACKET_SUB_ID,
            dump_message,
        ) else {
            return None;
        };
        Some(Self {
            own,
            request,
            auto_wait: Some(now + AUTO_WAIT),
            cancelled: false,
        })
    }

    /// What is asked for, and by whom.
    #[must_use]
    pub fn request(&self) -> &Request {
        &self.request
    }

    /// Returns when to call [`on_timeout`](Self::on_timeout), if ever.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.auto_wait
    }

    /// Returns whether the requester, or you, have ended it.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }

    /// Sends the file asked for: adds its Header to `out` and returns the sender of the rest.
    /// `length` is in bytes, 0 if not known, and `name` may be empty, for what is loaded.
    /// Returns `None` if the requester has cancelled.
    pub fn send<S: Source<u8>>(
        self,
        name: Name,
        length: U28,
        source: S,
        now: Instant,
        out: &mut impl Extend<Action>,
    ) -> Option<Sender<S>> {
        if self.cancelled {
            return None;
        }
        let header = Header {
            source: self.own,
            file_type: self.request.file_type,
            length,
            name,
        };
        Some(Sender::new(self.peer(), header, source, now, out))
    }

    /// Tells the requester to wait: adds a WAIT to `out`.
    pub fn wait(&mut self, out: &mut impl Extend<Action>) {
        if !self.cancelled {
            self.auto_wait = None;
            let wait = handshake(self.peer(), HandshakeFlag::Wait, U7::MIN);
            out.extend([Action::Send(wait)]);
        }
    }

    /// Refuses, for a type or a name you do not have: adds a CANCEL to `out`.
    pub fn refuse(self, out: &mut impl Extend<Action>) {
        if !self.cancelled {
            let cancel = handshake(self.peer(), HandshakeFlag::Cancel, U7::MIN);
            out.extend([Action::Send(cancel), Action::Done(Err(Failure::Stopped))]);
        }
    }

    /// Takes a SysEx message from the requester: a CANCEL ends it.
    pub fn on_message<'a>(
        &mut self,
        message: impl Into<sysex7::Payload<'a>>,
        out: &mut impl Extend<Action>,
    ) {
        let arrived = classify(
            message.into(),
            Recipient::Device(self.own),
            PACKET_SUB_ID,
            dump_message,
        );
        if let Arrived::Message(DumpMessage::Handshake(handshake)) = arrived
            && handshake.flag == HandshakeFlag::Cancel
            && !self.cancelled
        {
            self.cancelled = true;
            self.auto_wait = None;
            out.extend([Action::Done(Err(Failure::Cancelled))]);
        }
    }

    /// Tells it that the time is `now`. Calling it early does nothing.
    pub fn on_timeout(&mut self, now: Instant, out: &mut impl Extend<Action>) {
        if self.auto_wait.is_some_and(|deadline| now >= deadline) {
            self.wait(out);
        }
    }

    fn peer(&self) -> Recipient {
        Recipient::Device(self.request.source)
    }
}

/// Where a receiver is in a file.
#[derive(Clone, Copy, Debug)]
struct Progress {
    peer: Recipient,
    header: Header,
    /// The number of the packet expected next.
    expected: U7,
    received: u64,
    errors: u8,
}

#[derive(Clone, Copy, Debug)]
enum Receiving {
    Idle,
    /// A Request is out to the device, which replies before the time, if one is set.
    Requested(Recipient, Option<Instant>),
    /// A header waits for the app; the time is when to send WAIT for it.
    Offered(Header, Option<Instant>),
    Packets(Progress, Instant),
    /// The sink is busy with the last packet.
    Storing(Progress),
}

/// The end that takes the file.
///
/// A header that arrives is [offered](Action::Offered) to you: [`accept`](Self::accept) it with
/// a sink, [`wait`](Self::wait) or [`refuse`](Self::refuse). Each packet is checked, put into
/// the sink and acknowledged, and EOF ends the file. After one file the receiver takes the next.
///
/// # Examples
///
/// See [the module's example](self#examples).
///
/// Specification: M1 pp.41 to 46.
#[derive(Clone, Debug)]
pub struct Receiver<K> {
    own: DeviceId,
    idle: Duration,
    sink: Option<K>,
    state: Receiving,
}

type Out = Action<Header>;

impl<K: Sink<u8>> Receiver<K> {
    /// A receiver for the device `own`. A file whose next packet does not come within `idle` has
    /// failed; the specification sets no time, so you choose it.
    #[must_use]
    pub fn new(own: DeviceId, idle: Duration) -> Self {
        Self {
            own,
            idle,
            sink: None,
            state: Receiving::Idle,
        }
    }

    /// Asks `peer` for a file: adds a Request to `out`. An empty name asks for what is loaded.
    /// Its header is then offered like any other. A transfer that was running is forgotten.
    pub fn request(
        &mut self,
        peer: Recipient,
        file_type: Type,
        name: Name,
        now: Instant,
        out: &mut impl Extend<Out>,
    ) {
        let request = Request {
            source: self.own,
            file_type,
            name,
        };
        self.state = Receiving::Requested(peer, Some(now + HEADER_REPLY));
        out.extend([Out::Send(encode(peer, Message::Request(request)))]);
    }

    /// Returns when to call [`on_timeout`](Self::on_timeout), if ever.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        match self.state {
            Receiving::Requested(_, deadline) | Receiving::Offered(_, deadline) => deadline,
            Receiving::Packets(_, deadline) => Some(deadline),
            Receiving::Idle | Receiving::Storing(_) => None,
        }
    }

    /// Returns whether no transfer is under way.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        matches!(self.state, Receiving::Idle)
    }

    /// The sink of the last file accepted.
    #[must_use]
    pub fn sink(&self) -> Option<&K> {
        self.sink.as_ref()
    }

    /// The sink of the last file accepted, to change: to write out what a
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

    /// Takes the offered file into `sink`: adds an ACK to `out`. Does nothing if no header is
    /// offered.
    pub fn accept(&mut self, sink: K, now: Instant, out: &mut impl Extend<Out>) {
        let Receiving::Offered(header, _) = self.state else {
            return;
        };
        let peer = Recipient::Device(header.source);
        self.sink = Some(sink);
        let progress = Progress {
            peer,
            header,
            expected: U7::MIN,
            received: 0,
            errors: 0,
        };
        self.state = Receiving::Packets(progress, now + self.idle);
        out.extend([Out::Send(handshake(peer, HandshakeFlag::Ack, U7::MIN))]);
    }

    /// Tells the sender to wait while you decide about the offered header, for example while you
    /// ask the user: adds a WAIT to `out`.
    pub fn wait(&mut self, out: &mut impl Extend<Out>) {
        if let Receiving::Offered(header, _) = self.state {
            self.state = Receiving::Offered(header, None);
            let peer = Recipient::Device(header.source);
            out.extend([Out::Send(handshake(peer, HandshakeFlag::Wait, U7::MIN))]);
        }
    }

    /// Stops the transfer, asked for, offered or running: adds a CANCEL to `out`.
    pub fn refuse(&mut self, out: &mut impl Extend<Out>) {
        let peer = match self.state {
            Receiving::Idle => return,
            Receiving::Requested(peer, _) => peer,
            Receiving::Offered(header, _) => Recipient::Device(header.source),
            Receiving::Packets(progress, _) | Receiving::Storing(progress) => progress.peer,
        };
        self.abort(peer, Failure::Stopped, out);
    }

    /// Tells the receiver that the sink has stored what it was [pending](Stored::Pending) with:
    /// adds the ACK to `out`.
    pub fn mark_stored(&mut self, now: Instant, out: &mut impl Extend<Out>) {
        if let Receiving::Storing(progress) = self.state {
            self.state = Receiving::Packets(progress, now + self.idle);
            let previous = U7::masked(progress.expected.get().wrapping_add(0x7F));
            out.extend([Out::Send(handshake(
                progress.peer,
                HandshakeFlag::Ack,
                previous,
            ))]);
        }
    }

    /// Takes a SysEx message from the other device.
    pub fn on_message<'a>(
        &mut self,
        message: impl Into<sysex7::Payload<'a>>,
        now: Instant,
        out: &mut impl Extend<Out>,
    ) {
        let arrived = classify(
            message.into(),
            Recipient::Device(self.own),
            PACKET_SUB_ID,
            dump_message,
        );
        match (arrived, self.state) {
            (
                Arrived::Message(DumpMessage::File(Message::Header(header))),
                Receiving::Idle | Receiving::Requested(..),
            ) => {
                self.state = Receiving::Offered(header, Some(now + AUTO_WAIT));
                out.extend([Out::Offered(header)]);
            }
            // The header again, before any data: the ACK was lost.
            (
                Arrived::Message(DumpMessage::File(Message::Header(header))),
                Receiving::Packets(progress, _),
            ) if progress.received == 0 && progress.header == header => {
                out.extend([Out::Send(handshake(
                    progress.peer,
                    HandshakeFlag::Ack,
                    U7::MIN,
                ))]);
            }
            (
                Arrived::Message(DumpMessage::File(Message::DataPacket(packet))),
                Receiving::Packets(progress, _) | Receiving::Storing(progress),
            ) => self.receive_packet(&packet, progress, now, out),
            (Arrived::BadPacket(_), Receiving::Packets(mut progress, _)) => {
                progress.errors += 1;
                if progress.errors == MAX_ERRORS {
                    self.abort(progress.peer, Failure::BadData, out);
                    return;
                }
                self.state = Receiving::Packets(progress, now + self.idle);
                out.extend([Out::Send(handshake(
                    progress.peer,
                    HandshakeFlag::Nak,
                    progress.expected,
                ))]);
            }
            (Arrived::Message(DumpMessage::Handshake(handshake)), state) => {
                self.on_handshake(handshake.flag, state, out);
            }
            _ => {}
        }
    }

    /// The handshakes a receiver takes; the numbers of these say nothing (M1 pp.44 and 45).
    fn on_handshake(&mut self, flag: HandshakeFlag, state: Receiving, out: &mut impl Extend<Out>) {
        match (flag, state) {
            (_, Receiving::Idle) => {}
            (HandshakeFlag::Cancel, _) => self.finish(Err(Failure::Cancelled), out),
            (HandshakeFlag::Wait, Receiving::Requested(peer, _)) => {
                self.state = Receiving::Requested(peer, None);
            }
            (HandshakeFlag::EndOfFile, Receiving::Packets(progress, _))
            | (HandshakeFlag::EndOfFile, Receiving::Storing(progress)) => {
                let length = u64::from(progress.header.length.get());
                let count = progress.received;
                let end = if length == 0 || count == length {
                    Ok(Transfer {
                        count,
                        missing: 0,
                        damaged: 0,
                    })
                } else {
                    Err(Failure::Length)
                };
                self.finish(end, out);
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
        if packet.number() != progress.expected {
            self.abort(progress.peer, Failure::WrongNumber, out);
            return;
        }
        let data = packet.data();
        let length = u64::from(progress.header.length.get());
        if length > 0 && progress.received + data.len() as u64 > length {
            self.abort(progress.peer, Failure::Length, out);
            return;
        }
        let answer = match &mut self.sink {
            Some(sink) => sink.store(progress.received, data),
            None => Stored::Full,
        };
        let number = packet.number();
        progress.received += data.len() as u64;
        progress.expected = next(number);
        progress.errors = 0;
        let flag = match answer {
            Stored::Ready => {
                self.state = Receiving::Packets(progress, now + self.idle);
                HandshakeFlag::Ack
            }
            Stored::Pending => {
                self.state = Receiving::Storing(progress);
                HandshakeFlag::Wait
            }
            Stored::Full => {
                self.abort(progress.peer, Failure::Full, out);
                return;
            }
        };
        out.extend([Out::Send(handshake(progress.peer, flag, number))]);
    }

    fn abort(&mut self, peer: Recipient, failure: Failure, out: &mut impl Extend<Out>) {
        out.extend([Out::Send(handshake(peer, HandshakeFlag::Cancel, U7::MIN))]);
        self.finish(Err(failure), out);
    }

    fn finish(&mut self, end: Result<Transfer, Failure>, out: &mut impl Extend<Out>) {
        self.state = Receiving::Idle;
        out.extend([Out::Done(end)]);
    }
}
