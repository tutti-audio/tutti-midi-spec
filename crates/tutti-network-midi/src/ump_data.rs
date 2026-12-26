//! Sending MIDI messages over the network (M2-124 section 7) and recovering lost ones (section
//! 7.2).
//!
//! UDP can lose packets. A sender announces silence after its last message (section 7.2.1), can
//! repeat earlier messages in each new packet (section 7.2.2), and can send again what the other
//! side asks for (section 7.2.3). The types here set these up: [`IdleInterval`], [`Fec`],
//! [`RetransmitBuffer`] and [`RetransmitRequestLimit`].

use alloc::vec::Vec;
use core::time::Duration;

use tutti_midi_derive::WireEnum;
use tutti_ump::{Ump, packets};
use tutti_units::Unit;

use crate::config::TIMER_MIN;
use crate::udp_payload::SequenceNumber;

/// The longest the first Zero Length UMP Data Command may follow the last
/// UMP Data Command that carried data (M2-124 section 7.2.1).
const IDLE_INTERVAL_MAX: Duration = Duration::from_millis(300);

/// How long after sending data the first empty packet follows, and the gap of the next few.
///
/// An empty packet says "I have nothing more for now". It is from 1 ms to 300 ms, the latest that
/// M2-124 section 7.2.1 allows for the first one.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
/// use tutti_network_midi::ump_data::IdleInterval;
///
/// assert_eq!(IdleInterval::new(Duration::from_millis(300)), Some(IdleInterval::MAX));
/// assert_eq!(IdleInterval::new(Duration::from_millis(301)), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(
    what = "within 1 ms..=300 ms",
    valid = |raw| raw.as_nanos() >= TIMER_MIN.as_nanos() && raw.as_nanos() <= IDLE_INTERVAL_MAX.as_nanos()
))]
pub struct IdleInterval(Duration);

impl IdleInterval {
    /// 300 ms, the most section 7.2.1 allows for the first empty packet: "That first Zero Length
    /// UMP Data Command shall be sent within 300ms after the most recent UMP Data Command which had
    /// a non-zero length."
    pub const MAX: Self = Self(IDLE_INTERVAL_MAX);
}

/// How many earlier packets of MIDI each new one carries again.
///
/// This is *forward error correction* (M2-124 section 7.2.2): a lost packet can be rebuilt from
/// the next. Pass `None` to [`SessionConfig::fec`](crate::SessionConfig::fec) to turn it off.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::ump_data::Fec;
///
/// assert_eq!(Fec::new(2).unwrap().get(), 2);
/// assert_eq!(Fec::new(0), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a repeat count (at least 1)", valid = |raw| raw >= 1))]
pub struct Fec(u8);

/// How many sent MIDI packets are kept, to send again when the other side asks (M2-124 section
/// 7.2.3).
///
/// Pass `None` to [`SessionConfig::retransmit_buffer`](crate::SessionConfig::retransmit_buffer) to
/// keep none; a request is then refused with a NAK.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::ump_data::RetransmitBuffer;
///
/// assert_eq!(RetransmitBuffer::new(0), None);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a buffer size (at least 1)", valid = |raw| raw >= 1))]
pub struct RetransmitBuffer(usize);

/// How many times a lost packet is asked for before it is given up (M2-124 section 7.2.3).
///
/// Pass `None` to
/// [`SessionConfig::retransmit_request_limit`](crate::SessionConfig::retransmit_request_limit) to
/// never ask; a gap is then given up at once.
///
/// # Examples
///
/// ```
/// use tutti_network_midi::ump_data::RetransmitRequestLimit;
///
/// assert_eq!(RetransmitRequestLimit::new(5).unwrap().get(), 5);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a request limit (at least 1)", valid = |raw| raw >= 1))]
pub struct RetransmitRequestLimit(u8);

/// Why a sender cannot send again what was asked for (M2-124 section 7.2.4, Table 32).
///
/// # Examples
///
/// ```
/// use tutti_network_midi::ump_data::RetransmitErrorReason;
///
/// assert_ne!(RetransmitErrorReason::Unknown, RetransmitErrorReason::TransmitBufferDoesNotContainCommand);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum RetransmitErrorReason {
    /// 0x00: unknown.
    #[wire(0x00)]
    Unknown,
    /// 0x01: the sender no longer has the packet with that number.
    #[wire(0x01)]
    TransmitBufferDoesNotContainCommand,
}

/// The most 32-bit words a UMP Data Command carries (M2-124 Table 29).
pub(crate) const MAX_UMP_DATA_WORDS: usize = 64;

/// A UMP Data Command (M2-124 section 7.1): zero or more whole UMPs under one
/// sequence number. No UMP is split across commands, so the words always
/// divide into packets.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct UmpData {
    sequence: SequenceNumber,
    packets: Vec<Ump>,
}

