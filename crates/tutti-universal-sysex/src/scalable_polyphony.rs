//! Scalable Polyphony MIDI: a message that says which channels a player with few voices should
//! keep.
//!
//! A phone may sound only 8 notes at once while a song needs 24. The song's MIP (Maximum
//! Instantaneous Polyphony) message lists its channels, most important first, with how many
//! notes are needed to play each one and all before it. The player sounds as many as fit.
//!
//! The specification is Scalable Polyphony MIDI 1.0b, section 2. The message is MIDI System
//! Exclusive (SysEx, MIDI's container for longer data), Universal Real Time with sub-ID#1 `0B`,
//! sub-ID#2 `01`: `F0 7F <device ID> 0B 01 {cc vv} ... F7`. `cc` is a channel, where `00` is
//! channel 1. `vv` is the number of notes needed for it and the channels before it (section
//! 2.2), so the values never decrease.
//!
//! A message is invalid (section 3.1.3) with more than 16 pairs, a channel named twice or a value
//! below the one before; a value of `0` is reserved (section 3.3). A [`MipTable`] cannot be such
//! a message, and reading one gives
//! [`Read::Malformed`](crate::universal::Read::Malformed). [`read()`](fn@crate::read) gives a
//! good one as [`ScalablePolyphony`](crate::universal::RealTime::ScalablePolyphony).

use crate::universal;
use tutti_midi1::MidiChannel;
use tutti_units::Unit;

use crate::grammar::Parsed;
use crate::inline_list::InlineList;
use crate::read::{ReadResult, field, u7};
use crate::universal::MalformedError;
use tutti_midi1::U7;

/// The most pairs a MIP message carries: one per channel (section 3.1.3).
pub const MAX_MIP_CHANNELS: usize = 16;

/// A number of notes sounding at once, `1` to `127`; `0` is reserved (section 3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Unit)]
#[unit(range(min = 1, max = 127))]
pub struct MipValue(u8);

/// One `cc vv` pair: a channel, and the notes needed for it and all channels before it.
///
/// Specification: SP-MIDI 1.0b section 2.1, "MIP Message Syntax" (`cc vv`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChannelMip {
    /// `cc`: the channel.
    pub channel: MidiChannel,
    /// `vv`: the notes needed for this channel and the channels before it.
    pub polyphony: MipValue,
}

/// Why a pair cannot be added to a [`MipTable`] (section 3.1.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum MipError {
    /// The table already has 16 pairs. [`with_pair`](MipTable::with_pair) reports
    /// [`RepeatedChannel`](Self::RepeatedChannel) for a full table, since it then names every
    /// channel.
    #[error("a MIP table has at most 16 pairs")]
    Full,
    /// The channel is already in the table.
    #[error("a Channel is in a MIP table once")]
    RepeatedChannel,
    /// The value is below the one before it.
    #[error("a MIP value is not below the one before it")]
    Decreasing,
}

/// The channels of a song in priority order, each with its running total of notes.
///
/// It always follows the rules of section 3.1.3.
///
/// # Examples
///
/// Drums (channel 10) matter most and need 4 notes; with the piano on channel 1 the song needs 12:
///
/// ```
/// use tutti_midi1::MidiChannel;
/// use tutti_universal_sysex::scalable_polyphony::{ChannelMip, MipError, MipTable, MipValue};
///
/// let pair = |channel, notes| ChannelMip {
///     channel: MidiChannel::new(channel).unwrap(),
///     polyphony: MipValue::new(notes).unwrap(),
/// };
/// let table = MipTable::new().with_pair(pair(9, 4)).unwrap().with_pair(pair(0, 12)).unwrap();
/// assert_eq!(table.pairs().len(), 2);
///
/// assert_eq!(table.with_pair(pair(9, 20)), Err(MipError::RepeatedChannel));
/// assert_eq!(table.with_pair(pair(1, 8)), Err(MipError::Decreasing));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MipTable {
    pairs: InlineList<ChannelMip, MAX_MIP_CHANNELS>,
}

impl MipTable {
    /// Creates an empty table, which mutes every channel.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pairs: InlineList::with_filler(ChannelMip {
                channel: MidiChannel::MIN,
                polyphony: MipValue::MAX,
            }),
        }
    }

    /// Returns this table with `pair` added as the least important.
    ///
    /// # Errors
    ///
    /// Returns [`MipError::RepeatedChannel`] if the channel is already there, which is always
    /// so once there are 16 pairs, and [`MipError::Decreasing`] if the value is below the last
    /// one. An equal value is allowed. [`MipTable`]'s example shows both.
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

    /// Returns the pairs, most important first.
    #[must_use]
    pub fn pairs(&self) -> &[ChannelMip] {
        self.pairs.as_slice()
    }

    /// Whether a device of `polyphony` notes at once mutes `channel` by this table: its value is
    /// above that, or the table does not list it (SP-MIDI sections 2.2 and 3.1).
    ///
    /// # Examples
    ///
    /// ```
    /// use tutti_midi1::MidiChannel;
    /// use tutti_universal_sysex::scalable_polyphony::{ChannelMip, MipTable, MipValue};
    ///
    /// let [first, second] = [0, 1].map(|channel| MidiChannel::new(channel).unwrap());
    /// let table = MipTable::new()
    ///     .with_pair(ChannelMip { channel: first, polyphony: MipValue::new(8).unwrap() })
    ///     .unwrap();
    /// let room = MipValue::new(8).unwrap();
    /// assert!(!table.is_muted(first, room));
    /// assert!(table.is_muted(first, MipValue::new(7).unwrap()));
    /// assert!(table.is_muted(second, room));
    /// ```
    #[must_use]
    pub fn is_muted(&self, channel: MidiChannel, polyphony: MipValue) -> bool {
        self.pairs()
            .iter()
            .find(|pair| pair.channel == channel)
            .is_none_or(|pair| pair.polyphony > polyphony)
    }
}

impl Default for MipTable {
    fn default() -> Self {
        Self::new()
    }
}

/// `cc vv`.
fn pair(input: &mut &[u8]) -> ReadResult<ChannelMip> {
    Ok(ChannelMip {
        channel: field(input, MidiChannel::new)?,
        polyphony: field(input, MipValue::new)?,
    })
}

/// After `0B`: `01 {cc vv} ...`.
pub(crate) fn parse(input: &mut &[u8]) -> ReadResult<Option<Parsed<MipTable>>> {
    if u7(input)?.get() != 0x01 {
        return Ok(None);
    }
    let mut table = MipTable::new();
    while !input.is_empty() {
        table = table
            .with_pair(pair(input)?)
            .map_err(|_| MalformedError::Field)?;
    }
    Ok(Some(Parsed::unchecked(table)))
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
