//! Notation Information (M1 pp.54 to 56): Universal Real Time System Exclusive sub-ID#1 `03`,
//! the musical structure of a performance in real time: the Bar Number (`01`) and the Time
//! Signature, immediate (`02`) and delayed (`42`).
//!
//! [`read()`](fn@crate::read) turns each into
//! [`Notation`](crate::universal::RealTime::NotationInformation) of a [`Message`], and
//! [`payload`](crate::Addressed::payload) writes the bytes back.
//!
//! # The time signature
//!
//! The wire form is `ln nn dd cc bb [nn dd ...]` (M1 p.54): the data length, the numerator and
//! the denominator as a negative power of 2, the MIDI clocks in a metronome click, the notated
//! 32nd notes in a MIDI quarter note, and further `nn dd` pairs for a compound signature in one
//! bar. A pair is a [`MeterPair`]: the byte values the spec allows (`nn` and `dd` are data
//! bytes), not [`tutti_music::TimeSignature`]'s smaller range (a numerator of 1 to 64 over a note value of
//! 1 to 64); [`tutti_music::TimeSignature::try_from`] converts the pair that fits one.

mod read;
mod write;

use tutti_midi1::{U7, U14, system};
use tutti_music::NoteValue;
use tutti_units::Unit;

use crate::bits::count_byte;
use crate::inline_list::InlineList;

pub(crate) use read::parse;

/// The most further `nn dd` pairs of a Time Signature: `ln` is a data byte, at most 127, and
/// is `4` plus two a pair (M1 p.55).
pub const MAX_ADDITIONAL_PAIRS: usize = 61;

/// A count-in bar of a [`BarNumber`]: how many bars before the last bar of the count-in, `0`
/// to `8191` (M1 p.54: `01 40` is the first negative number, `00 00` the last bar).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(bits = 13))]
pub struct CountInBar(u16);

/// A bar number in the song, `1` to `8190` (M1 p.54: `01 00` to `7E 3F`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Unit)]
#[unit(range(min = 1, max = 8190))]
pub struct SongBar(u16);

/// The Bar Number: where the next MIDI clock stands in the song (M1 p.54). The 14-bit field
/// `aa aa`, LSB first, is read as a two's complement number: the most negative one means not
/// running, the negative ones count the bars in, `0` is the last bar of the count-in, the
/// positive ones number the bars of the song, and the largest means running at an unknown bar
/// (or past bar 8K).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BarNumber {
    /// `00 40`: not running.
    NotRunning,
    /// `01 40` to `00 00`: a count-in bar, the last one being `00 00`.
    CountIn(CountInBar),
    /// `01 00` to `7E 3F`: bar `n` of the song.
    Song(SongBar),
    /// `7F 3F`: running, the bar number unknown.
    Unknown,
}

impl BarNumber {
    /// The 14-bit field.
    #[must_use]
    pub fn raw(self) -> U14 {
        match self {
            Self::NotRunning => U14::masked(0x2000),
            Self::CountIn(bar) => U14::masked(0x4000 - bar.get()),
            Self::Song(bar) => U14::masked(bar.get()),
            Self::Unknown => U14::masked(0x1FFF),
        }
    }
}

impl From<U14> for BarNumber {
    /// Every 14-bit field is a bar number.
    fn from(raw: U14) -> Self {
        let n = raw.get();
        match (n, SongBar::new(n)) {
            (0x2000, _) => Self::NotRunning,
            (_, Some(bar)) => Self::Song(bar),
            (0x1FFF, _) => Self::Unknown,
            // Zero and the negative numbers `0x2001..=0x3FFF` count the bars in: `0x4000 - n`
            // bars before the last one, which is zero.
            _ => Self::CountIn(CountInBar::masked(0x4000u16.wrapping_sub(n))),
        }
    }
}

/// One `nn dd` pair of a Time Signature: the numerator and the denominator as a negative
/// power of 2 (`dd` of 2 is a quarter note, 3 an eighth), both data bytes (M1 p.54).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MeterPair {
    /// `nn`: the number of beats.
    pub numerator: U7,
    /// `dd`: the beat value as the exponent of 1/2.
    pub denominator: U7,
}

/// A pair no [`TimeSignature`](tutti_music::TimeSignature) holds: the numerator is not `1` to
/// `64` or the denominator's exponent is not `0` to `6`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
#[error("no time signature has {} beats of the note value 1/2^{}", .0.numerator.get(), .0.denominator.get())]
pub struct UnsupportedMeter(pub MeterPair);

