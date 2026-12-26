//! Sending MIDI Time Code: [`Generator`].

use tutti_midi1::U7;
use tutti_midi1::system::{Common, Message as System, MessageType};
use tutti_music::SmpteFrameRate;
use tutti_ump::{Group, Message as UmpMessage, Ump, sysex7};
use tutti_units::{Losses, Seconds};

use super::{Message, Rate, TimeCode, user_bits::UserBits};
use crate::sample_dump::{self, Handshake, HandshakeFlag};
use crate::universal::{NonRealTime, RealTime};
use crate::{Addressed, Recipient, Universal};

/// The Quarter Frames of a time code frame (RP-004 p.2).
const QUARTERS_PER_FRAME: f64 = 4.0;
/// The Quarter Frames of a set, which states one time and takes two frames.
const QUARTERS_PER_SET: i64 = 8;
/// The part of a frame by which a time is read as on a boundary, so that the rounding of a sum
/// of seconds does not move it past.
const FRAME_TOLERANCE: f64 = 1e-6;
/// The most SysEx7 packets of a message a generator sends: a User Bits message.
const MAX_PACKETS: usize = 3;
/// The kinds of message that wait, in the order they go.
const NAK_SLOT: usize = 0;
const FULL_MESSAGE_SLOT: usize = 1;
const USER_BITS_SLOT: usize = 2;

/// A message not yet all sent.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pending {
    packets: [Ump; MAX_PACKETS],
    len: u8,
    next: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sent {
    QuarterFrame { first: bool },
    Message { pending: Pending, kind: usize },
}

/// A packet to send, from [`Generator::poll`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Due {
    /// When it is due, in the sender's seconds.
    pub at: Seconds,
    /// The packet.
    pub packet: Ump,
    sent: Sent,
}

/// Sends where a song or tape is as MIDI Time Code, so that other devices keep step with it.
///
/// It takes how time moved, in seconds of the sender's own time, and gives the packets to send
/// with the second each is due at. It reads no clock and opens no port, and nothing it does
/// allocates. A sender that works in audio frames turns the seconds into frames, and one that
/// works on a wall clock into instants.
///
/// The time code at second 0 is the `origin`, which gives the frame rate too. Past 24 hours the
/// time code wraps to `00:00:00:00`, and before it nothing is sent.
///
/// # What is sent
///
/// - [`play`](Self::play): Quarter Frames, each on its quarter of a frame, and eight to a set
///   that begins on a frame boundary. A set states the time of its first boundary. Play after a
///   stop or a jump sends a Full Message first, unless the receivers were last left there.
/// - [`stop`](Self::stop): the Quarter Frames end at once, part way through a set if need be, and
///   a NAK says "time has stopped".
/// - [`locate`](Self::locate): a Full Message of the new position, for a seek, a wind or a
///   shuttle.
///
/// A message is addressed to `7F`, all devices. The NAK is the Universal Non-Real Time handshake
/// `F0 7E 7F 7E 00 F7`; RP-004 asks for "a NAK" and gives no bytes, so this is this crate's
/// reading. A device in the middle of a Sample Dump could read it as a request to send packet 0
/// again.
///
/// Call [`poll`](Self::poll) until it returns `None` after each of those.
///
/// Specification: RP-004, sections "Quarter Frame Messages" and "Full Message".
///
/// # Examples
///
/// One set at 25 frames a second takes two frames, 80 ms:
///
/// ```
/// use tutti_ump::Group;
/// use tutti_units::Seconds;
/// use tutti_universal_sysex::mtc::{Generator, Labels, Rate, TimeCode};
///
/// let labels = Labels { hours: 1, minutes: 0, seconds: 0, frames: 0 };
/// let origin = TimeCode::new(Rate::Fps25, labels).unwrap();
/// let mut generator = Generator::new(Group::MIN, origin);
/// generator.play(Seconds::new(0.0), Seconds::new(0.07));
/// // Two packets of a Full Message and eight Quarter Frames.
/// assert_eq!(std::iter::from_fn(|| generator.poll()).count(), 10);
/// ```
#[derive(Debug)]
pub struct Generator {
    group: Group,
    rate: Rate,
    /// The frames from `00:00:00:00` to the time code at second 0.
    origin: f64,
    playing: bool,
    reverse: bool,
    /// The time, in frames, that the last `play` ran to.
    play_end: f64,
    /// The next Quarter Frame, counted from `00:00:00:00`.
    next: Option<i64>,
    /// The second of the last call, when waiting messages are due.
    last_time: Seconds,
    /// The frame the receivers were last told of, or left at.
    announced_frame: Option<i64>,
    /// A message part way sent: nothing may come between its packets.
    partly_sent: Option<(Pending, usize)>,
    queued: [Option<Pending>; 3],
    /// A Quarter Frame went since the last NAK.
    sending_quarters: bool,
    /// A message was refused: nothing more goes until the next call that moves time.
    blocked: bool,
    losses: Losses,
}

