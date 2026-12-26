//! The two ends against one another over a link that loses, repeats, delays (and so reorders)
//! and damages messages, by a fixed seed.

use std::collections::BTreeMap;

use tutti_midi1::{U7, data_types::U28};

use tutti_universal_sysex::dumps::{file, sample};
use tutti_universal_sysex::file_dump::{Header as FileHeader, Name, Type};
use tutti_universal_sysex::sample_dump::Header as SampleHeader;

use super::file::{Bytes, bytes, header as file_header};
use super::sample::{Words, header as sample_header, word, words};
use super::*;

/// How often, in a hundred, each thing happens to a message.
#[derive(Clone, Copy)]
struct Faults {
    lost: u64,
    repeated: u64,
    damaged: u64,
    /// The longest delay, in milliseconds.
    delay: u64,
}

const CLEAN: Faults = Faults {
    lost: 0,
    repeated: 0,
    damaged: 0,
    delay: 3,
};

/// xorshift64.
struct XorShift(u64);

impl XorShift {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }
}

type FirstEnd = Option<Result<Transfer, Failure>>;

/// One end of a transfer, its actions turned into messages and its first end.
trait Endpoint {
    fn message(&mut self, bytes: &[U7], now: Instant, out: &mut Vec<Vec<u8>>);
    fn timeout(&mut self, now: Instant, out: &mut Vec<Vec<u8>>);
    fn deadline(&self) -> Option<Instant>;
    fn end(&self) -> FirstEnd;
}

struct Link {
    random: XorShift,
    faults: Faults,
    /// What is on the way, by the time it arrives and the order it left in; the flag is true
    /// for the sending end.
    queue: BTreeMap<(u64, u64), (bool, Vec<u8>)>,
    left: u64,
    naks: u32,
}

