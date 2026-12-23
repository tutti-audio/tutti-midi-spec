//! The Scalable Polyphony MIDI MIP message (Scalable Polyphony MIDI Specification 1.0b, section
//! 2): Universal Real Time System Exclusive sub-ID#1 `0B`, sub-ID#2 `01`, the Maximum
//! Instantaneous Polyphony of a song's Channels in priority order.
//!
//! `F0 7F <device ID> 0B 01 {cc vv} ... F7`: `cc` is a Channel (`00` is Channel 1) and `vv` the
//! polyphony needed for that Channel and every Channel before it in the message, so the order of
//! the pairs is the Channel Priority and the values never decrease (section 2.2). A message is
//! invalid (section 3.1.3) when it has more than 16 pairs, names a Channel twice or has a value
//! below the one before it, and a MIP value of `0` is reserved (section 3.3); [`MipTable`]
//! cannot hold such a message, and one read is
//! [`Read::Malformed`](crate::universal::Read::Malformed). [`read()`](fn@crate::read)
//! turns it into [`ScalablePolyphony`](crate::universal::RealTime::ScalablePolyphony).

use crate::universal;
use tutti_midi1::MidiChannel;
use tutti_units::Unit;

use crate::cursor::run;
use crate::grammar::{Parsed, family};
use crate::inline_list::InlineList;
use crate::read::ReadResult;
use tutti_midi1::U7;
use winnow::Parser;

/// The most pairs a MIP message carries: the 16 Channels (section 3.1.3).
pub const MAX_MIP_CHANNELS: usize = 16;

/// A Maximum Instantaneous Polyphony value, `1` to `127`: `0` is reserved (section 3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(min = 1, max = 127))]
pub struct MipValue(u8);

/// One `cc vv` pair: a Channel and the cumulative polyphony up to and including it.
///
/// Specification: SP-MIDI 1.0b section 2.1, "MIP Message Syntax" (`cc vv`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChannelMip {
    /// `cc`: the Channel.
    pub channel: MidiChannel,
    /// `vv`: the polyphony of this Channel and the Channels before it.
    pub polyphony: MipValue,
}

/// Why a pair cannot join a [`MipTable`] (section 3.1.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum MipError {
    /// The table already has a pair for every Channel.
    #[error("a MIP table has at most 16 pairs")]
    Full,
    /// The Channel is already in the table.
    #[error("a Channel is in a MIP table once")]
    RepeatedChannel,
    /// The value is below the one before it.
    #[error("a MIP value is not below the one before it")]
    Decreasing,
}

/// The MIP table of a Scalable Polyphony MIDI file: the Channels in priority order with their
/// cumulative polyphony, valid by construction (section 3.1.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MipTable {
    pairs: InlineList<ChannelMip, MAX_MIP_CHANNELS>,
}

impl MipTable {
    /// A table with no pair, which masks every Channel.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pairs: InlineList::with_filler(ChannelMip {
                channel: MidiChannel::MIN,
                polyphony: MipValue::MAX,
            }),
        }
    }

    /// This table with `pair` last in priority.
    ///
    /// # Errors
    ///
    /// [`MipError`] when it has 16 pairs, names the Channel already, or has a value below the
    /// last one.
    pub fn with_pair(mut self, pair: ChannelMip) -> Result<Self, MipError> {
        let pairs = self.pairs.as_slice();
        if pairs.iter().any(|have| have.channel == pair.channel) {
            return Err(MipError::RepeatedChannel);
        }
        if pairs
            .last()
            .is_some_and(|last| pair.polyphony < last.polyphony)
        {
            return Err(MipError::Decreasing);
        }
        self.pairs
            .push_within_capacity(pair)
            .map_err(|_| MipError::Full)?;
        Ok(self)
    }

    /// The pairs, highest priority first.
    #[must_use]
    pub fn pairs(&self) -> &[ChannelMip] {
        self.pairs.as_slice()
    }
}

impl Default for MipTable {
    fn default() -> Self {
        Self::new()
    }
}

/// `0B 01 {cc vv} ...`.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Parsed<MipTable>> {
    family(0x0B, |input, sub| {
        if sub != 0x01 {
            return Ok(None);
        }
        let table = run(input, |c| {
            let mut table = MipTable::new();
            while !c.is_empty() {
                let channel = MidiChannel::new(c.u7()?.get())?;
                let polyphony = MipValue::new(c.u7()?.get())?;
                table = table.with_pair(ChannelMip { channel, polyphony }).ok()?;
            }
            Some(table)
        })?;
        Ok(Some(Parsed::unchecked(table)))
    })
    .parse_next(input)
}

impl universal::Payload {
    /// `0B 01 {cc vv} ...`.
    pub(crate) fn put_scalable_polyphony(&mut self, table: &MipTable) {
        self.put_all([0x0B, 0x01]);
        for pair in table.pairs() {
            self.put_u7(U7::masked(pair.channel.get()));
            self.put_u7(U7::masked(pair.polyphony.get()));
        }
    }
}