impl Generator {
    /// Creates a generator on `group` whose time code at second 0 is `origin`, at the rate of
    /// `origin`.
    ///
    /// See [`Generator`] for an example.
    #[must_use]
    pub fn new(group: Group, origin: TimeCode) -> Self {
        Self {
            group,
            rate: origin.rate(),
            origin: origin.frame_count() as f64,
            playing: false,
            reverse: false,
            play_end: 0.0,
            next: None,
            last_time: Seconds::new(0.0),
            announced_frame: None,
            partly_sent: None,
            queued: [None; 3],
            sending_quarters: false,
            blocked: false,
            losses: Losses::default(),
        }
    }

    /// Says that time ran from `from` to `to`, in the sender's seconds; backwards is reverse.
    ///
    /// Every Quarter Frame due from `from` to `to`, both ends counted, follows from
    /// [`poll`](Self::poll). Give the spans in order: one that was due between two spans goes with
    /// the second. A `from` more than a time code frame from where the last span ended is a jump,
    /// and sends a Full Message; tell of a smaller jump with [`jump`](Self::jump).
    ///
    /// See [`Generator`] for an example.
    pub fn play(&mut self, from: Seconds, to: Seconds) {
        let (start, end) = (self.frames_at(from), self.frames_at(to));
        let reverse = end < start;
        if !self.playing && self.queued[NAK_SLOT].take().is_some() {
            // The receivers were not told of the stop: to them time still runs.
            self.sending_quarters = true;
        }
        let jumped = self.playing && (start - self.play_end).abs() > 1.0 + FRAME_TOLERANCE;
        if jumped || (!self.playing && whole_frame_at(start) != self.announced_frame) {
            self.queue_full_message(start);
            self.next = None;
        } else if !self.playing || reverse != self.reverse || self.blocked {
            self.next = None;
        }
        if self.next.is_none() {
            self.next = Some(if reverse {
                last_set_start(start)
            } else {
                first_set_start(start)
            });
        }
        self.playing = true;
        self.blocked = false;
        self.reverse = reverse;
        self.play_end = end;
        self.last_time = from;
    }

    /// Says that a running position jumped to `to`: a seek or a loop made while time runs.
    ///
    /// A Full Message goes and the Quarter Frames begin again. Call it before the
    /// [`play`](Self::play) that runs on from there. A generator that is not playing does nothing,
    /// since `play` then says where it is.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_units::Seconds;
    /// use tutti_universal_sysex::mtc::{Generator, Rate, TimeCode};
    ///
    /// let mut generator = Generator::new(Group::MIN, TimeCode::from_frame_count(0, Rate::Fps30));
    /// generator.play(Seconds::new(0.0), Seconds::new(1.0));
    /// while generator.poll().is_some() {}
    /// generator.jump(Seconds::new(1.001));
    /// assert_eq!(generator.poll().map(|due| due.at), Some(Seconds::new(1.001)));
    /// ```
    pub fn jump(&mut self, to: Seconds) {
        if !self.playing {
            return;
        }
        let time = self.frames_at(to);
        self.last_time = to;
        self.blocked = false;
        self.queue_full_message(time);
        self.next = None;
        self.play_end = time;
    }

    /// Says that time stopped at `at`.
    ///
    /// A NAK follows if Quarter Frames went out. A generator that was not playing does nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_units::Seconds;
    /// use tutti_universal_sysex::mtc::{Generator, Rate, TimeCode};
    ///
    /// let mut generator = Generator::new(Group::MIN, TimeCode::from_frame_count(0, Rate::Fps30));
    /// generator.play(Seconds::new(0.0), Seconds::new(0.1));
    /// while generator.poll().is_some() {}
    /// generator.stop(Seconds::new(0.1));
    /// assert!(generator.poll().is_some()); // the NAK
    /// assert!(generator.poll().is_none());
    /// ```
    pub fn stop(&mut self, at: Seconds) {
        self.last_time = at;
        self.blocked = false;
        if self.playing {
            self.announced_frame = whole_frame_at(self.frames_at(at));
        }
        self.stop_quarter_frames();
    }