impl Link {
    fn new(seed: u64, faults: Faults) -> Self {
        Self {
            random: XorShift(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            faults,
            queue: BTreeMap::new(),
            left: 0,
            naks: 0,
        }
    }

    fn post(&mut self, now: u64, to_sender: bool, message: Vec<u8>) {
        self.naks += u32::from(message.len() == 4 && message[2] == NAK);
        if self.random.below(100) < self.faults.lost {
            return;
        }
        let copies = 1 + u64::from(self.random.below(100) < self.faults.repeated);
        for _ in 0..copies {
            let mut message = message.clone();
            // Only a data packet has a checksum, so only one is damaged.
            if message.len() > 40 && self.random.below(100) < self.faults.damaged {
                let index = 8 + self.random.below(message.len() as u64 - 9) as usize;
                message[index] ^= 1;
            }
            let arrives = now + 1 + self.random.below(self.faults.delay);
            self.left += 1;
            self.queue
                .insert((arrives, self.left), (to_sender, message));
        }
    }

    /// Runs until nothing is on the way and neither end has a deadline.
    fn carry(
        &mut self,
        sender: &mut impl Endpoint,
        receiver: &mut impl Endpoint,
        first: Vec<Vec<u8>>,
    ) {
        let mut out = Vec::new();
        for message in first {
            self.post(0, false, message);
        }
        for _ in 0..100_000 {
            let arrival = self.queue.keys().next().map(|&(at, _)| at);
            let micros = |instant: Instant| {
                (0..)
                    .find(|&millis| super::millis(millis) >= instant)
                    .unwrap()
            };
            let deadlines = [sender.deadline(), receiver.deadline()];
            let timeout = deadlines.into_iter().flatten().min().map(micros);
            match (arrival, timeout) {
                (None, None) => return,
                (Some(arrival), timeout) if timeout.is_none_or(|timeout| arrival <= timeout) => {
                    let (_, (to_sender, message)) = self.queue.pop_first().unwrap();
                    let now = super::millis(arrival);
                    if to_sender {
                        sender.message(&data_bytes(&message), now, &mut out);
                    } else {
                        receiver.message(&data_bytes(&message), now, &mut out);
                    }
                    for message in out.drain(..) {
                        self.post(arrival, !to_sender, message);
                    }
                }
                (_, Some(timeout)) => {
                    let now = super::millis(timeout);
                    sender.timeout(now, &mut out);
                    for message in out.drain(..) {
                        self.post(timeout, false, message);
                    }
                    receiver.timeout(now, &mut out);
                    for message in out.drain(..) {
                        self.post(timeout, true, message);
                    }
                }
                (Some(_), None) => unreachable!("taken by the second arm"),
            }
        }
        panic!("the transfer never ended");
    }
}

struct Recorder<E, K> {
    engine: E,
    end: FirstEnd,
    /// What the sink of the transfer that ended was given.
    got: Option<K>,
}

impl<E, K> Recorder<E, K> {
    fn new(engine: E) -> Self {
        Self {
            engine,
            end: None,
            got: None,
        }
    }
}

/// Puts the messages into `out`, keeps the first end, and returns whether a header was offered.
fn drain<H>(actions: Vec<Action<H>>, ends: &mut FirstEnd, out: &mut Vec<Vec<u8>>) -> bool {
    let mut offered = false;
    for action in actions {
        match action {
            Action::Send(message) => out.push(message_bytes(&message)),
            Action::Offered(_) => offered = true,
            Action::Done(end) => *ends = ends.or(Some(end)),
        }
    }
    offered
}

macro_rules! sending_recorder {
    ($sender:ty) => {
        impl Endpoint for Recorder<$sender, ()> {
            fn message(&mut self, bytes: &[U7], now: Instant, out: &mut Vec<Vec<u8>>) {
                let mut actions = Vec::new();
                self.engine.on_message(bytes, now, &mut actions);
                drain(actions, &mut self.end, out);
            }

            fn timeout(&mut self, now: Instant, out: &mut Vec<Vec<u8>>) {
                let mut actions = Vec::new();
                self.engine.on_timeout(now, &mut actions);
                drain(actions, &mut self.end, out);
            }

            fn deadline(&self) -> Option<Instant> {
                self.engine.deadline()
            }

            fn end(&self) -> FirstEnd {
                self.end
            }
        }
    };
}

sending_recorder!(sample::Sender<Words>);
sending_recorder!(file::Sender<Bytes>);

/// The receiving ends take the first header offered, and refuse one after their end.
macro_rules! receiving_recorder {
    ($receiver:ty, $header:ty, $item:ty) => {
        impl Recorder<$receiver, Room<$item>> {
            fn act(&mut self, actions: Vec<Action<$header>>, now: Instant, out: &mut Vec<Vec<u8>>) {
                let ended = self.end.is_some();
                let offered = drain(actions, &mut self.end, out);
                if !ended && self.end.is_some() {
                    self.got = self.engine.sink().cloned();
                }
                if offered {
                    let mut actions = Vec::new();
                    if self.end.is_some() {
                        self.engine.refuse(&mut actions);
                    } else {
                        self.engine.accept(Room::new(), now, &mut actions);
                    }
                    self.act(actions, now, out);
                }
            }
        }

        impl Endpoint for Recorder<$receiver, Room<$item>> {
            fn message(&mut self, bytes: &[U7], now: Instant, out: &mut Vec<Vec<u8>>) {
                let mut actions = Vec::new();
                self.engine.on_message(bytes, now, &mut actions);
                self.act(actions, now, out);
            }

            fn timeout(&mut self, now: Instant, out: &mut Vec<Vec<u8>>) {
                let mut actions = Vec::new();
                self.engine.on_timeout(now, &mut actions);
                self.act(actions, now, out);
            }

            fn deadline(&self) -> Option<Instant> {
                self.engine.deadline()
            }

            fn end(&self) -> FirstEnd {
                self.end
            }
        }
    };
}

receiving_recorder!(sample::Receiver<Room<U28>>, SampleHeader, U28);
receiving_recorder!(file::Receiver<Room<u8>>, FileHeader, u8);

const WORDS: u32 = 40 * 40;
const BYTES: u32 = 112 * 30;

type SampleRun = (FirstEnd, FirstEnd, Option<Room<U28>>, u32);

fn sample_over(seed: u64, faults: Faults) -> SampleRun {
    let mut actions = Vec::new();
    let header = sample_header(1, 16, WORDS);
    let sender = sample::Sender::new(recipient(0), header, words(WORDS), millis(0), &mut actions);
    let mut sender = Recorder::<_, ()>::new(sender);
    let mut first = Vec::new();
    drain(actions, &mut sender.end, &mut first);
    let mut receiver = Recorder::<_, Room<U28>>::new(sample::Receiver::new(recipient(0), IDLE));
    let mut link = Link::new(seed, faults);
    link.carry(&mut sender, &mut receiver, first);
    assert!(receiver.engine.is_idle());
    assert!(sender.engine.is_finished());
    (sender.end(), receiver.end(), receiver.got, link.naks)
}

fn file_over(
    seed: u64,
    faults: Faults,
    header_length: u32,
) -> (FirstEnd, FirstEnd, Option<Room<u8>>, u32) {
    let mut actions = Vec::new();
    let header = FileHeader {
        file_type: Type::BINARY,
        name: Name::default(),
        ..file_header(header_length)
    };
    let header = FileHeader {
        source: device(2),
        ..header
    };
    let sender = file::Sender::new(recipient(1), header, bytes(BYTES), millis(0), &mut actions);
    let mut sender = Recorder::<_, ()>::new(sender);
    let mut first = Vec::new();
    drain(actions, &mut sender.end, &mut first);
    let mut receiver = Recorder::<_, Room<u8>>::new(file::Receiver::new(device(1), IDLE));
    let mut link = Link::new(seed, faults);
    link.carry(&mut sender, &mut receiver, first);
    assert!(receiver.engine.is_idle());
    assert!(sender.engine.is_finished());
    (sender.end(), receiver.end(), receiver.got, link.naks)
}

#[test]
fn over_a_clean_link_both_ends_end_with_all_of_it() {
    for seed in 0..20 {
        let (sent, received, room, _) = sample_over(seed, CLEAN);
        assert_eq!(
            (sent, received),
            (completed(WORDS.into()), completed(WORDS.into()))
        );
        let whole = room.unwrap().whole().unwrap();
        assert_eq!(whole, words(WORDS).collect::<Vec<_>>());
        for header_length in [BYTES, 0] {
            let (sent, received, room, _) = file_over(seed, CLEAN, header_length);
            assert_eq!(
                (sent, received),
                (completed(BYTES.into()), completed(BYTES.into()))
            );
            assert_eq!(room.unwrap().whole(), Some(bytes(BYTES).collect()));
        }
    }
}

/// Each kind of fault alone, a little and often, and all together.
fn faulty() -> impl Iterator<Item = (u64, Faults)> {
    let one = |lost, repeated, damaged, delay| Faults {
        lost,
        repeated,
        damaged,
        delay,
    };
    let kinds = [
        one(2, 0, 0, 3),
        one(0, 10, 0, 3),
        one(0, 0, 10, 3),
        one(0, 0, 0, 60),
        one(1, 1, 1, 25),
        one(10, 10, 10, 60),
    ];
    kinds
        .into_iter()
        .flat_map(|faults| (0..60).map(move |seed| (seed, faults)))
}

#[test]
fn over_a_faulty_link_a_sample_is_never_wrong_without_saying_so() {
    let (mut whole, mut holed, mut failed, mut naks) = (0, 0, 0, 0);
    for (seed, faults) in faulty() {
        let (_, received, room, nak) = sample_over(seed, faults);
        naks += nak;
        match received {
            Some(Ok(transfer)) => {
                let data = room.unwrap().data;
                // What arrived is in its place, and no more of it is wrong than is header_length.
                let wrong = (0..)
                    .zip(&data)
                    .filter(|&(position, got)| got.is_some_and(|got| got != word(position)))
                    .count();
                assert!(wrong as u64 <= transfer.damaged, "seed {seed}");
                let arrived = data.iter().flatten().count() as u64;
                assert_eq!(arrived, transfer.count, "seed {seed}");
                assert_eq!(transfer.count + transfer.missing, u64::from(WORDS));
                if transfer.is_complete() {
                    whole += 1;
                } else {
                    holed += 1;
                }
            }
            Some(Err(_)) => failed += 1,
            // The header never came.
            None => {}
        }
    }
    assert!(whole > 50 && holed > 20 && failed > 0 && naks > 50);
}

#[test]
fn over_a_faulty_link_a_file_is_whole_or_fails() {
    let (mut whole, mut failed, mut naks) = (0, 0, 0);
    for (seed, faults) in faulty() {
        for header_length in [BYTES, 0] {
            let (_, received, room, nak) = file_over(seed, faults, header_length);
            naks += nak;
            match received {
                Some(Ok(transfer)) => {
                    let got = room.unwrap().whole().unwrap();
                    assert_eq!(got.len() as u64, transfer.count);
                    // With no length in the header a lost last packet cannot be seen: what
                    // arrived is then the start of the file.
                    let expected = if header_length == 0 {
                        got.len() as u32
                    } else {
                        BYTES
                    };
                    assert_eq!(got, bytes(expected).collect::<Vec<_>>(), "seed {seed}");
                    whole += 1;
                }
                Some(Err(_)) => failed += 1,
                None => {}
            }
        }
    }
    assert!(whole > 50 && failed > 50 && naks > 50);
}
