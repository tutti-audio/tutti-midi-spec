//! The Sample Dump and File Dump handshakes: the clauses of M1 pp.35 to 39 and 41 to 46, and
//! the two ends of each against one another over a link that loses, repeats and delays.

/// A test wraps what must not allocate in `assert_no_alloc`, which aborts on an allocation.
#[global_allocator]
static ALLOC: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

mod file;
mod link;
mod sample;

use std::time::Duration;

use tutti_midi1::U7;
use tutti_ump::Instant;
use tutti_universal_sysex::dumps::{Action, Failure, MAX_PAYLOAD, Sink, Stored, Transfer};
use tutti_universal_sysex::universal::Payload;
use tutti_universal_sysex::{DeviceId, Recipient};

pub(crate) const ACK: u8 = 0x7F;
pub(crate) const NAK: u8 = 0x7E;
pub(crate) const CANCEL: u8 = 0x7D;
pub(crate) const WAIT: u8 = 0x7C;
pub(crate) const EOF: u8 = 0x7B;

pub(crate) const IDLE: Duration = Duration::from_secs(5);

pub(crate) fn millis(millis: u64) -> Instant {
    Instant::from_micros(millis * 1000)
}

pub(crate) fn device(id: u8) -> DeviceId {
    DeviceId::new(id).unwrap()
}

pub(crate) fn recipient(id: u8) -> Recipient {
    Recipient::Device(device(id))
}

pub(crate) fn data_bytes(bytes: &[u8]) -> Vec<U7> {
    bytes.iter().map(|&byte| U7::new(byte).unwrap()).collect()
}

/// A handshake message for the device `to`.
pub(crate) fn handshake(to: u8, flag: u8, packet: u8) -> Vec<U7> {
    data_bytes(&[0x7E, to, flag, packet])
}

pub(crate) fn message_bytes(message: &Payload<MAX_PAYLOAD>) -> Vec<u8> {
    message.as_slice().iter().map(|byte| byte.get()).collect()
}

/// The messages among `actions`.
pub(crate) fn sent<H>(actions: &[Action<H>]) -> Vec<Vec<u8>> {
    actions
        .iter()
        .filter_map(|action| match action {
            Action::Send(message) => Some(message_bytes(message)),
            _ => None,
        })
        .collect()
}

/// How the transfer ended, if it did.
pub(crate) fn end<H>(actions: &[Action<H>]) -> Option<Result<Transfer, Failure>> {
    actions.iter().find_map(|action| match action {
        Action::Done(end) => Some(*end),
        _ => None,
    })
}

/// Takes the actions out, leaving none.
pub(crate) fn take<H>(actions: &mut Vec<Action<H>>) -> Vec<Action<H>> {
    std::mem::take(actions)
}

pub(crate) fn completed(count: u64) -> Option<Result<Transfer, Failure>> {
    Some(Ok(Transfer {
        count,
        missing: 0,
        damaged: 0,
    }))
}

pub(crate) fn failed(failure: Failure) -> Option<Result<Transfer, Failure>> {
    Some(Err(failure))
}

/// A sink that keeps what it is given at its position, and answers as told.
#[derive(Clone, Debug)]
pub(crate) struct Room<T> {
    pub(crate) data: Vec<Option<T>>,
    pub(crate) answer: Stored,
    /// How many times it was given data.
    pub(crate) calls: u32,
}

impl<T: Copy> Room<T> {
    pub(crate) fn new() -> Self {
        Self {
            data: Vec::new(),
            answer: Stored::Ready,
            calls: 0,
        }
    }

    pub(crate) fn answering(answer: Stored) -> Self {
        Self {
            data: Vec::new(),
            answer,
            calls: 0,
        }
    }

    /// What arrived, if nothing is missing.
    pub(crate) fn whole(&self) -> Option<Vec<T>> {
        self.data.iter().copied().collect()
    }
}

impl<T: Copy> Sink<T> for Room<T> {
    fn store(&mut self, position: u64, data: &[T]) -> Stored {
        self.calls += 1;
        if self.answer != Stored::Full {
            let start = usize::try_from(position).unwrap();
            self.data
                .resize(self.data.len().max(start + data.len()), None);
            for (slot, value) in self.data[start..].iter_mut().zip(data) {
                *slot = Some(*value);
            }
        }
        self.answer
    }
}