    /// Says that the position is now `at` and time is not running there: a seek, or the end of a
    /// wind or shuttle.
    ///
    /// It stops the Quarter Frames as [`stop`](Self::stop) does and sends a Full Message. Call it
    /// before [`play`](Self::play) for a seek made while playing that is smaller than a time code
    /// frame.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_units::Seconds;
    /// use tutti_universal_sysex::mtc::{Generator, Rate, TimeCode};
    ///
    /// let mut generator = Generator::new(Group::MIN, TimeCode::from_frame_count(0, Rate::Fps30));
    /// generator.locate(Seconds::new(60.0));
    /// // A Full Message is two packets, and no Quarter Frame follows.
    /// assert_eq!(std::iter::from_fn(|| generator.poll()).count(), 2);
    /// ```
    pub fn locate(&mut self, at: Seconds) {
        self.last_time = at;
        self.blocked = false;
        self.stop_quarter_frames();
        self.queue_full_message(self.frames_at(at));
    }

    /// Sends `bits` in a User Bits message. A later one replaces one not yet sent.
    ///
    /// Specification: RP-004, section "User Bits".
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_universal_sysex::mtc::user_bits::UserBits;
    /// use tutti_universal_sysex::mtc::{Generator, Rate, TimeCode};
    ///
    /// let mut generator = Generator::new(Group::MIN, TimeCode::from_frame_count(0, Rate::Fps30));
    /// generator.set_user_bits(UserBits::from_bytes(*b"REEL"));
    /// assert_eq!(std::iter::from_fn(|| generator.poll()).count(), 3);
    /// ```
    pub fn set_user_bits(&mut self, bits: UserBits) {
        let message = Universal::RealTime(RealTime::MidiTimeCode(Message::UserBits(bits)));
        self.queued[USER_BITS_SLOT] = self.to_pending(message);
    }

    /// Stops, for a sender that has no position for now.
    ///
    /// The NAK goes out as after [`stop`](Self::stop), and the next [`play`](Self::play) says
    /// anew where it is.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_universal_sysex::mtc::{Generator, Rate, TimeCode};
    ///
    /// let mut generator = Generator::new(Group::MIN, TimeCode::from_frame_count(0, Rate::Fps30));
    /// generator.halt();
    /// assert!(generator.poll().is_none()); // the receivers were told nothing
    /// ```
    pub fn halt(&mut self) {
        self.blocked = false;
        self.stop_quarter_frames();
        self.announced_frame = None;
        self.queued[FULL_MESSAGE_SLOT] = None;
        self.queued[USER_BITS_SLOT] = None;
    }

    /// Returns the next packet due in what was last said, or `None`.
    ///
    /// See [`Generator`] for an example.
    #[must_use = "a packet not sent is lost"]
    pub fn poll(&mut self) -> Option<Due> {
        if self.blocked {
            return None;
        }
        let queued = self.partly_sent.take().or_else(|| {
            [NAK_SLOT, FULL_MESSAGE_SLOT, USER_BITS_SLOT]
                .into_iter()
                .find_map(|kind| Some((self.queued[kind].take()?, kind)))
        });
        if let Some((pending, kind)) = queued {
            let packet = pending.packets[usize::from(pending.next)];
            let rest = Pending {
                next: pending.next + 1,
                ..pending
            };
            self.partly_sent = (rest.next < rest.len).then_some((rest, kind));
            return Some(Due {
                at: self.last_time,
                packet,
                sent: Sent::Message { pending, kind },
            });
        }
        let quarter = self.next.filter(|_| self.playing)?;
        let time = quarter as f64 / QUARTERS_PER_FRAME;
        let due = if self.reverse {
            quarter >= 0 && time >= self.play_end - FRAME_TOLERANCE
        } else {
            time <= self.play_end + FRAME_TOLERANCE
        };
        if !due {
            return None;
        }
        let piece = quarter.rem_euclid(QUARTERS_PER_SET);
        // `quarter` is 0 or more, and its set's first frame is too.
        let stated = ((quarter - piece) / 4).unsigned_abs();
        let cycle = TimeCode::from_frame_count(stated, self.rate).quarter_frames();
        let frame = cycle.frame(MessageType::masked(u8::try_from(piece).unwrap_or_default()));
        let message = System::Common(Common::QuarterFrame(frame));
        self.next = Some(quarter + if self.reverse { -1 } else { 1 });
        let first = !core::mem::replace(&mut self.sending_quarters, true);
        Some(Due {
            at: self.seconds_at(time),
            packet: Ump::from(UmpMessage::System(self.group, message)),
            sent: Sent::QuarterFrame { first },
        })
    }

