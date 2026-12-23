//! UMP Data transfer (M2-124 section 7, "UMP Data Transfer"): the UMP Data Command of section 7.1
//! and the mechanisms that protect the data stream (section 7.2).
//!
//! The settings of those mechanisms are the [`IdleInterval`] of the idle period (section 7.2.1),
//! the [`Fec`] repeats (section 7.2.2) and the [`RetransmitBuffer`] and
//! [`RetransmitRequestLimit`] of retransmission (section 7.2.3).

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

/// The interval of the Zero Length UMP Data Commands that declare an idle
/// period, from 1 ms to the 300 ms M2-124 section 7.2.1 requires of the
/// first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(
    what = "within 1 ms..=300 ms",
    valid = |raw| raw.as_nanos() >= TIMER_MIN.as_nanos() && raw.as_nanos() <= IDLE_INTERVAL_MAX.as_nanos()
))]
pub struct IdleInterval(Duration);

impl IdleInterval {
    /// 300 ms, the most section 7.2.1, "Declaring Idle Period: Zero Length UMP Data Command",
    /// allows for the first: "That first Zero Length UMP Data Command shall be sent within 300ms
    /// after the most recent UMP Data Command which had a non-zero length."
    pub const MAX: Self = Self(IDLE_INTERVAL_MAX);
}

/// The number of earlier UMP Data Commands that each new one repeats, for forward error
/// correction (M2-124 section 7.2.2). A lost UDP packet can then be rebuilt from the next one.
///
/// Pass `None` for [`SessionConfig::fec`](crate::SessionConfig::fec) to turn this off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a repeat count (at least 1)", valid = |raw| raw >= 1))]
pub struct Fec(u8);

/// How many sent UMP Data Commands are kept so they can be sent again when the peer asks for
/// them (M2-124 section 7.2.3).
///
/// Pass `None` for [`SessionConfig::retransmit_buffer`](crate::SessionConfig::retransmit_buffer) to turn this off; a request from the peer is
/// then answered with a NAK.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a buffer size (at least 1)", valid = |raw| raw >= 1))]
pub struct RetransmitBuffer(usize);

/// The most times a Retransmit Request (M2-124 section 7.2.3) is sent for one missing UMP Data
/// Command before it is given up as lost.
///
/// Pass `None` for [`SessionConfig::retransmit_request_limit`](crate::SessionConfig::retransmit_request_limit) to never ask; a gap is then given up at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(what = "a request limit (at least 1)", valid = |raw| raw >= 1))]
pub struct RetransmitRequestLimit(u8);

/// The Error Reason of a Retransmit Error Command, which says why a sender cannot retransmit
/// the UMP Data Commands that were requested (M2-124 section 7.2.4, Table 32 "List of Error
/// Reasons").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, WireEnum)]
pub enum RetransmitErrorReason {
    /// 0x00, "Unknown".
    #[wire(0x00)]
    Unknown,
    /// 0x01, "Transmit buffer does not contain the UMP Data Command for the requested Sequence
    /// Number".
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