/// Why a UMP Data Command cannot be built or read.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub(crate) enum UmpDataError {
    /// The packets take more than 64 words.
    #[error("the packets take {words} words, and a UMP Data Command carries at most 64")]
    TooLong {
        /// The words the packets take.
        words: usize,
    },
    /// The words end inside a packet.
    #[error("the words end inside a UMP")]
    EndsInsidePacket,
}

/// The words `packets` take.
fn word_count(packets: &[Ump]) -> usize {
    packets.iter().map(|p| p.words().len()).sum()
}

impl UmpData {
    /// A command carrying `packets` under `sequence`; empty `packets` make the
    /// zero-length command that declares an idle period.
    ///
    /// # Errors
    ///
    /// [`UmpDataError::TooLong`] when the packets take more than 64 words.
    #[cfg(test)]
    pub(crate) fn new(
        sequence: SequenceNumber,
        packets: impl IntoIterator<Item = Ump>,
    ) -> Result<Self, UmpDataError> {
        let packets: Vec<Ump> = packets.into_iter().collect();
        let words = word_count(&packets);
        if words > MAX_UMP_DATA_WORDS {
            return Err(UmpDataError::TooLong { words });
        }
        Ok(Self { sequence, packets })
    }

    /// The zero-length command that declares an idle period (M2-124 section
    /// 7.2.1).
    #[must_use]
    pub(crate) const fn idle(sequence: SequenceNumber) -> Self {
        Self {
            sequence,
            packets: Vec::new(),
        }
    }

    /// `packets` cut into commands of at most 64 words, none splitting a UMP,
    /// numbered `first`, `first + 1` and on.
    #[must_use]
    pub(crate) fn chunks(
        first: SequenceNumber,
        packets: impl IntoIterator<Item = Ump>,
    ) -> Vec<Self> {
        let mut out: Vec<Self> = Vec::new();
        let mut sequence = first;
        let mut current: Vec<Ump> = Vec::new();
        let mut used = 0;
        for packet in packets {
            let words = packet.words().len();
            if used + words > MAX_UMP_DATA_WORDS {
                out.push(Self {
                    sequence,
                    packets: core::mem::take(&mut current),
                });
                sequence = sequence.next();
                used = 0;
            }
            current.push(packet);
            used += words;
        }
        if !current.is_empty() {
            out.push(Self {
                sequence,
                packets: current,
            });
        }
        out
    }

    /// A command read from its payload words.
    pub(crate) fn from_words(
        sequence: SequenceNumber,
        words: &[u32],
    ) -> Result<Self, UmpDataError> {
        let mut split = packets(words);
        let packets: Vec<Ump> = split.by_ref().collect();
        if !split.remainder().is_empty() {
            return Err(UmpDataError::EndsInsidePacket);
        }
        if words.len() > MAX_UMP_DATA_WORDS {
            return Err(UmpDataError::TooLong { words: words.len() });
        }
        Ok(Self { sequence, packets })
    }

    /// The sequence number.
    #[must_use]
    pub(crate) const fn sequence(&self) -> SequenceNumber {
        self.sequence
    }

    /// The packets, in the order sent.
    #[must_use]
    pub(crate) fn packets(&self) -> &[Ump] {
        &self.packets
    }

    /// The payload words: every packet's words in order.
    pub(crate) fn words(&self) -> impl Iterator<Item = u32> + '_ {
        self.packets.iter().flat_map(|p| p.words().iter().copied())
    }

    /// How many words the payload takes.
    #[must_use]
    pub(crate) fn word_count(&self) -> usize {
        word_count(&self.packets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tutti_test_support::range_contract::{RangeContract, check_range_contract};

    const MILLIS: fn(u64) -> Duration = Duration::from_millis;

    /// A count of at least 1: 1 builds, 0 is refused, and `TryFrom` agrees with `new`.
    #[test]
    fn a_count_setting_takes_one_and_refuses_zero() {
        check_range_contract(&RangeContract {
            new: Fec::new,
            get: Fec::get,
            valid: &[1, 2, u8::MAX],
            invalid: &[0],
        });
        check_range_contract(&RangeContract {
            new: RetransmitRequestLimit::new,
            get: RetransmitRequestLimit::get,
            valid: &[1, 5, u8::MAX],
            invalid: &[0],
        });
        check_range_contract(&RangeContract {
            new: RetransmitBuffer::new,
            get: RetransmitBuffer::get,
            valid: &[1, 256, usize::MAX],
            invalid: &[0],
        });
    }

    /// Spec: m2-124/7.2.1#2
    #[test]
    fn an_idle_interval_takes_up_to_the_300_ms_the_first_zero_length_command_must_meet() {
        check_range_contract(&RangeContract {
            new: IdleInterval::new,
            get: IdleInterval::get,
            valid: &[MILLIS(1), MILLIS(10), MILLIS(300)],
            invalid: &[Duration::ZERO, MILLIS(301), Duration::from_secs(5)],
        });
    }
}