    /// Returns when [`poll`](Self::poll) next has something to send if time goes on as it is, or
    /// `None` when nothing is to come.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_units::Seconds;
    /// use tutti_universal_sysex::mtc::{Generator, Rate, TimeCode};
    ///
    /// let mut generator = Generator::new(Group::MIN, TimeCode::from_frame_count(0, Rate::Fps25));
    /// assert_eq!(generator.deadline(), None);
    /// generator.play(Seconds::new(0.0), Seconds::new(0.005));
    /// while generator.poll().is_some() {}
    /// assert_eq!(generator.deadline(), Some(Seconds::new(0.01)));
    /// ```
    #[must_use]
    pub fn deadline(&self) -> Option<Seconds> {
        if self.blocked {
            return None;
        }
        if self.partly_sent.is_some() || self.queued.iter().any(Option::is_some) {
            return Some(self.last_time);
        }
        let quarter = self.next.filter(|&quarter| self.playing && quarter >= 0)?;
        Some(self.seconds_at(quarter as f64 / QUARTERS_PER_FRAME))
    }

    /// Takes back a packet that could not be sent.
    ///
    /// A message is kept and sent again after the next call that moves time, and until then
    /// [`poll`](Self::poll) gives nothing. A Quarter Frame is not sent again. Both are counted.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_units::Seconds;
    /// use tutti_universal_sysex::mtc::{Generator, Rate, TimeCode};
    ///
    /// let mut generator = Generator::new(Group::MIN, TimeCode::from_frame_count(0, Rate::Fps30));
    /// generator.locate(Seconds::new(1.0));
    /// let due = generator.poll().unwrap();
    /// generator.put_back(due);
    /// assert!(generator.poll().is_none());
    /// assert_eq!(generator.losses().refused, 1);
    /// generator.stop(Seconds::new(1.0));
    /// assert_eq!(generator.poll().map(|again| again.packet), Some(due.packet));
    /// ```
    pub fn put_back(&mut self, due: Due) {
        self.losses += Losses::refused(1);
        match due.sent {
            Sent::QuarterFrame { first } => {
                if first {
                    self.sending_quarters = false;
                }
            }
            Sent::Message { pending, kind } => {
                if pending.next > 0 {
                    self.partly_sent = Some((pending, kind));
                } else {
                    self.partly_sent = None;
                    // A newer message of the kind takes its place.
                    self.queued[kind].get_or_insert(pending);
                }
                self.blocked = true;
            }
        }
    }

    /// Returns what ends what the receivers were announced_frame, and changes nothing.
    ///
    /// That is the rest of a message part way sent, and the NAK while they were told that time
    /// runs. It is for a receiver that goes away, or a sender that does.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_units::Seconds;
    /// use tutti_universal_sysex::mtc::{Generator, Rate, TimeCode};
    ///
    /// let mut generator = Generator::new(Group::MIN, TimeCode::from_frame_count(0, Rate::Fps30));
    /// generator.play(Seconds::new(0.0), Seconds::new(1.0));
    /// while generator.poll().is_some() {}
    /// assert_eq!(generator.final_packets().count(), 1);
    /// ```
    pub fn final_packets(&self) -> impl Iterator<Item = Ump> + use<> {
        let mut out = [None; MAX_PACKETS + 1];
        let mut len = 0;
        if let Some((pending, _)) = self.partly_sent {
            for &packet in &pending.packets[usize::from(pending.next)..usize::from(pending.len)] {
                out[len] = Some(packet);
                len += 1;
            }
        }
        if self.sending_quarters || self.queued[NAK_SLOT].is_some() {
            out[len] = self.nak_message().map(|nak| nak.packets[0]);
        }
        out.into_iter().flatten()
    }