impl TryFrom<MeterPair> for tutti_music::TimeSignature {
    type Error = UnsupportedMeter;

    /// The signature of a pair whose numerator is `1` to `64` and whose denominator is `0` to
    /// `6` (a whole note to a 64th); [`UnsupportedMeter`] with the pair otherwise.
    fn try_from(pair: MeterPair) -> Result<Self, UnsupportedMeter> {
        NoteValue::from_smf_exponent(pair.denominator.get())
            .and_then(|value| Self::from_numbers(u32::from(pair.numerator.get()), value.get()))
            .ok_or(UnsupportedMeter(pair))
    }
}

impl From<tutti_music::TimeSignature> for MeterPair {
    /// The pair of a signature: its beats per bar and the exponent of its note value, both
    /// always data bytes.
    fn from(signature: tutti_music::TimeSignature) -> Self {
        Self {
            numerator: count_byte(signature.beats_per_bar().get() as usize),
            denominator: count_byte(signature.note_value().to_smf_exponent().into()),
        }
    }
}

/// The body of a Time Signature message, `ln nn dd cc bb [nn dd ...]` (M1 pp.54 and 55), which
/// [`Message::TimeSignatureImmediate`] and [`Message::TimeSignatureDelayed`] share: the signature of
/// the bar, the clock and 32nd note counts that go with it and the further pairs of a compound
/// signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TimeSignature {
    /// `nn dd`: the time signature.
    pub meter: MeterPair,
    /// `cc`: the MIDI clocks in a metronome click.
    pub clocks_per_click: U7,
    /// `bb`: the notated 32nd notes in a MIDI quarter note (eight, usually).
    pub thirty_seconds_per_quarter: U7,
    additional: InlineList<MeterPair, MAX_ADDITIONAL_PAIRS>,
}

impl TimeSignature {
    /// A time signature of one `meter`, with no further pairs, the usual 24 MIDI clocks in a
    /// metronome click and eight notated 32nd notes in a quarter note; the options
    /// [`with_clocks_per_click`](Self::with_clocks_per_click) and
    /// [`thirty_seconds_per_quarter`](Self::thirty_seconds_per_quarter) set the other
    /// two bytes, each by its name.
    #[must_use]
    pub fn new(meter: MeterPair) -> Self {
        Self {
            meter,
            clocks_per_click: U7::masked(system::Message::TIMING_CLOCKS_PER_QUARTER_NOTE),
            thirty_seconds_per_quarter: U7::masked(8),
            additional: InlineList::with_filler(meter),
        }
    }

    /// This signature with `cc`, the MIDI clocks in a metronome click.
    #[must_use]
    pub const fn with_clocks_per_click(mut self, clocks: U7) -> Self {
        self.clocks_per_click = clocks;
        self
    }

    /// This signature with `bb`, the notated 32nd notes in a MIDI quarter note.
    #[must_use]
    pub const fn with_thirty_seconds_per_quarter(mut self, notes: U7) -> Self {
        self.thirty_seconds_per_quarter = notes;
        self
    }

    /// This signature with `pair` added to the compound signature of its bar; `None` when it
    /// already has [`MAX_ADDITIONAL_PAIRS`].
    #[must_use]
    pub fn with_additional_pair(mut self, pair: MeterPair) -> Option<Self> {
        self.additional
            .push_within_capacity(pair)
            .ok()
            .map(|()| self)
    }

    /// The further pairs of a compound signature, in order.
    #[must_use]
    pub fn additional(&self) -> &[MeterPair] {
        self.additional.as_slice()
    }
}

/// A Notation Information message.
///
/// Specification: M1 pp.54 to 56 and Table VIIa (T-9), sub-ID#1 `03` "Notation Information".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Message {
    /// Bar Number (`03 01 aa aa`, M1 p.54): the next MIDI clock is the first of a bar.
    BarNumber(BarNumber),
    /// Time Signature (Immediate) (`03 02`): it takes effect on receipt, or on the next MIDI clock.
    TimeSignatureImmediate(TimeSignature),
    /// Time Signature (Delayed) (`03 42`): it takes effect on the next Bar Number, though it may be
    /// displayed at once.
    TimeSignatureDelayed(TimeSignature),
}