    /// Returns whether nothing is to be sent until time moves.
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_ump::Group;
    /// use tutti_universal_sysex::mtc::{Generator, Rate, TimeCode};
    ///
    /// let generator = Generator::new(Group::MIN, TimeCode::from_frame_count(0, Rate::Fps30));
    /// assert!(generator.is_idle());
    /// ```
    #[must_use]
    pub fn is_idle(&self) -> bool {
        !self.playing
            && !self.sending_quarters
            && self.partly_sent.is_none()
            && self.queued.iter().all(Option::is_none)
    }

    /// Returns the packets [`put_back`](Self::put_back) was given, as refused events.
    ///
    /// See [`put_back`](Self::put_back) for an example.
    #[must_use]
    pub fn losses(&self) -> Losses {
        self.losses
    }

    fn frames_at(&self, seconds: Seconds) -> f64 {
        self.origin + seconds.get() * frames_per_second(self.rate)
    }

    fn seconds_at(&self, frames: f64) -> Seconds {
        Seconds::new((frames - self.origin) / frames_per_second(self.rate))
    }

    fn stop_quarter_frames(&mut self) {
        self.playing = false;
        self.next = None;
        if core::mem::take(&mut self.sending_quarters) {
            self.queued[NAK_SLOT] = self.nak_message();
        }
    }

    /// Makes the Full Message of `time` the one to send; none before `00:00:00:00`.
    fn queue_full_message(&mut self, time: f64) {
        self.announced_frame = whole_frame_at(time);
        self.queued[FULL_MESSAGE_SLOT] = self.announced_frame.and_then(|frame| {
            let time = TimeCode::from_frame_count(frame.unsigned_abs(), self.rate);
            let message = Message::FullMessage(time);
            self.to_pending(Universal::RealTime(RealTime::MidiTimeCode(message)))
        });
    }

    fn nak_message(&self) -> Option<Pending> {
        let handshake = Handshake {
            flag: HandshakeFlag::Nak,
            packet: U7::MIN,
        };
        let message = sample_dump::Message::Handshake(handshake);
        self.to_pending(Universal::NonRealTime(NonRealTime::SampleDump(message)))
    }

    /// The packets of `message` to all devices.
    fn to_pending(&self, message: Universal) -> Option<Pending> {
        let message = Addressed {
            device_id: Recipient::AllCall,
            message,
        };
        let payload = message.payload();
        let read = sysex7::Payload::from(payload.as_slice());
        let mut packets = sysex7::Packets::from_payload(self.group, read);
        let first = packets.next()?;
        let mut pending = Pending {
            packets: [first; MAX_PACKETS],
            len: 1,
            next: 0,
        };
        for (place, packet) in pending.packets.iter_mut().skip(1).zip(packets) {
            *place = packet;
            pending.len += 1;
        }
        Some(pending)
    }
}

/// The time code frames of a second.
fn frames_per_second(rate: Rate) -> f64 {
    let (frames, seconds) = SmpteFrameRate::from(rate).ratio();
    frames as f64 / seconds as f64
}

/// The frame `time` is in, or `None` before `00:00:00:00`.
fn whole_frame_at(time: f64) -> Option<i64> {
    let time = time + FRAME_TOLERANCE;
    // The cast truncates, which is the floor of a number of 0 or more.
    (time >= 0.0).then_some(time as i64)
}

/// The first Quarter Frame at or after `time` that begins a set going forward.
fn first_set_start(time: f64) -> i64 {
    let quarters = (time - FRAME_TOLERANCE).max(0.0) * QUARTERS_PER_FRAME;
    let whole = quarters as i64;
    let first = whole + i64::from((whole as f64) < quarters);
    (first + QUARTERS_PER_SET - 1) / QUARTERS_PER_SET * QUARTERS_PER_SET
}

/// The last Quarter Frame at or before `time` that begins a set in reverse, piece 7; below zero
/// when there is none.
fn last_set_start(time: f64) -> i64 {
    let quarters = (time + FRAME_TOLERANCE) * QUARTERS_PER_FRAME;
    if quarters < (QUARTERS_PER_SET - 1) as f64 {
        return -1;
    }
    (quarters as i64 - (QUARTERS_PER_SET - 1)) / QUARTERS_PER_SET * QUARTERS_PER_SET
        + QUARTERS_PER_SET
        - 1
}
